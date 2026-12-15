# Plan: public-release hardening (APPROVED)

Branch: `chore/public-release-hardening`

Tujuan: menutup blocker NO-GO untuk public exposure. Deploy referensi: cloudflared (backend tetap loopback). LICENSE sudah tracked.

## Keputusan user
- Tanpa nginx, systemd, firewall, atau runbook. HSTS dan rate limit global diatur sendiri oleh user di Cloudflare.
- Security header (kecuali HSTS) disetel di aplikasi.
- IP klien dibaca dari `CF-Connecting-IP`, hanya jika peer = loopback dan flag opt-in aktif.
- Default limit per key: 120 RPM, 10 concurrent. Disimpan di DB.
- `audit/` dipindah keluar dari git ke `.agent/audit/` (sudah di-exclude).

## Tasks

### T1: Supply-chain gate lokal (direct, native)
- Files: `apps/server/Cargo.lock`, `deny.toml`
- `cargo update -p serde -p serde_core` (1.0.229 -> 1.0.230); buat `deny.toml` (advisories, bans, licenses, sources, yanked = deny).
- Acceptance: `cargo deny check` exit 0; `cargo test --workspace --locked --offline` lulus; `npm audit --omit=dev` di `frontend/web` tanpa high/critical.

### T2: Pindahkan audit/ (direct, native)
- `audit/` -> `.agent/audit/` (lokal, ignored); `git rm -r --cached audit`; perbaiki referensi ke `audit/` di file tracked.
- Acceptance: `git ls-files audit` kosong; tidak ada link rusak; isi tetap ada di `.agent/audit/`.

### T3: Security headers di aplikasi (task-runner, native)
- Header: `X-Content-Type-Options: nosniff`, `Referrer-Policy`, `X-Frame-Options: DENY` + CSP `frame-ancestors 'none'`, CSP untuk bundle SvelteKit (cek inline script/hydration), tanpa HSTS.
- Acceptance: test yang memeriksa header di respons static, API, dan SSE; UI tetap jalan tanpa CSP violation (e2e).

### T4: Trusted proxy client IP (task-runner, native)
- Flag/env opt-in (mis. `--trust-cf-connecting-ip` / `ROUTRIX_TRUST_CF_IP`); header dipakai hanya jika peer loopback; dipakai oleh login lockout.
- Acceptance: test: header diabaikan tanpa flag; diabaikan jika peer bukan loopback; dipakai jika keduanya terpenuhi; README flags table diperbarui.

### T5: Default limit per key (task-runner, native)
- Key baru mendapat `rpmLimit=120`, `concurrentLimit=10` bila tidak diisi; migration sekali jalan mengisi key lama yang null; tetap bisa diubah per key.
- Acceptance: test migration + test pembuatan key; README bagian API Key Limits diperbarui.

### T6: CI + release (task-runner, opencode)
- Files: `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `README.md` (daftar validasi disamakan dengan Makefile).
- ci.yml: fmt, `cargo test --locked` (dengan/tanpa `e2e-fixture`), `cargo deny check`, `npm ci`, `npm audit --omit=dev --audit-level=high`, `npm run check`, `test:unit`, build web.
- release.yml (tag `v*`): gate yang sama, lalu build web bundle + binary `server` release, tar + sha256, upload ke GitHub Release.
- Toolchain pin: Rust 1.85, Node 22.17.

## Verifikasi akhir
`make test` sekali setelah T6. Di luar repo (tugas user): HSTS dan rate limit global di Cloudflare.
