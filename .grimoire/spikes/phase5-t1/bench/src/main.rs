//! T1 spike bench for gline-rs. Subcommands:
//!   eval  <model_dir> <testset.jsonl> <labels,csv> <threads>   -> JSONL predictions (thr 0.3) + timing
//!   chunk <model_dir> <threads> <iters>                       -> latency of a ~384-word chunk
//!   long  <model_dir>                                         -> truncation behavior on long text
//!   mt    <model_dir> <n_threads>                             -> share one instance across threads
use gliner::model::pipeline::{span::SpanMode, token::TokenMode};
use gliner::model::{GLiNER, input::text::TextInput, output::decoded::SpanOutput, params::Parameters};
use orp::params::RuntimeParameters;
use std::time::Instant;

/// Span-mode (markerV0) or token-mode (token_level) model, chosen by gliner_config.json span_mode.
enum Model {
    Span(GLiNER<SpanMode>),
    Token(GLiNER<TokenMode>),
}
impl Model {
    fn infer(&self, input: TextInput) -> SpanOutput {
        match self {
            Model::Span(m) => m.inference(input).unwrap(),
            Model::Token(m) => m.inference(input).unwrap(),
        }
    }
}

fn init_runtime() {
    #[cfg(feature = "dyn")]
    if let Ok(p) = std::env::var("NER_ORT_LIB") {
        ort::init_from(p).commit().expect("ort init_from");
        eprintln!("ort: loaded via init_from");
    }
}

fn load(dir: &str, threads: usize, max_len: Option<usize>) -> (Model, f64) {
    init_runtime();
    let t = Instant::now();
    let params = Parameters::default().with_threshold(0.15).with_max_length(max_len);
    let rt = RuntimeParameters::default().with_threads(threads);
    let cfg = std::fs::read_to_string(format!("{dir}/gliner_config.json")).unwrap_or_default();
    let (tk, md) = (format!("{dir}/tokenizer.json"), format!("{dir}/model.onnx"));
    let m = if cfg.contains("\"token_level\"") {
        Model::Token(GLiNER::<TokenMode>::new(params, rt, tk, md).expect("load token model"))
    } else {
        Model::Span(GLiNER::<SpanMode>::new(params, rt, tk, md).expect("load span model"))
    };
    (m, t.elapsed().as_secs_f64() * 1000.0)
}

fn spans_json(m: &Model, texts: &[&str], labels: &[&str]) -> Vec<Vec<serde_json::Value>> {
    let out = m.infer(TextInput::from_str(texts, labels).unwrap());
    out.spans
        .iter()
        .enumerate()
        .map(|(i, ss)| {
            ss.iter()
                .map(|s| {
                    let (b0, b1) = s.offsets();
                    let t = texts[i];
                    serde_json::json!({
                        "start": t[..b0].chars().count(), "end": t[..b1].chars().count(),
                        "text": s.text(), "label": s.class(), "score": s.probability()
                    })
                })
                .collect()
        })
        .collect()
}

fn eval(dir: &str, set: &str, labels: &str, threads: usize) {
    let (m, load_ms) = load(dir, threads, Some(512));
    let labels: Vec<&str> = labels.split(',').collect();
    let data = std::fs::read_to_string(set).unwrap();
    // warm-up
    spans_json(&m, &["Warm up run by Budi."], &labels);
    let mut total = 0.0;
    for (i, line) in data.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let text = v["text"].as_str().unwrap();
        let t = Instant::now();
        let spans = spans_json(&m, &[text], &labels).remove(0);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        total += ms;
        println!("{}", serde_json::json!({"i": i, "ms": ms, "pred": spans}));
    }
    eprintln!("{}", serde_json::json!({"load_ms": load_ms, "total_ms": total, "peak_rss_mb": peak_rss_mb()}));
}

/// Peak RSS from getrusage (ru_maxrss is KiB on Linux, bytes on macOS).
fn peak_rss_mb() -> f64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let v = u.ru_maxrss as f64;
    if cfg!(target_os = "macos") { v / 1048576.0 } else { v / 1024.0 }
}

