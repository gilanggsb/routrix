<!-- plan
status: blocked
phase: 1 of 1
-->
# Plan: Check for updates dan Update now di Settings

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** User bisa cek dan memasang release baru dari Settings, tanpa memberi app akses Docker.
**Branch:** `feat/in-app-update` dari `development`
**Commits:** satu per task (`T<n>: <summary>`), tanpa push. Plan ini disalin ke `.grimoire/plans/20261229-03-in-app-update.md` dan ikut di commit T1.
**Approach:** App cuma menulis tanda "minta update". Helper systemd di host yang memilih versi, memverifikasi, dan memasang. Rejected: mount `docker.sock` (setara root di host); tombol `git pull` + build (tanpa signature, berat di server).
**Assumptions:**
- Semua task CODER native.
- Cek update hanya saat tombol diklik, tidak ada polling otomatis ke GitHub.
- Build lokal cuma melihat info release. "Update now" nonaktif di sana.
- Helper hanya mendukung deploy bundle (Compose) di Linux dengan systemd, amd64.
- Ruling: helper menyimpan digest sebagai `ROUTRIX_VERSION=X.Y.Z@sha256:...`, karena `compose.yaml` sudah memakai `ROUTRIX_IMAGE` sebagai nama repo; `make update VERSION=...` jadi otomatis menang - cost if wrong: ubah satu baris env (2026-12-29)
- Ruling: mount untuk helper ada di file compose tambahan yang dipasang `make install-updater`, jadi deploy tanpa helper tidak berubah - cost if wrong: pindah ke `compose.yaml` (2026-12-29)

**Out of scope:** memindahkan server testing dari `routrix:local`, auto-update terjadwal, update tarball tanpa Docker, menghidupkan lagi `/api/version/update`.
**Security:**
- App dibobol lalu memicu update: isi request tidak pernah dibaca, dan helper cuma memasang release resmi yang lebih baru (T4).
- Image palsu: signature dicek terhadap identitas workflow release di `main`, lalu dipasang per digest (T3, T4).
- Request palsu dari browser: session, Origin, CSRF, dan password ulang (T5).
- Sisa risiko: akun GitHub atau CI dibobol. Kamu perlu mengaktifkan 2FA dan approval manual untuk release.

**Butuh approval (ikut disetujui lewat plan ini):** endpoint API baru, dan cosign sebagai dependency baru di CI dan helper (versi dan digest di-pin).
**Created:** 2026-12-29 (WIB)
**Updated:** 2026-12-30 (WIB)

## Tasks

### [x] T1. Info versi di binary
- Loaded: `Read first` files were given to the task-runner; its log does not record which were opened
- CODER: native. Waits on: none. Read first: `references/code-rules.md`
- Files: `Dockerfile`, `scripts/docker.sh`, `.github/workflows/release.yml`, `apps/server/src/features/system/`, `routes.rs`, `api.rs`
- Interface: `GET /api/system/version` (perlu session) -> `{version, commit, channel: "release" | "local"}`. Nilainya dari build arg.
- Edge cases: tanpa build arg -> `channel: "local"`, `version: null`.
- Verify: `cargo test -p server` -> test release, local, dan tanpa session lulus.

### [x] T2. Check for updates (backend dan UI)
- Loaded: `Read first` files were given to the task-runner; its log does not record which were opened
- CODER: native. Waits on: T1. Read first: `references/code-rules.md`, `references/ui-design.md`, `references/ui-design-rules.md`
- Files: `features/system/update_check.rs` (new), `UpdateCard.svelte` (new), `SettingsPage.svelte`, `settings-api.ts`, `lib/routes.ts`, test unit dan E2E
- Interface: `POST /api/system/update/check` -> `{current, latest, updateAvailable, notesUrl}`. URL GitHub di-hardcode, hasil di-cache 10 menit.
- UI: ikut `DESIGN.md` dan pola `ServerRestartCard`. Tampilkan versi, link release notes, dan command manual. Build lokal menampilkan SHA dan release terbaru sebagai info.
- Edge cases: GitHub mati, kena rate limit, atau tag aneh -> pesan error jelas, app tetap jalan.
- Verify: `cargo test -p server` dan `make test-unit` -> lulus.

