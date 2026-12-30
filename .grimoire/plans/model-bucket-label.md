# Plan: label model asli di chart Stream concurrency (bukan "other")

## Masalah
- `resolve_bucket_key` (`apps/server/src/shared/http/monitoring/buckets.rs:255`) cuma terima nama di allowlist `known_model`.
- Model di luar allowlist (mis. `uc-deepseek-v4.1-flash`) masuk ke "other", padahal daftar request tampil nama asli.

## Keputusan
- Ganti syarat allowlist dengan `safe_model_display_name` (maks 96 byte, tanpa whitespace/control char, tanpa `sk-`/`bearer`).
- `MAX_MODEL_SERIES` = 6 tetap; kelebihan tetap ke "other".
- `known_model` untuk context window (`guard.rs:73`) tidak diubah.
- Label default: tanpa prefix provider (`uc-deepseek-v4.1-flash`). Open question: mau pakai prefix (`wz/...`)?

## Branch
- `git switch -c fix/model-bucket-label` dari `fix/live-monitoring`.

## T1 — bucket key pakai nama aman (CODER: agy)
- Goal: series per model pakai nama asli yang sudah disanitasi.
- Files:
  - `apps/server/src/shared/http/monitoring/buckets.rs` (`resolve_bucket_key`, `BucketHistory::valid`)
  - `apps/server/src/shared/http/monitoring/checkpoint_tests.rs` (assert baris ~343, ~353)
- Acceptance:
  - Nama aman yang belum dikenal jadi series sendiri.
  - Nama tidak aman (whitespace, `sk-...`, >96 byte) tetap ke "other".
  - Series ke-7 dan seterusnya tetap ke "other".
  - Restore checkpoint menerima nama aman yang belum dikenal.
  - Test baru untuk 3 kasus di atas; `cargo test` di `apps/server` lulus.

## Verifikasi
- `git diff --stat` cuma 2 file di atas.
- Jalankan full test sekali setelah T1.
- Commit: `T1: use safe model name for concurrency buckets`. Tanpa push/merge.

## Di luar scope
- Frontend `requestsForModel` untuk "other" (ambil 4 request pertama, bukan filter). Bisa jadi task terpisah.
