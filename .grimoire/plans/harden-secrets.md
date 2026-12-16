# Plan: harden-secrets (DRAFT v3, belum disetujui)

Branch: `fix/harden-secrets` (dari `development`)
Detail temuan kode: `.agent/routrix-4changes-explore.md`
Semua task CODER = native (Rust, lihat memory: agy/opencode bermasalah di routrix).

## Keputusan (dari user)
- Gateway key: DB hanya menyimpan hash SHA-256 polos (portable antar mesin). Server menolak plaintextKey < 32 karakter.
- Provider key: tetap reversible (harus dikirim ke upstream). Export/import wajib bisa pindah mesin dengan aman: bundle v2 dibungkus passphrase (Argon2id + AES-256-GCM).
- session_key disegel master key. Key file wajib di production. Auth-only mode dihapus.
- CSP: buang 'unsafe-inline' dari script-src DAN style-src.
- Argon2: crate `argon2` belum ada di lockfile. Tanya user lagi sebelum T3 (butuh akses registry, lalu `cargo deny check`). T5 memakai crate yang sama.

## Temuan export saat ini
- Bundle v1 = JSON, secret disegel dengan master key mesin ini. Import di mesin lain GAGAL (master key beda). Jadi provider key belum bisa dipindah.
- `providerNodes.data` diekspor mentah (tanpa seal/redact).
- Response export tidak punya `Cache-Control: no-store`.

## Tasks (urutan eksekusi)

### T1: keyHash + lookup via hash
- Goal: kolom `keyHash` (SHA-256 hex) + unique index. Backfill dari key lama (buka sealed key sekali pakai master key). `resolve_api_key_for_request` cari via hash, tanpa scan+decrypt.
- Files: db_core/migrations.rs + mod.rs (schema v6, `migrate()` terima key provider), main.rs, features/keys/repo.rs, handlers keys (validasi panjang plaintextKey >= 32).
- Acceptance: key lama tetap valid setelah migrasi; key salah ditolak; compare constant-time; backup `pre-schema-v6.sqlite` dibuat; key pendek ditolak; test rust hijau.
- CODER: native

### T2: buang sealed gateway key, export/import gateway key pakai hash
- Goal: kolom `key` tidak lagi menyimpan ciphertext. Export membawa `keyHash` + metadata. Import menerima hash. Format import lama (sealed/plaintext) tetap diterima lalu di-hash.
- Files: features/keys/repo.rs (hapus `get_api_key_decrypted`), features/settings/export_repo.rs, import_repo.rs, settings/repo.rs (rotasi master key).
- Acceptance: tidak ada plaintext/ciphertext gateway key di DB; export lalu import ke DB lain: key lama masih valid; test export/import hijau.
- CODER: native

### T3: Argon2id untuk password
- Goal: auth.json format v2 (Argon2id, PHC string). Reader v1 (PBKDF2) tetap jalan. Login sukses menulis ulang v1 ke v2.
- Files: Cargo.toml, features/auth/config.rs, config_codec.rs, mod.rs, handlers.rs, shared/http/mod.rs (concurrency limit), state.rs, bin/provision_test_auth.rs, bin/reset_password.rs, test terkait (~9 file).
- Acceptance: login lama (v1) berhasil lalu file jadi v2; password salah ditolak; reset_password tetap set ke default; memori Argon2 x concurrency masuk akal; `cargo deny check` lolos.
- CODER: native

### T4: segel session_key dengan master key
- Goal: `session_key` di auth.json tersimpan sebagai envelope `rtxe:v1:...`. `--key-file` wajib di production, auth-only mode dihapus.
- Files: features/auth/config_codec.rs, config.rs, main.rs (urutan load: master key dulu), shared/security/redaction.rs (API bytes/hex), bin/reset_password.rs (blob tetap opak).
- Acceptance: auth.json tidak berisi session key mentah; file lama (raw) dibaca lalu disegel ulang; reset_password tidak merusak blob; start tanpa key file ditolak dengan pesan jelas; test hijau.
- CODER: native

### T5: export/import v2 dengan passphrase (provider key portable dan aman)
- Goal: export membuat bundle v2: seluruh isi bundle dienkripsi AES-256-GCM, kunci dari passphrase via Argon2id (salt, parameter KDF, nonce di header envelope). Import mendeteksi v2, minta passphrase, unwrap, lalu re-seal dengan master key mesin tujuan. Passphrase minimal 12 karakter. Jalur v1 tetap bisa diimpor di mesin yang sama.
- Files: features/settings/export_repo.rs, import_repo.rs, handlers.rs (passphrase lewat header/body), shared/security (fungsi wrap/unwrap bundle), frontend settings (DatabaseRecoveryCard.svelte, settings-api.ts, settings-state): input passphrase di dialog export dan import.
- Acceptance: export di mesin A, import di mesin B (master key beda): provider key berfungsi; passphrase salah ditolak tanpa mengubah DB; bundle tidak berisi plaintext secret yang terbaca tanpa passphrase; test baru untuk tiga kasus itu; e2e export/import tetap hijau.
- CODER: native

### T6: tutup celah export lain
- Goal: (a) `providerNodes.data` disegel/di-redact di export dan saat insert; (b) response export diberi `Cache-Control: no-store`; (c) tes yang memastikan secret node tidak bocor dan header no-store ada. Rotasi master key ikut menyentuh providerNodes kalau sekarang disegel.
- Files: features/settings/export_repo.rs, features/providers/node_repo.rs, node_handlers.rs, settings/repo.rs, handlers.rs, test.
- Acceptance: tidak ada secret mentah di export `providerNodes`; header no-store ada di response export; test hijau.
- CODER: native

### T7: CSP tanpa 'unsafe-inline' (script dan style)
- Goal: hash inline bootstrap script saat build, server memakai hash itu. Inline style (`app.html:9`, `style={}` di DailyUsageChart.svelte, UsageBreakdown.svelte) diganti class/CSS atau CSSOM, lalu 'unsafe-inline' dibuang dari style-src.
- Files: frontend/web/vite.config.ts / svelte.config, app.html, DailyUsageChart.svelte, UsageBreakdown.svelte, main.rs (CSP), test security_headers_tests.rs.
- Acceptance: tidak ada 'unsafe-inline' di script-src dan style-src; login dan dashboard tampil normal tanpa error CSP di console (cek manual + e2e); test header mengecek kedua direktif.
- CODER: native

## Verifikasi akhir
`make check`, `make test-rust`, `make test-unit`, `make test-e2e`, `make build-web`.

## Catatan di luar plan (tidak dikerjakan)
- Copy legacy non-db.json (usage, request-details) di backups ditulis raw, dan file legacy asli tidak dihapus setelah migrasi. Perlu keputusan terpisah.
