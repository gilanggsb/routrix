//! Guards that need no model: a bad install is an error, never a panic.

use ner_engine::{EngineError, EnginePaths, GlinerEngine, NerEngine};

fn paths(dir: &std::path::Path) -> EnginePaths {
    EnginePaths {
        ort_lib: dir.join("libonnxruntime.so"),
        model: dir.join("model.onnx"),
        tokenizer: dir.join("tokenizer.json"),
    }
}

#[test]
fn missing_files_are_reported_before_any_load() {
    let dir = std::env::temp_dir().join(format!("ner-engine-missing-{}", std::process::id()));
    let result = GlinerEngine::load(&paths(&dir));
    assert!(matches!(result, Err(EngineError::MissingFile(_))));
}

#[test]
fn a_file_that_is_not_a_library_fails_the_load_without_a_panic() {
    let dir = std::env::temp_dir().join(format!("ner-engine-bogus-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = paths(&dir);
    for file in [&p.ort_lib, &p.model, &p.tokenizer] {
        std::fs::write(file, b"not a real file").unwrap();
    }
    let result = GlinerEngine::load(&p);
    assert!(matches!(result, Err(EngineError::Load(_))));
    let _ = std::fs::remove_dir_all(&dir);
}
