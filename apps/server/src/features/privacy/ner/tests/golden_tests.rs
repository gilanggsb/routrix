//! Golden test with the real model. Ignored by default and skipped when the files are absent.
//!
//! Run: `ROUTRIX_NER_DIR=<dir> cargo test -p server golden -- --ignored --nocapture`
//! where `<dir>` holds `model.onnx`, `tokenizer.json` and the ONNX Runtime library
//! (`libonnxruntime.so.1.20.1` or `libonnxruntime.1.20.1.dylib`), for example the `files`
//! directory of a Routrix data dir after the model was installed.
//!
//! It scores the T1 spike test sets (`.grimoire/spikes/phase5-t1/testset-*.jsonl`) through the
//! detector (chunking included) and asserts F1 per label stays at or above the T1 baseline,
//! minus a margin. A bump of `gline-rs`, `ort` or ONNX Runtime must keep this test green.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use ner_engine::{EnginePaths, GlinerEngine, NerEngine};

use super::super::{
    address_cues,
    config::NerThresholds,
    detector::{DEFAULT_BUDGET, EngineSource, NerDetector, SourceError},
};
use crate::features::privacy::{detector::Detector, types::Category};

/// T1 thresholds (person 0.45, address 0.15) and F1 baselines, ID and EN.
const THRESHOLDS: NerThresholds = NerThresholds {
    person_milli: 450,
    address_milli: 150,
};
const MARGIN: f64 = 0.05;
const BASELINE_ID: (f64, f64) = (0.90, 0.75);
const BASELINE_EN: (f64, f64) = (0.96, 0.92);

struct Loaded(Arc<dyn NerEngine>);

impl EngineSource for Loaded {
    fn engine(&self) -> Result<Arc<dyn NerEngine>, SourceError> {
        Ok(self.0.clone())
    }
}

#[derive(Default, Clone, Copy)]
struct Tally {
    tp_pred: f64,
    n_pred: f64,
    found: f64,
    n_gold: f64,
}

impl Tally {
    fn f1(&self) -> f64 {
        let p = if self.n_pred > 0.0 {
            self.tp_pred / self.n_pred
        } else {
            0.0
        };
        let r = if self.n_gold > 0.0 {
            self.found / self.n_gold
        } else {
            0.0
        };
        if p + r > 0.0 {
            2.0 * p * r / (p + r)
        } else {
            0.0
        }
    }
}

fn overlap(a: (usize, usize), b: (usize, usize)) -> usize {
    a.1.min(b.1).saturating_sub(a.0.max(b.0))
}

/// Same rule as the spike's score.py: a prediction is right when it overlaps a gold span of the
/// same category by half of either span; a gold span is found when predictions cover half of it.
fn score(
    rows: &[(String, Vec<(Category, usize, usize)>)],
    preds: &[Vec<(Category, usize, usize)>],
) -> [Tally; 2] {
    let mut tallies = [Tally::default(); 2];
    for ((_, gold), pred) in rows.iter().zip(preds) {
        for (slot, category) in [Category::Person, Category::Address]
            .into_iter()
            .enumerate()
        {
            let gold: Vec<_> = gold.iter().filter(|g| g.0 == category).collect();
            let pred: Vec<_> = pred.iter().filter(|p| p.0 == category).collect();
            let t = &mut tallies[slot];
            for p in &pred {
                t.n_pred += 1.0;
                let ok = gold.iter().any(|g| {
                    let o = overlap((p.1, p.2), (g.1, g.2)) as f64;
                    o >= 0.5 * (g.2 - g.1) as f64 || o >= 0.5 * (p.2 - p.1) as f64
                });
                t.tp_pred += f64::from(u8::from(ok));
            }
            for g in &gold {
                t.n_gold += 1.0;
                let mut covered = vec![false; g.2 - g.1];
                for p in &pred {
                    for i in p.1.max(g.1)..p.2.min(g.2) {
                        covered[i - g.1] = true;
                    }
                }
                let n = covered.iter().filter(|c| **c).count();
                t.found += f64::from(u8::from(n as f64 >= 0.5 * (g.2 - g.1) as f64));
            }
        }
    }
    tallies
}