### [x] T3. Signing image di CI
- Loaded: `Read first` files were given to the task-runner; its log does not record which were opened
- CODER: native. Waits on: none. Read first: `references/code-rules.md`
- Files: `.github/workflows/release.yml`, `Dockerfile`, `docs/releasing.md`
- Interface: cosign keyless menandatangani digest image. Label `io.routrix.bundle-revision` menandai versi `compose.yaml`.
- Edge cases: signing gagal -> tag dan GitHub release tidak dibuat.
- Verify: `actionlint` -> bersih. Signature baru bisa dibuktikan pada release pertama setelah merge.

### [x] T4. Helper host dan rollback
- Loaded: references/code-rules.md; skills: none
- Belum terbukti: systemd, backup GNU tar, dan container cosign sungguhan; dibuktikan di T6
- CODER: native. Waits on: T3. Read first: `references/code-rules.md`
- Files: `deploy/update-helper.sh` (new), unit systemd path + service (new), `deploy/Makefile`, `deploy/compose.yaml`, `deploy/.env.example`, `release.yml` (isi bundle), `scripts/tests/update-helper.sh` (new)
- Interface: `make install-updater` / `make uninstall-updater`. Folder request bisa ditulis app; folder status read-only untuk app.
- Alur: hapus request -> ambil release terbaru -> verifikasi -> pull per digest -> stop -> backup -> start -> health check -> tulis status. App tetap mati dari backup sampai start, supaya tidak ada data yang hilang saat rollback.
- Gagal health check: pulihkan image lama dan backup DB bersama.
- Edge cases: signature salah, downgrade, disk penuh, request ganda, jeda di bawah 10 menit, atau bundle revision beda -> berhenti sebelum app dimatikan.
- Verify: `scripts/tests/update-helper.sh` dengan Docker dan cosign palsu -> semua skenario di atas dan rollback lulus.

### [x] T5. Update now
- Loaded: `Read first` files were given to the task-runner; its log does not record which were opened
- Belum terbukti: jalan dengan helper dan systemd sungguhan; dibuktikan di T6
- CODER: native. Waits on: T2, T4. Read first: sama dengan T2
- Files: `features/system/update_apply.rs` (new), `UpdateCard.svelte`, `settings-api.ts`, test server, unit, dan E2E
- Interface: `POST /api/system/update` -> 202; 409 kalau masih berjalan; 501 kalau build lokal atau helper tidak ada. `GET /api/system/update` -> status helper.
- UI: modal password, progress per tahap, menunggu server hidup lagi, lalu hasil sukses atau rollback.
- Edge cases: password salah -> tidak ada request yang ditulis; helper diam -> UI timeout dan menampilkan command manual.
- Verify: `cargo test -p server` dan `make test` -> lulus, termasuk test bahwa `/api/version/update` tetap tidak ada.

### [ ] T6. Docs dan uji nyata
- Status: docs selesai. Uji nyata menunggu merge ke `main` dan dua release bertanda tangan.
- CODER: native. Waits on: T5. Read first: `references/code-rules.md`
- Files: `docs/deployment.md`, `deploy/README.md`, `SECURITY.md`
- Isi: cara pasang helper, alasan desain, sisa risiko, dan pemulihan manual.
- Verify: di container kedua dengan port, volume, dan nama project terpisah -> satu update sukses dan satu rollback sukses. Perlu dua release bertanda tangan, jadi dijalankan bersama kamu setelah merge.

## Review focus
- `routrix-data` dan nama container di bundle sekarang tetap; T4 harus membuatnya bisa diganti supaya uji T6 tidak menyentuh data asli.
- `make update VERSION=...` harus tetap menang atas digest yang disimpan helper (T4).
