Signature: Probe run stuck on "Checking the model", samples "Answering N of N", then 499 after 120 s

- Symptom: samples that already held enough numbers failed; run ended Inconclusive (6 of 9 valid).
- Reproduce: run a Provider probe on a model whose upstream keeps the stream open after the answer (seen: pbr/bgn/glm-5.3-flash).
- Cause: `probe/send.rs` marked a sample Complete only at EOF. Request logs: status 499, latency 120 s, no finish_reason.
- Fix: stop reading once `expected_count` numbers are parsed; the analysis reads only that many.
- Same pattern: the gateway also reads past `[DONE]` until upstream EOF (`gateway/streaming/emit.rs:100-115`). Not changed. No repo-wide search beyond probe and gateway.
- Evidence: `sample_completes_once_it_has_enough_numbers` failed before, passes after; `cargo test -p server` all pass.
- Files: `apps/server/src/features/probe/send.rs`, `apps/server/src/features/probe/run.rs`
