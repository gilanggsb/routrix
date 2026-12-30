Signature: server exited before receiving a shutdown signal / server drain timed out after 4 seconds
Symptom: After `make reset-password` and `make dev`, login fails with connection refused on `:20127`; the backend exits 4s after startup while Vite stays up on `:5173`.
Reproduce: On `feat/live-monitoring-dashboard` at `9ab7bf0`, start `server` on an isolated DB/port, wait 5.2s, and request `/health` (`cargo test --workspace --test monitoring_restart --offline --locked production_launcher_stays_alive_past_drain_timeout_and_accepts_login`).
Cause: Commit `1da5a66` wrapped the entire `axum::serve(...).with_graceful_shutdown(...)` future in a 4s `timeout`, started the 6s `shutdown_deadline` at boot, and left monitoring SSE streams open during shutdown.
Fix: Start the 5s drain timeout and 6s persistence-shutdown deadline only after `shutdown_signal()` fires, and cancel open monitoring SSE streams via a `watch::Receiver<bool>` on `MonitoringTracker` in `sse_coalesced_response`.
Same pattern: None found elsewhere in `apps/server/`.
Evidence: Red `Connection refused` after 5.2s; intermediate run caught `sigint`/`sigterm` >5s without SSE cancel; final `monitoring_restart` 11/11 and both full Rust workspace suites passed.
Files: `apps/server/src/main.rs`, `apps/server/src/shared/http/monitoring.rs`, `apps/server/src/shared/http/sse.rs`, `apps/server/src/features/monitoring/stream.rs`, `apps/server/tests/monitoring_restart.rs`.
