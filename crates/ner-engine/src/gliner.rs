//! `NerEngine` on top of gline-rs (GLiNER span mode) and a dynamically loaded ONNX Runtime.

use std::panic::{AssertUnwindSafe, catch_unwind};

use gliner::model::{GLiNER, input::text::TextInput, params::Parameters, pipeline::span::SpanMode};
use orp::params::RuntimeParameters;

use crate::{EngineError, EnginePaths, LabelSet, NerEngine, SCORE_FLOOR, Span};

/// Threads for one run. More than four was slower in the spike.
const THREADS: usize = 4;

pub struct GlinerEngine {
    model: GLiNER<SpanMode>,
}

fn require_file(path: &std::path::Path) -> Result<(), EngineError> {
    if path.is_file() {
        Ok(())
    } else {
        Err(EngineError::MissingFile(path.to_owned()))
    }
}

fn panic_reason(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".to_owned())
}

fn load_inner(paths: &EnginePaths) -> Result<GlinerEngine, EngineError> {
    // The library path is process-wide (first call wins). A missing library panics in ort.
    ort::init_from(paths.ort_lib.to_string_lossy())
        .commit()
        .map_err(|e| EngineError::Load(e.to_string()))?;
    let params = Parameters::default().with_threshold(SCORE_FLOOR);
    let runtime = RuntimeParameters::default().with_threads(THREADS);
    let model = GLiNER::<SpanMode>::new(
        params,
        runtime,
        paths.tokenizer.to_string_lossy().as_ref(),
        paths.model.to_string_lossy().as_ref(),
    )
    .map_err(|e| EngineError::Load(e.to_string()))?;
    Ok(GlinerEngine { model })
}

impl NerEngine for GlinerEngine {
    fn load(paths: &EnginePaths) -> Result<Self, EngineError> {
        for path in [&paths.ort_lib, &paths.model, &paths.tokenizer] {
            require_file(path)?;
        }
        catch_unwind(AssertUnwindSafe(|| load_inner(paths)))
            .unwrap_or_else(|payload| Err(EngineError::Load(panic_reason(payload.as_ref()))))
    }

    fn infer(&self, texts: &[&str], labels: &LabelSet) -> Result<Vec<Vec<Span>>, EngineError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let labels: Vec<&str> = labels.as_slice().iter().map(String::as_str).collect();
        let run = || -> Result<Vec<Vec<Span>>, EngineError> {
            let input = TextInput::from_str(texts, &labels)
                .map_err(|e| EngineError::Infer(e.to_string()))?;
            let output = self
                .model
                .inference(input)
                .map_err(|e| EngineError::Infer(e.to_string()))?;
            let mut result: Vec<Vec<Span>> = vec![Vec::new(); texts.len()];
            for span in output.spans.iter().flatten() {
                let (start, end) = span.offsets();
                if let Some(list) = result.get_mut(span.sequence()) {
                    list.push(Span {
                        label: span.class().to_owned(),
                        score: span.probability(),
                        start,
                        end,
                    });
                }
            }
            Ok(result)
        };
        catch_unwind(AssertUnwindSafe(run))
            .unwrap_or_else(|payload| Err(EngineError::Infer(panic_reason(payload.as_ref()))))
    }
}