type Rows = Vec<(String, Vec<(Category, usize, usize)>)>;

fn read_set(path: &Path) -> Rows {
    let data = std::fs::read_to_string(path).expect("test set readable");
    data.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let text = v["text"].as_str().unwrap().to_owned();
            let gold = v["entities"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| {
                    let phrase = e["text"].as_str().unwrap();
                    let start = text.find(phrase).expect("gold text in line");
                    let category = if e["label"] == "person" {
                        Category::Person
                    } else {
                        Category::Address
                    };
                    (category, start, start + phrase.len())
                })
                .collect();
            (text, gold)
        })
        .collect()
}

fn find_lib(dir: &Path) -> Option<PathBuf> {
    ["libonnxruntime.so.1.20.1", "libonnxruntime.1.20.1.dylib"]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file())
}

fn run(detector: &NerDetector, rows: &Rows, with_cues: bool) -> Vec<Vec<(Category, usize, usize)>> {
    rows.iter()
        .map(|(text, _)| {
            let mut hits = detector.try_scan(text).expect("scan");
            if with_cues {
                hits.extend(address_cues::scan(text));
            }
            hits.into_iter()
                .map(|h| (h.category, h.range.start, h.range.end))
                .collect()
        })
        .collect()
}

#[test]
#[ignore = "needs the real model: set ROUTRIX_NER_DIR"]
fn real_model_keeps_the_t1_f1_baseline() {
    let sets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.grimoire/spikes/phase5-t1");
    let dir = std::env::var_os("ROUTRIX_NER_DIR").map(PathBuf::from);
    let (Some(dir), true) = (dir, sets.join("testset-id.jsonl").is_file()) else {
        eprintln!("golden test skipped: ROUTRIX_NER_DIR or the T1 test sets are missing");
        return;
    };
    let Some(ort_lib) = find_lib(&dir) else {
        eprintln!(
            "golden test skipped: no ONNX Runtime library in {}",
            dir.display()
        );
        return;
    };
    let paths = EnginePaths {
        ort_lib,
        model: dir.join("model.onnx"),
        tokenizer: dir.join("tokenizer.json"),
    };
    if !paths.model.is_file() || !paths.tokenizer.is_file() {
        eprintln!(
            "golden test skipped: model files missing in {}",
            dir.display()
        );
        return;
    }
    let engine: Arc<dyn NerEngine> = Arc::new(GlinerEngine::load(&paths).expect("engine loads"));
    let detector = NerDetector::new(
        Arc::new(Loaded(engine)),
        THRESHOLDS,
        DEFAULT_BUDGET,
        "golden".into(),
    );
    for (name, baseline) in [
        ("testset-id.jsonl", BASELINE_ID),
        ("testset-en.jsonl", BASELINE_EN),
    ] {
        let rows = read_set(&sets.join(name));
        let model_only = score(&rows, &run(&detector, &rows, false));
        let with_cues = score(&rows, &run(&detector, &rows, true));
        eprintln!(
            "{name}: person F1 {:.2} (baseline {:.2}), address F1 {:.2} (baseline {:.2}), address F1 with cues {:.2}",
            model_only[0].f1(),
            baseline.0,
            model_only[1].f1(),
            baseline.1,
            with_cues[1].f1()
        );
        assert!(
            model_only[0].f1() >= baseline.0 - MARGIN,
            "{name}: person F1 fell"
        );
        assert!(
            model_only[1].f1() >= baseline.1 - MARGIN,
            "{name}: address F1 fell"
        );
        assert!(
            with_cues[1].f1() >= model_only[1].f1() - MARGIN,
            "{name}: cues must not hurt"
        );
    }
}
