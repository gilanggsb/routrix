//! Scan timing guards.
//!
//! `catalog_100kb_scan_within_budget` runs in every `make test-rust`, with a debug-build
//! threshold. The `bench_*` tests are ignored and run in release:
//! `cargo test --release -p server -- --ignored bench_ --nocapture`.

use std::time::Duration;
#[cfg(not(unix))]
use std::time::Instant;

use super::catalog;
use super::rules::RuleSet;

const KB_100: usize = 100 * 1024;
const MB_1: usize = 1024 * 1024;
const MIB_32: usize = 32 * 1024 * 1024;

/// Debug-build budget for one cold 100 KB scan. About 5x the time seen on a dev machine (96 ms).
const DEBUG_COLD_BUDGET: Duration = Duration::from_millis(500);
/// A cache hit only hashes the text and clones the hits.
const DEBUG_HIT_BUDGET: Duration = Duration::from_millis(50);
/// Strict release target for 100 KB (docs/privacy-firewall.md, Performance).
const RELEASE_100KB_BUDGET: Duration = Duration::from_millis(5);

const SECRETS: &str = "token ghp_aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bD1fH3jK5 and aws AKIAIOSFODNN7ZZZZZZA \
                       mail rina.putri@corp.co.id call 0812-3456-7890\n";

/// Realistic prompt text: prose, code, and a few secrets near the middle. `salt` makes the
/// text unique, so the scan cache can not answer it.
fn prompt(len: usize, salt: u64) -> String {
    let prose = "Please review the function below and explain why the retry loop never ends. \
                 The service reads its settings at startup and logs every failed call. ";
    let code = "fn retry(client: &Client, attempts: usize) -> Result<Reply, Error> {\n    \
                for attempt in 0..attempts {\n        match client.send(&request) {\n            \
                Ok(reply) => return Ok(reply),\n            Err(err) => log::warn!(\"try {attempt}: {err}\"),\n        \
                }\n    }\n    Err(Error::Exhausted)\n}\n";
    let mut text = format!("run {salt}\n");
    let mut put_secrets = false;
    while text.len() < len {
        if !put_secrets && text.len() >= len / 2 {
            text.push_str(SECRETS);
            put_secrets = true;
        }
        text.push_str(prose);
        text.push_str(code);
    }
    text
}

/// CPU time of the calling thread. Wall time grows when other tests share the CPU; CPU time
/// does not, so the budget stays the same under a loaded test run.
#[cfg(unix)]
fn thread_cpu_now() -> Duration {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid out pointer for the whole call.
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    assert_eq!(rc, 0, "clock_gettime(CLOCK_THREAD_CPUTIME_ID) failed");
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

#[cfg(not(unix))]
fn thread_cpu_now() -> Duration {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}

fn timed<T>(run: impl FnOnce() -> T) -> (T, Duration) {
    let started = thread_cpu_now();
    let out = run();
    (out, thread_cpu_now().saturating_sub(started))
}

/// Builds the detectors and runs one scan, so lazy init stays out of later timings.
fn warm(rules: &RuleSet) -> Duration {
    let (_, init) = timed(|| {
        let _ = catalog::catalog();
        // Same shape as the timed text, so lazy regex compiles happen here.
        rules.scan_text_uncached(&prompt(8 * 1024, 0))
    });
    init
}

#[test]
fn catalog_100kb_scan_within_budget() {
    let rules = RuleSet::built_in();
    warm(&rules);
    // Best of 3 cold scans, each on a new text, so a load spike does not fail the test.
    let mut times = Vec::new();
    for salt in 1..=3 {
        let text = prompt(KB_100, salt);
        assert!(text.len() >= KB_100);
        let (hits, took) = timed(|| rules.scan_text_uncached(&text));
        assert!(hits.len() >= 3, "planted secrets not found: {}", hits.len());
        times.push(took);
    }
    let cold = times.iter().min().copied().unwrap_or_default();
    println!("100 KB debug: cold {times:?}, min {cold:?}");
    assert!(cold < DEBUG_COLD_BUDGET, "cold scan took {times:?}");

    // First call fills the cache, second call is the hit.
    let unique = prompt(KB_100, 10);
    let filled = rules.scan_text(&unique);
    let (cached, hit) = timed(|| rules.scan_text(&unique));
    assert_eq!(cached, filled);
    println!("100 KB debug: cache hit {hit:?}");
    assert!(hit < DEBUG_HIT_BUDGET, "cache hit took {hit:?}");
}

#[test]
#[ignore = "benchmark; run with --release"]
fn bench_100kb_under_5ms() {
    let rules = RuleSet::built_in();
    let init = warm(&rules);
    println!("detector init (catalog + first scan): {init:?}");
    let text = prompt(KB_100, 3);
    let (hits, took) = timed(|| rules.scan_text_uncached(&text));
    println!("100 KB release: {took:?}, {} hits", hits.len());
    assert!(!hits.is_empty());
    assert!(took < RELEASE_100KB_BUDGET, "took {took:?}");
}

#[test]
#[ignore = "benchmark; run with --release"]
fn bench_1mb_scan() {
    let rules = RuleSet::built_in();
    warm(&rules);
    let text = prompt(MB_1, 4);
    let (hits, took) = timed(|| rules.scan_text_uncached(&text));
    println!("1 MB release: {took:?}, {} hits", hits.len());
    assert!(!hits.is_empty());
}

#[test]
#[ignore = "benchmark; run with --release"]
fn bench_32mib_scan() {
    let rules = RuleSet::built_in();
    warm(&rules);
    let text = prompt(MIB_32, 5);
    let (hits, took) = timed(|| rules.scan_text_uncached(&text));
    println!("32 MiB release: {took:?}, {} hits", hits.len());
    assert!(!hits.is_empty());
}