fn chunk_text(words: usize) -> String {
    let base = "Tolong rangkum email dari Pak Budi Santoso yang tinggal di Jl. Melati No. 5, RT 03/RW 07, Kota Mekarjaya tentang rapat proyek minggu depan dan siapkan daftar tugas untuk tim. ";
    let mut s = String::new();
    while s.split_whitespace().count() < words {
        s.push_str(base);
    }
    s.split_whitespace().take(words).collect::<Vec<_>>().join(" ")
}

fn chunk(dir: &str, threads: usize, iters: usize, nwords: usize) {
    let (m, load_ms) = load(dir, threads, None);
    let labels = ["person", "name", "address", "location address", "street address"];
    // GLiNER words (regex splitter: words + punctuation); aim ~384 words incl. punctuation.
    let text = chunk_text(nwords);
    let words = regex_words(&text);
    let tok = tokenizers::Tokenizer::from_file(format!("{dir}/tokenizer.json")).unwrap();
    let sub = tok.encode(text.as_str(), false).unwrap().len();
    spans_json(&m, &[&text], &labels);
    let mut v = vec![];
    for _ in 0..iters {
        let t = Instant::now();
        let n = spans_json(&m, &[&text], &labels)[0].iter().filter(|x| x["score"].as_f64().unwrap() >= 0.3).count();
        v.push((t.elapsed().as_secs_f64() * 1000.0, n));
    }
    let mut ms: Vec<f64> = v.iter().map(|x| x.0).collect();
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("{}", serde_json::json!({"threads": threads, "load_ms": load_ms, "gliner_words": words,
        "subword_tokens": sub, "spans": v[0].1, "peak_rss_mb": peak_rss_mb(), "ms_median": ms[ms.len()/2], "ms_min": ms[0], "ms_max": ms[ms.len()-1]}));
}

fn regex_words(t: &str) -> usize {
    regex::Regex::new(r"\w+(?:[-_]\w+)*|\S").unwrap().find_iter(t).count()
}

fn long(dir: &str) {
    for max_len in [Some(512), None] {
        let (m, _) = load(dir, 4, max_len);
        let filler = "Ini adalah kalimat pengisi untuk menguji panjang teks. ".repeat(120);
        let text = format!("Nama saya Budi Santoso. {filler} Kirim paket ke Siti Nurhaliza di Jl. Melati No. 5, Kota Mekarjaya.");
        let t = Instant::now();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| spans_json(&m, &[&text], &["person", "address"])));
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        match r {
            Ok(s) => println!("{}", serde_json::json!({"max_length": max_len, "gliner_words": regex_words(&text), "ms": ms, "spans": s[0]})),
            Err(_) => println!("{}", serde_json::json!({"max_length": max_len, "gliner_words": regex_words(&text), "error": "panic/err"})),
        }
    }
}

fn mt(dir: &str, n: usize) {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Model>();
    let (m, _) = load(dir, 1, Some(512));
    let m = std::sync::Arc::new(m);
    let t = Instant::now();
    std::thread::scope(|s| {
        for k in 0..n {
            let m = m.clone();
            s.spawn(move || {
                for j in 0..10 {
                    let txt = format!("Halo, saya Budi Santoso nomor {k}-{j}, alamat Jl. Melati No. 5, Kota Mekarjaya.");
                    let r = spans_json(&m, &[&txt], &["person", "address"]);
                    assert!(!r[0].is_empty());
                }
            });
        }
    });
    println!("{}", serde_json::json!({"threads": n, "calls": n*10, "total_ms": t.elapsed().as_secs_f64()*1000.0, "ok": true}));
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("eval") => eval(&a[2], &a[3], &a[4], a[5].parse().unwrap()),
        Some("chunk") => chunk(&a[2], a[3].parse().unwrap(), a[4].parse().unwrap(), a.get(5).map(|x| x.parse().unwrap()).unwrap_or(300)),
        Some("long") => long(&a[2]),
        Some("inspect") => {
            init_runtime();
            orp::model::Model::new(&a[2], RuntimeParameters::default()).unwrap().inspect(std::io::stdout()).unwrap()
        }
        Some("mt") => mt(&a[2], a[3].parse().unwrap()),
        _ => eprintln!("usage: eval|chunk|long|mt ..."),
    }
}
