<!-- plan
status: done
phase: 1 of 1
-->
# Plan: trim heap saat gateway idle

_Run or resume: load the grimoire-plan skill, read its `references/plan-execute.md`. Each `Read first` path names its skill._

**Goal:** RSS turun lagi setelah burst request gateway, dan log trim membuktikan apakah 214 MB heap di VPS memang memori bebas yang ditahan glibc.
**Branch:** `perf/idle-heap-trim` (dari `performance`)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Satu background task yang cek tiap 30 detik lalu `malloc_trim` saat idle - murah, tanpa dependency baru, dan hasilnya terukur. Rejected: trim di akhir tiap request (mengunci arena terlalu sering); ganti ke jemalloc/mimalloc (dependency baru, sebabnya belum terbukti); cron restart (request yang lama terputus).
**Assumptions:** Ukuran Small: server dan docs, satu sesi. Interval jadi konstanta, bukan setting. Request yang gagal sebelum attempt pertama ke provider tidak memicu trim. CODER kedua task: native. Ruling (2027-01-01): log ditulis untuk trim pertama dan trim yang membebaskan minimal 1 MiB, supaya traffic ringan tidak menggeser log request dari buffer 500 entri; kalau salah, trim tanpa hasil tidak terlihat di log.
**Out of scope:** ganti allocator, batas ukuran body, endpoint heap profiling, deploy, push, merge.
**Security:** none: tidak ada input baru; log hanya berisi angka RSS dan durasi.
**Created:** 2027-01-01 05:53 WIB
**Updated:** 2027-01-01 06:20 WIB

## Tasks

### [x] T1. Task trim saat idle, dengan log RSS sebelum/sesudah

- Loaded: grimoire/references/code-rules.md, grimoire-perf/references/general.md, grimoire-perf/references/backend.md; skills: grimoire-plan

- Waits on: none
- Read first: `grimoire/references/code-rules.md`, `grimoire-perf/references/general.md`, `grimoire-perf/references/backend.md`
- Files (di `apps/server/src`): `features/monitoring/heap_trim.rs` (new), `features/monitoring/mod.rs` (edit), `shared/http/live_usage.rs` (edit), `api.rs` (edit, spawn di router production)
- Interface:
  - `UsageLiveTracker::activity() -> (started: u64, active: usize)`, dari `next_id` dan `active` yang sudah ada. Tidak memakai `MonitoringTracker`, karena daftar aktifnya dibatasi 100.
  - `TrimPolicy::should_trim(now, started, active) -> bool`: logika murni tanpa I/O.
  - `spawn_idle_trim(...)`: memegang `Weak<UsageLiveTracker>`, memanggil `release_free_memory()`, lalu menulis satu baris ke console log.
- Aturan: trim jika ada request baru sejak trim terakhir, tidak ada yang aktif, dan sepi 30 detik. Jika terus sibuk, trim paling sering tiap 10 menit.
- Test: `trims_once_after_quiet_period`: true sekali, lalu false sampai ada request baru.
- Test: `waits_while_active_or_recent`: false saat ada stream aktif atau sepi kurang dari 30 detik.
- Test: `trims_under_constant_traffic`: true setelah 10 menit sibuk, tidak lebih sering.
- Test: `dropped_guard_leaves_no_active`: guard yang di-drop tanpa finish membuat `active` kembali 0.
- Edge cases: restart dari dashboard: `Weak` gagal di-upgrade, task lama berhenti. RSS tidak terbaca: tetap trim, log tanpa angka. macOS/musl: task tidak di-spawn.
- Verify: `cargo test` dan `cargo clippy --all-targets -- -D warnings` di `apps/server` -> lulus
- Verify: image Linux lokal, burst dengan `scripts/perf/load.py` ke provider palsu, ukur dengan `scripts/perf/rss-sample.sh` -> log trim muncul setelah idle, angka RSS sebelum/sesudah dilaporkan

### [x] T2. Docs: kapan trim jalan

- Loaded: none; skills: grimoire-plan

- Waits on: T1
- Read first: `none: hanya docs`
- Files: `docs/performance.md` (edit, "What uses RAM and why" dan "Troubleshooting high RAM"), `docs/docker.md` (edit, bagian Memory)
- Interface: jelaskan trim saat idle, contoh baris log, dan angka hasil ukur T1
- Test: none: hanya docs
- Edge cases: none: hanya docs
- Verify: `git diff --check` -> bersih; interval di docs sama dengan konstanta di kode

## Review focus

- Trim mengganggu latency saat sibuk: durasi trim dicatat, dibatasi 10 menit sekali: covered by T1
- Trim tidak menurunkan RSS, artinya dugaan salah: angka sebelum/sesudah di log: covered by T1

## Setelah kamu deploy

- Baca log trim di VPS setelah beberapa jam traffic asli.
- RSS turun jauh: dugaan benar, selesai. RSS tetap tinggi: memori masih dipegang atau terfragmentasi, lanjut plan heap profiling.
