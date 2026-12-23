Signature: checkpoint_invalid_foreign_revision_and_key_are_preserved
Symptom: Loading a foreign revision at the v1 storage key removed it and allowed the next v1 write; an oversized row was also removed without determining ownership.
Reproduce: On `feat/live-monitoring-dashboard` at the T2 recovery baseline, run `cargo test --workspace --offline --locked checkpoint_invalid_` against synthetic SQLite fixtures. The two preservation tests now pass.
Cause: The load path validated the v1 shape before checking the payload revision, and the SQL size predicate conflated an oversized row with no row.
Fix: Classify bounded rows before v1 decode, preserve oversized rows without fetching their values, and revalidate in the write transaction. Report only fixed warning reasons.
Same pattern: The old write preflight also conflated oversized rows with missing rows; both paths now use the same bounded read.
Evidence: Current red: foreign UPSERT failed to return `UnsupportedVersion`; oversized row length fell from 1,048,599 to zero. Green: checkpoint 15/15, import 21/21.
Files: `apps/server/src/features/monitoring/checkpoint_repo.rs`, `apps/server/src/features/monitoring/checkpoint_repo_tests.rs`.
