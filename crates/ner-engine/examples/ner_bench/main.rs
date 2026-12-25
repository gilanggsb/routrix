//! Release-mode NER benchmark: latency and RSS under load. Not part of `make test-rust`.
//!
//! The ONNX Runtime library path comes from `--data-dir`, no `ORT_DYLIB_PATH` needed.
//!
//! ```sh
//! cargo run --release -p ner-engine --example ner_bench -- --data-dir .routrix/data/ner/files \
//!     --concurrency 4 --sizes 5 --requests 20
//! ```

mod batch;
mod chunk;
mod rss;
mod textgen;

use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

use ner_engine::{EnginePaths, GlinerConfig, GlinerEngine, LabelSet, NerEngine};

struct Args {
    data_dir: PathBuf,
    batch: usize,
    /// Padded words per call; 0 keeps fixed batches of `batch` chunks.
    word_budget: usize,
    concurrency: usize,
    sizes_kb: Vec<usize>,
    requests: usize,
    idle_secs: u64,
    engine: GlinerConfig,
}

const USAGE: &str = "flags: --data-dir DIR (model.onnx, tokenizer.json, libonnxruntime*) \
--batch N (chunks per engine call, default 8) --word-budget N (token-budget batches, 0 = off) --concurrency N (default 1) \
--sizes KB,KB (default 1,5,20,100) --requests N (default 20) --idle-secs N (default 60) \
--threads N (default 4) --no-prepack --no-mem-pattern --arena-shrink";

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        data_dir: PathBuf::from(".routrix/data/ner/files"),
        batch: 8,
        word_budget: 0,
        concurrency: 1,
        sizes_kb: vec![1, 5, 20, 100],
        requests: 20,
        idle_secs: 60,
        engine: GlinerConfig::default(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--no-prepack" => args.engine.prepacking = Some(false),
            "--no-mem-pattern" => args.engine.memory_pattern = Some(false),
            "--arena-shrink" => args.engine.arena_shrink = true,
            _ => parse_valued(&mut args, &flag, &mut it)?,
        }
    }
    if args.batch == 0 || args.concurrency == 0 || args.requests == 0 || args.engine.threads == 0 {
        return Err("batch, concurrency, requests and threads must be at least 1".into());
    }
    Ok(args)
}

fn parse_valued(
    args: &mut Args,
    flag: &str,
    it: &mut impl Iterator<Item = String>,
) -> Result<(), String> {
    {
        let value = it.next().ok_or(format!("{flag} needs a value\n{USAGE}"))?;
        let bad = |_| format!("bad value for {flag}: {value}");
        match flag {
            "--data-dir" => args.data_dir = PathBuf::from(&value),
            "--word-budget" => args.word_budget = value.parse().map_err(bad)?,
            "--batch" => args.batch = value.parse().map_err(bad)?,
            "--concurrency" => args.concurrency = value.parse().map_err(bad)?,
            "--requests" => args.requests = value.parse().map_err(bad)?,
            "--idle-secs" => args.idle_secs = value.parse().map_err(bad)?,
            "--threads" => args.engine.threads = value.parse().map_err(bad)?,
            "--sizes" => {
                args.sizes_kb = value
                    .split(',')
                    .map(|v| v.parse().map_err(|_| format!("bad size: {v}")))
                    .collect::<Result<_, _>>()?;
            }
            _ => return Err(format!("unknown flag {flag}\n{USAGE}")),
        }
    }
    Ok(())
}

fn find_ort_lib(dir: &std::path::Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.contains("onnxruntime") && !name.ends_with(".json")
        })
}

/// One request as the server does it: chunk, then engine calls of `batch` chunks.
fn one_request(engine: &GlinerEngine, labels: &LabelSet, text: &str, args: &Args) {
    let ranges = chunk::chunks(text, chunk::MAX_WORDS, chunk::OVERLAP_WORDS);
    let groups: Vec<Vec<usize>> = if args.word_budget > 0 {
        batch::plan(text, &ranges, args.word_budget)
    } else {
        let all: Vec<usize> = (0..ranges.len()).collect();
        all.chunks(args.batch).map(<[usize]>::to_vec).collect()
    };
    for group in groups {
        let pieces: Vec<&str> = group.iter().map(|i| &text[ranges[*i].clone()]).collect();
        engine.infer(&pieces, labels).expect("inference failed");
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let index = ((sorted.len() as f64 * p).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[index]
}

fn run_row(engine: &GlinerEngine, args: &Args, size_kb: usize, idle: bool) {
    let labels = LabelSet::new(["person name", "full address"]);
    let next = AtomicUsize::new(0);
    let sampler = rss::Sampler::start();
    let mut latencies: Vec<f64> = thread::scope(|scope| {
        let workers: Vec<_> = (0..args.concurrency)
            .map(|_| {
                scope.spawn(|| {
                    let mut own = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= args.requests {
                            return own;
                        }
                        let seed = (size_kb * 1_000_003 + i) as u64;
                        let text = textgen::generate(seed, size_kb * 1024);
                        let started = Instant::now();
                        one_request(engine, &labels, &text, args);
                        own.push(started.elapsed().as_secs_f64() * 1000.0);
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    let (peak, peak_footprint) = sampler.finish();
    latencies.sort_by(f64::total_cmp);
    let after_idle = if idle {
        thread::sleep(Duration::from_secs(args.idle_secs));
        format!(
            "{:.0} MB (footprint {:.0} MB)",
            rss::current_mb(),
            rss::footprint_mb()
        )
    } else {
        "-".to_owned()
    };
    println!(
        "| {} | {} KB | {} | {:.0} ms | {:.0} ms | {:.0} MB (footprint {:.0} MB) | {} |",
        args.concurrency,
        size_kb,
        args.requests,
        percentile(&latencies, 0.50),
        percentile(&latencies, 0.95),
        peak,
        peak_footprint,
        after_idle
    );
}

fn main() {
    let args = parse_args().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    let ort_lib = find_ort_lib(&args.data_dir).expect("no onnxruntime library in --data-dir");
    let paths = EnginePaths {
        ort_lib,
        model: args.data_dir.join("model.onnx"),
        tokenizer: args.data_dir.join("tokenizer.json"),
    };
    let before = rss::current_mb();
    let engine = GlinerEngine::load_with(&paths, &args.engine).expect("load failed");
    let labels = LabelSet::new(["person name", "full address"]);
    // Warm-up, not measured: first runs allocate the arenas.
    one_request(&engine, &labels, &textgen::generate(1, 5 * 1024), &args);
    println!(
        "RSS before load {before:.0} MB, after load and warm-up {:.0} MB, footprint {:.0} MB (batch {}, word budget {}, idle {} s, {:?})",
        rss::current_mb(),
        rss::footprint_mb(),
        args.batch,
        args.word_budget,
        args.idle_secs,
        args.engine
    );
    println!("| concurrency | size | requests | p50 | p95 | peak RSS | RSS after idle |");
    println!("|---|---|---|---|---|---|---|");
    for (n, size) in args.sizes_kb.iter().enumerate() {
        let last = n + 1 == args.sizes_kb.len();
        run_row(&engine, &args, *size, last && args.idle_secs > 0);
    }
}
