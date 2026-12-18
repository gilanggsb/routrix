# Plan: ROUTRIX_ORIGIN dari .env berlaku di setiap start

Tujuan: user cukup edit `ROUTRIX_ORIGIN` di `.env` (atau `make setup`) lalu `make up`. Server meng-update origin di `auth.json`. Password, master key, dan cli-token tetap sama.

Branch: `feat/origin-from-env` (dari `main`). Plan file: `.grimoire/plans/20261218-01-origin-from-env.md`.

## T1: Tulis ulang origin saat startup (CODER: native)
- File: `apps/server/src/features/auth/config.rs`, `apps/server/src/main.rs`, `apps/server/src/bootstrap.rs`
- Tambah `AuthConfig::with_origin(origin)`: set `canonical_origin` dan `transport` (dari scheme), field lain tidak berubah.
- Tambah fungsi rewrite: baca dari disk, ganti origin, tulis lewat `replace_private_file` (atomik, 0600).
- Di `main.rs:721`: kalau `ROUTRIX_ORIGIN` diset dan hasil normalisasinya (`dashboard_origin`) beda dengan `canonical_origin`, rewrite dulu sebelum `TcpListener::bind`.
- Log info: "origin changed from X to Y". Hapus warning "stays in use" (`bootstrap.rs:327`).
- `ROUTRIX_ORIGIN` kosong: tidak ada perubahan (mode binary/systemd tetap seperti sekarang).
- Origin tidak valid (misalnya `http://` untuk non-loopback) atau rewrite gagal: server berhenti dengan error jelas, file tidak disentuh (fail closed).
- Acceptance:
  - Test: rewrite mempertahankan password hash, cli_salt/verifier, session key, flag password_change_required.
  - Test: http loopback ke https domain mengubah transport (cookie `__Host-` + `Secure`), dan sebaliknya.
  - Test: origin tidak valid ditolak, `auth.json` tidak berubah.
  - Test: origin sama, file tidak ditulis ulang.
  - Ganti password setelah rewrite tetap memakai origin baru (dari disk).
  - `cargo test` di `apps/server` lulus.

## T2: Update docs (CODER: native)
- File: `deploy/README.md`, `docs/docker.md`, `docs/deployment.md`, `docs/auth-flow.md`
- Ganti bagian "Moving to another origin": edit `.env` / `make setup`, lalu `make up`.
- Tulis jelas: kalau diset, `ROUTRIX_ORIGIN` selalu menang atas `auth.json`. Semua user harus login ulang (restart).
- Mode tanpa Docker: set `ROUTRIX_ORIGIN` saat start, atau provision ulang seperti sekarang.
- Acceptance: tidak ada lagi doc yang bilang origin terkunci saat provisioning.

## Di luar scope
- Warning "listening on 0.0.0.0" tetap ada.
- Tidak ada file lock untuk tool CLI (`reset_password`) yang jalan bersamaan dengan server; sudah begitu dari dulu.

## Verifikasi akhir
- `cargo test` penuh, lalu `git diff --stat` per task. Commit per task, tanpa push.
