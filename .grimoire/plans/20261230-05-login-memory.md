# Login memory and scan filter check

**Goal:** idle RSS stays flat after a dashboard login, and the catalog scan does less repeated work.
Branch `perf/login-memory`. Coder: native, done directly (small change).

**Finding (2026-12-30):** on the VPS the live server sat at 62 MB RSS. A 23 MB glibc pool held the freed
Argon2id buffer (19 MiB). After a new login it fell to 45 MB, with no restart. In fresh local containers
the buffer stayed after 3 of 38 first logins with the current image, and after 0 of 38 with
`MALLOC_MMAP_THRESHOLD_=1048576`.

## T1: fixed mmap threshold
- Files: `Dockerfile`, `docs/docker.md`, `docs/performance.md`, `docs/deployment.md`
- Accept: image sets `MALLOC_MMAP_THRESHOLD_=1048576`; RSS after a first login stays within 1 MB of boot
  in every fresh-container trial; login time does not change.

## T2: work out `needs_fragment` once per rule
- Files: `catalog/prepare.rs`, `catalog/detect.rs`
- Accept: all existing tests pass unchanged; findings are identical; token-heavy scans are not slower.

## Results (2026-12-30, local arm64 Docker, not yet on the VPS)
- T1: first login left about 19 MB behind in 4 of 40 fresh containers before, 0 of 40 after (largest rise 0.4 MB).
- T2: findings identical on 173 texts (337 findings). Token-heavy 60 KB scan: 9.6 to 9.2 ms (3-4 %);
  60 KB of code: no change (1.5 ms). The profile had suggested up to 16 %; recursion was counted twice.
- Both Rust suites (default, `e2e-fixture`) and clippy pass.
