//! `NerEngine` on top of gline-rs (GLiNER span mode) and a dynamically loaded ONNX Runtime.

use std::panic::{AssertUnwindSafe, catch_unwind};

use gliner::model::{GLiNER, input::text::TextInput, params::Parameters, pipeline::span::SpanMode};
use orp::params::RuntimeParameters;

use crate::{EngineError, EnginePaths, LabelSet, NerEngine, SCORE_FLOOR, Span};

/// Session options. `Default` is the behavior of the first release: 4 threads (more was slower in
/// the spike), ONNX Runtime defaults for the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlinerConfig {
    /// Intra-op threads for one run.
    pub threads: usize,
    /// Weight prepacking. `None` keeps the ONNX Runtime default (on).
    pub prepacking: Option<bool>,
    /// Memory pattern optimization. `None` keeps the ONNX Runtime default (on).
    pub memory_pattern: Option<bool>,
    /// Shrink the CPU memory arena after every run.
    pub arena_shrink: bool,
}

impl Default for GlinerConfig {
    fn default() -> Self {
        Self {
            threads: 4,
            prepacking: None,
            memory_pattern: None,
            arena_shrink: false,
        }
    }
}

impl GlinerConfig {
    fn runtime(&self) -> RuntimeParameters {
        let mut runtime = RuntimeParameters::default()
            .with_threads(self.threads)
            .with_arena_shrink(self.arena_shrink);
        if let Some(enable) = self.prepacking {
            runtime = runtime.with_prepacking(enable);
        }
        if let Some(enable) = self.memory_pattern {
            runtime = runtime.with_memory_pattern(enable);
        }
        runtime
    }
}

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

fn load_inner(paths: &EnginePaths, config: &GlinerConfig) -> Result<GlinerEngine, EngineError> {
    // The library path is process-wide (first call wins). A missing library panics in ort.
    ort::init_from(paths.ort_lib.to_string_lossy())
        .commit()
        .map_err(|e| EngineError::Load(e.to_string()))?;
    let params = Parameters::default().with_threshold(SCORE_FLOOR);
    let runtime = config.runtime();
    let model = GLiNER::<SpanMode>::new(
        params,
        runtime,
        paths.tokenizer.to_string_lossy().as_ref(),
        paths.model.to_string_lossy().as_ref(),
    )
    .map_err(|e| EngineError::Load(e.to_string()))?;
    Ok(GlinerEngine { model })
}

impl GlinerEngine {
    /// Like `NerEngine::load`, with explicit session options.
    pub fn load_with(paths: &EnginePaths, config: &GlinerConfig) -> Result<Self, EngineError> {
        for path in [&paths.ort_lib, &paths.model, &paths.tokenizer] {
            require_file(path)?;
        }
        catch_unwind(AssertUnwindSafe(|| load_inner(paths, config)))
            .unwrap_or_else(|payload| Err(EngineError::Load(panic_reason(payload.as_ref()))))
    }
}

impl NerEngine for GlinerEngine {
    fn load(paths: &EnginePaths) -> Result<Self, EngineError> {
        Self::load_with(paths, &GlinerConfig::default())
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
