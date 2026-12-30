<!-- plan
status: done
phase: 1 of 1
-->
# Plan: CI PR lebih cepat (dari 6–8 menit ke sekitar 3–4 menit)

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`._

**Goal:** PR selesai dicek dalam sekitar 3–4 menit saat cache hangat, tanpa membuang satu test pun.
**Branch:** `ci/faster-pr-checks`, dibuat dari `ci-optimize`
**Commits:** satu per task (`T<n>: <summary>`), tanpa push
**CODER:** native untuk semua task. Perubahannya kecil, jadi dikerjakan langsung tanpa task-runner.
**Approach:** isi cache dari `development`, lalu jalankan job lambat secara paralel. Ditolak: runner berbayar (belum perlu) dan mengurangi test (menurunkan keamanan).
**Out of scope:** mengubah isi test, `release.yml`, `Dockerfile`, dan menghapus cache lama.
**Security:** cache hanya ditulis dari `development`/`main`, jadi PR tidak menulis cache Rust atau Docker. Izin workflow tetap `contents: read`.
**Created / Updated:** 2026-12-29 20:35 (+07:00)

## Yang berubah dari obrolan kita

- **Cache Chromium dibatalkan.** `.grimoire/evidence/ci-cache.md` sudah membahasnya: download cuma sekitar 8 detik, dan sekitar 8 detik `apt-get` tetap harus jalan.
- **Cache Docker jadi lebih penting.** Di run terbaru (PR #52), `docker-smoke` makan 6 menit dan total run 8 menit 23 detik.

## Tasks

### [x] T1. Cache diisi dari `development`, PR hanya membaca

- Waits on: none
- Read first: `references/code-rules.md`
- Files: `.github/workflows/ci.yml` (edit)
- Rust: `shared-key: test` untuk job `rust`, `shared-key: e2e-release` untuk `e2e`. `save-if` hanya di `development` dan `main`.
- Docker: `cache-to` di `docker-smoke` hanya aktif di `main`. `cache-from` tetap untuk semua.
- Job baru `warm-cache`, hanya saat push ke `development`: build release dengan perintah yang sama seperti e2e fixture (dilewati kalau cache sudah cocok), lalu build image dengan `cache-to`.
- Edge cases: `Cargo.lock` berubah di PR -> build lebih lama, tapi tetap jalan. Cache kosong -> build penuh, tidak gagal.
- Verify: parse YAML lolos; cek tiap kondisi `if`/`save-if` untuk event PR, push `development`, gate `main`, dan schedule.
- Loaded: references/code-rules.md (earlier for T2+); skills: none

### [x] T2. Pecah `rust` jadi dua job paralel

- Waits on: T1
- Read first: `references/code-rules.md`
- Files: `.github/workflows/ci.yml` (edit)
- Matrix `default` dan `e2e-fixture`, `fail-fast: false`. `cargo fmt --check` dan simpan cache hanya di `default`.
- Verify: parse YAML lolos; kedua perintah `cargo test` yang lama masih ada persis sama.
- Loaded: references/code-rules.md (earlier for T2+); skills: none

### [x] T3. Pecah `e2e` jadi dua job paralel

- Waits on: T1
- Read first: `references/code-rules.md`
- Files: `Makefile`, `.github/workflows/ci.yml` (edit)
- Target baru `test-e2e-fixture` (`test:e2e`) dan `test-e2e-production` (`test:e2e:production-auth`, lalu `test:e2e:dashboard`). `make test-e2e` tetap menjalankan ketiganya berurutan.
- Tiap job hanya build binary yang dia butuhkan. `fail-fast: false`. Nama artifact dibedakan per suite supaya tidak bentrok.
- Edge cases: jangan jalankan dua suite bersamaan di satu mesin, karena port dan `target/release/server` dipakai bersama.
- Verify: `make test-e2e-fixture`, lalu `make test-e2e-production` -> semua lolos di lokal.
- Loaded: references/code-rules.md (earlier); skills: none

### [x] T4. Update dokumentasi

- Waits on: T2, T3
- Read first: none: hanya dokumentasi
- Files: `docs/ci.md`, `docs/local-development.md` (edit)
- Isi: job dan diagram baru, `warm-cache`, target Make baru, dan aturan siapa yang menulis cache.
- Verify: nama job dan target di docs sama dengan `ci.yml` dan `Makefile`; `make test` lolos sekali di akhir.
- Loaded: none; skills: none

## Setelah selesai (butuh kamu)

- Kamu push dan buka PR. Aku tidak push atau merge.
- **PR ini sendiri belum akan secepat target.** Cache baru terisi setelah merge ke `development`. Setelah itu kita ukur 3 run PR dan catat hasilnya.

## Review focus

- `ci-optimize` berisi 17 commit yang belum ada di `development`, kebanyakan revamp halaman Privacy. PR CI ini akan ikut membawanya, kecuali revamp itu di-merge dulu.
- PR yang mengubah `Cargo.lock` akan lambat di setiap push, karena PR tidak lagi menyimpan cache sendiri. Perkiraan 5–6 menit.
- Nama check berubah, misalnya `rust` jadi `rust (default)`. Saat ini aman: `development` dan `main` tidak punya branch protection, dan ruleset `main` nonaktif.
- `actionlint` tidak terpasang di lokal, jadi validasi penuh workflow baru terjadi saat jalan di GitHub.
