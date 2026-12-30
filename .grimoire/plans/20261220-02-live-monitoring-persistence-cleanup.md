<!-- plan
status: done
phase: 1 of 2
-->
# Plan: Live Monitoring Persistence & Cleanup

_Run or resume: read `references/plan-execute.md`._

**Goal:** Pulihkan riwayat pendek Live Monitoring setelah restart tanpa write per request/chunk dan tanpa menyimpan arsip yang terus tumbuh.
**Branch:** `feat/live-monitoring-dashboard` (lanjut dari `d0e57de` di checkout ini; jika memilih worktree terpisah, gunakan `feat/monitoring-persistence` dari HEAD tersebut).
**Commits:** Satu commit lokal per task (`T<n>: <summary>`), tanpa push/merge. Pertahankan `mockup/` untracked. Jangan menimpa log dashboard lama yang masih bertanda in-progress; konfirmasi transisi sebelum eksekusi.
**Approach:** Satu row `kv(scope='monitoring', key='checkpoint.v1')` dengan atomic UPSERT pada PK `(scope,key)`. Tidak perlu migrasi. Append-only perlu pruning, tabel time-series memberi query historis yang belum diperlukan. Simpan kebijakan di settings, bukan di checkpoint.
**Assumptions:** Satu proses writer per DB. Default flush 5 menit, recent TTL 24 jam. Hard cap 1 MiB = 1,048,576 byte UTF-8 untuk value, bukan ukuran file DB/WAL. Crash bisa kehilangan data sejak flush sukses terakhir. Sampel yang lebih pendek dari interval flush mungkin seluruhnya kedaluwarsa saat crash. UI dan dokumentasi harus menjelaskan ini.
**T3 ruling (2026-12-20):** T3 owns the private coordinator and test injection points. T4 adapts authenticated endpoints and T5 owns launcher wiring. Transaction helpers are allowed so checkpoint and settings/import share a commit point; if the private interface needs adjustment, the cost is confined to the T4/T5 adapters and T3 tests, with no public or schema change.
**Approval gates:** Persetujuan implementasi mencakup kontrak API T4 dan fitur `signal` pada Tokio yang sudah dipakai (T5, termasuk perubahan lockfile transitif yang diperlukan). Tidak ada dependency langsung baru atau perubahan schema. Jika resolusi offline gagal, laporkan sebelum mengambil dependency.
**Out of scope:** Pruning usage/billing/requestDetails, VACUUM otomatis, tuning WAL, migrasi, backup fisik, multi-writer, perubahan pengukuran OS, cache serialisasi SSE dan mengubah refresh 2 detik.
**Security:** Kebocoran data di disk/backup → T1/T2 `checkpoint_privacy`, `checkpoint_backup`; checkpoint rusak/besar → T2 `checkpoint_invalid`; clear/patch tanpa otorisasi atau stale write setelah hapus → T3/T4 `checkpoint_ordering`, `monitoring_settings_auth`.
**Created:** 2026-12-20 18:07 (+07:00)
**Updated:** 2026-12-21 14:40 (+07:00)
**T4 seam ruling (2026-12-20):** T4 may use an injected private `PersistenceCoordinator` trait for route/policy tests; T5 alone owns production startup/shutdown wiring. This avoids waiting on launcher work while keeping the seam private, with low adapter cost limited to `ProductionState`, test router construction, and focused API tests.
**T4 recovery (2026-12-20):** User approved three explicit regressions because the first T4 pass lacked direct assertions for TTL-decrease dispatch, clear preservation of active/billing state, and import validation ordering. Recovery cost was limited to the existing private fake seam and focused API tests; no launcher or public API scope was added.
**T6/T7 rulings (2026-12-21):**
- Ruling: Kept `playwright.production.config.ts` untouched for `production-auth.spec.ts` and added `playwright.monitoring-persistence.config.ts` + `scripts/run-monitoring-persistence-e2e.mjs` (ephemeral free port) - avoids breaking existing production-auth E2E and lets real server restarts run cleanly even when port `20127` is externally occupied - cost if wrong is one extra config/runner file inside `frontend/web/` (2026-12-21).
- Ruling: In T7 phase 2/3, asserted `recent.length === 0` (and `Recent requests: 0 / 100` after restart) rather than `checkpoint row === null` right after visiting `/dashboard/live-monitoring`, because visiting the page legitimately records one health sample flushed on graceful shutdown while `Off` deletes the row completely - matches the existing backend coordinator contract without modifying working Rust code (2026-12-21).

## Tasks

Path relatif: `S = apps/server/src`, `W = frontend/web`, `F = W/src/features`. Urutkan task sesuai dependensi; test-first dengan jam terkontrol, DB sementara, tanpa data produksi. Rekam red/green dan review sebelum commit.

### [x] T1. Kontrak checkpoint, expiry, dan pemulihan ring (revised)

- Waits on: none. Jalankan `ui-design` langkah 1–3: konfirmasi `DESIGN.md`, `W/src/app.css` dan pola `SettingsPage` sebagai acuan T6; tidak perlu desain baru.
- Files: `S/shared/http/monitoring.rs`, `monitoring/{guard,buckets,metrics}.rs` di direktori yang sama, `S/shared/http/monitoring_metadata.rs`, `S/features/monitoring/health.rs`; baru `S/shared/http/monitoring/{checkpoint,checkpoint_tests}.rs`.
- Interface: `MonitoringCheckpointV1` terpisah dari snapshot SSE; versi, `savedAtMs`, terminal recent dengan `completedAtMs`, timing relatif stage, bucket epoch 5 detik + peak total/per model, health history bertimestamp. Salin ring di bawah lock singkat, jangan serialize/await saat lock. Validasi allowlist dua arah termasuk label, stage dan alasan; simpan hanya sinyal loop yang sudah diringkas, tidak fingerprint, payload, teks error mentah, header, prompt atau raw key.
- Retention: recent ≤100, umur sejak completion < TTL; 180 bucket/15 menit, ≤6 model + `other`; health ≤60 sampel dan <120 detik berdasarkan timestamp, bukan asumsi laju probe. Simpan waktu UTC epoch, bukan `Instant`. Prune saat baca, flush, restore, perubahan TTL dan sweep per menit termasuk saat Off. Pangkas tertua per ring sebelum melebihi 1 MiB (recent dulu, lalu sampel health, lalu kolom waktu bucket serempak); batasi field/array sebelum encoding, hindari serialisasi penuh berulang per item.
- Restore: jangan pulihkan active, counters koneksi, uptime, baseline probe, state loop atau ID internal lama yang bisa bertabrakan. Bedakan recent yang dipulihkan dari metrik proses baru. Jangan menggambar nol palsu selama downtime: pertahankan penanda gap per bucket terputus untuk T6, tanpa mengubah tipe array count lama.
- Waktu: berikan `nowMs` eksplisit ke fungsi expiry/restore untuk test deterministik (clock auth hanya berdetik); gunakan monotonic untuk timer proses saja. Uji rollback tanpa menggeser bucket mundur atau memperpanjang TTL data masa depan.
- Test: `checkpoint_privacy`, `checkpoint_bounds`, `checkpoint_restore`: data sintetis sensitif absen, UTF-8 tepat batas/lebih, sampel tepat TTL dibuang, masa depan/clock skew aman, ID unik setelah boot, model sejajar, active baru tidak tercampur, tidak ada replay fingerprint atau metrik proses lama.
- Verify: `cargo test --workspace --lib --offline --locked checkpoint` → semua lulus; catat ukuran fixture penuh sebelum/sesudah pembatasan.

### [x] T2. Storage terisolasi dan proteksi export/import (revised)

- Waits on: T1
- Files: baru `S/features/monitoring/{checkpoint_repo,checkpoint_repo_tests}.rs`; edit `S/features/monitoring/mod.rs`, `S/features/settings/{export_repo,import_repo,legacy_9router}.rs` sesuai jalur bersama, `S/shared/db_core/mod.rs` bila perlu.
- Interface: load terbatas, upsert atomik, hapus key spesifik, summary byte via `length(CAST(value AS BLOB))`; tolak oversize di SQL sebelum memuat value. Validasi versi, dimensi, rentang dan urutan timestamp. Data rusak/versi asing → boot kosong + peringatan tanpa isi; hapus checkpoint v1 rusak/kedaluwarsa, jangan hapus versi/key asing. Read error sementara bukan data rusak; jangan overwrite checkpoint yang belum bisa dibaca.
- Exclude scope internal dari export JSON/portable dan tolak injeksi scope saat import termasuk legacy sebelum mutasi. Import DB sukses menginvalidasi riwayat lama melalui T3/T4; gagal tidak mengubahnya. Jangan ubah perilaku recovery untuk scope lain.
- Test: `checkpoint_invalid`, `checkpoint_backup`, `checkpoint_upsert`: 1000 overwrite → ≤1 row dan ≤1 MiB; kegagalan transaksi mempertahankan value terakhir; clear idempoten, KV lain dan tabel usage tidak berubah. Ukur logical bytes terpisah dari ukuran DB/WAL, tanpa menjanjikan penyusutan fisik.
- Verify: `cargo test --workspace --offline --locked checkpoint` dan `cargo test --workspace --offline --locked import` → lulus termasuk rollback.

### [x] T3. Satu worker untuk flush, cleanup dan clear (revised)

- Waits on: T1, T2
- Files: baru `S/features/monitoring/{persistence,persistence_tests}.rs`; edit `S/features/monitoring/mod.rs`, `S/shared/http/{state,monitoring}.rs`, `S/features/monitoring/{health,stream}.rs`.
- Interface: satu coordinator per DB, bukan per SSE client. Serialkan tick, reconfigure, clear, import dan shutdown dengan antrean bounded; coalesce missed ticks, jangan menumpuk retry. Jalan tanpa dashboard terbuka, gunakan sampel yang tersedia, tidak menambah probe per write. Skip write bila tidak ada perubahan bermakna. Gagal write → simpan last success, status error aman dan coba lagi pada interval berikutnya; tidak blokir gateway.
- Off: disable flush/restore dan hapus row secara atomik bersama setting; memory tetap live dan TTL tetap berlaku. Re-enable menjadwalkan flush berikutnya dari ring yang masih valid. TTL dipersingkat → prune RAM dan checkpoint segera, tidak hidup lagi jika TTL dinaikkan. Clear: delete durable dulu, reset recent, fingerprint, health dan bucket historis, pertahankan guard aktif serta baseline concurrency aktif, kirim notifikasi SSE. Tidak ada flush stale setelah sukses; request aktif boleh masuk recent ketika selesai setelah clear.
- Test: `checkpoint_ordering`, `checkpoint_off`, `checkpoint_busy`: race clear vs flush, interval berubah saat tick, import vs outstanding write, clear dua kali, DB locked, gagal delete tidak melaporkan sukses, TTL saat Off, tanpa subscriber dan banyak tab, nol write per chunk.
- Verify: `cargo test --workspace --offline --locked checkpoint` → lulus; buktikan write count berdasarkan interval, bukan request.

### [x] T4. Settings, status storage dan mutation terotorisasi

- Waits on: T3
- Files: `S/features/settings/{handlers,repo,import_repo}.rs`, `S/features/monitoring/mod.rs`, baru `S/features/monitoring/history.rs`, `S/{routes,api}.rs`, `S/api_tests/mod.rs`, baru `S/api_tests/monitoring_settings_tests.rs`.
- Interface (API baru/perubahan): GET/PATCH `/api/settings` tambah integer `monitoringFlushIntervalMinutes` ∈ {0,1,5,15,30,60} dan `monitoringRecentRetentionHours` ∈ {1,6,12,24,72,168}. Missing pada DB lama → 5/24, PATCH parsial tidak reset field lain. Invalid input → 400 tanpa efek. Terapkan policy tanpa restart melalui T3, juga setelah import sukses; jangan menerima field status dari client.
- `GET /api/monitoring/history` → summary saja: `storedRequests`, `capacity`, `checkpointBytes`, `maxBytes`, nullable `lastSavedAtMs`, `lastCleanupAtMs` (sweep sukses proses ini), `status` (off/empty/saved/error). `DELETE /api/monitoring/history` → clear T3, 204 setelah sukses. Gunakan `authenticate_production`, `authorize_mutation`, origin dan cookie handling sesuai pola settings. DB tidak tersedia → status unavailable, mutasi persistence gagal jelas tanpa mematikan SSE.
- Validasi policy bersama pada PATCH (termasuk Advanced JSON) dan import sebelum transaksi penggantian DB. Import invalid → tolak tanpa menghapus data; setting lama yang ada tetapi invalid saat boot → persistence nonaktif tanpa delete, laporkan error sampai diperbaiki. Jangan biarkan form Advanced JSON lama menimpa nilai kartu khusus. Tambah regresi di `S/api_tests/database_routes_tests.rs` dan `W/tests/feature-logic.test.ts` (T6).
- Test: `monitoring_settings_auth`, `monitoring_settings_policy`: denied/cross-origin tanpa efek, enum invalid termasuk float/string/null, settings lama, rollback, import policy, bytes benar, TTL turun segera, clear menjaga usage/billing dan active.
- Verify: `cargo test --workspace --offline --locked monitoring_settings` dan `cargo test --workspace --offline --locked settings` → lulus.

### [x] T5. Restore saat boot dan final flush berbatas waktu

- Waits on: T4
- Files: `apps/server/Cargo.toml`, `Cargo.lock`, `S/{main,api}.rs`, `S/shared/http/state.rs`, `S/features/monitoring/{persistence,stream}.rs`, baru `apps/server/tests/monitoring_restart.rs`.
- Interface: aktifkan Tokio `signal` bila belum ada; pakai instance tracker/health yang sama dengan router, restore setelah load settings sebelum menerima trafik. Jangan spawn worker ganda di fixture atau saat clone state. Tanpa DB tetap in-memory. SIGINT/Ctrl-C dan SIGTERM Unix → Axum graceful shutdown, hentikan timer dan tutup SSE, drain maksimum 5 detik, final flush tunggal bila enabled dengan budget tambahan 6 detik termasuk DB busy. Timeout → laporan aman dan keluar tanpa menunggu subscriber tanpa batas.
- Urutan: restore setelah migrate dan legacy import, bukan otomatis di constructor `ProductionState`. Pertahankan fixture tanpa schema di `S/api_tests/monitoring_stream_tests.rs`; uji terpisah pada DB termigrasi. Pastikan worker berhenti sebelum pool ditutup, koordinasikan pembatalan SSE di `S/shared/http/sse.rs` bila diperlukan. Jangan lakukan query checkpoint di jalur refresh SSE.
- Test: `monitoring_restart` pada DB sementara: sinyal dengan SSE terbuka, restart sebelum interval, Off, checkpoint kedaluwarsa, crash sebelum flush pakai checkpoint lama, startup rusak, lock DB saat shutdown, active tidak dibangkitkan. Hanya hentikan child test milik launcher sendiri.
- Verify: `cargo test --workspace --offline --locked monitoring_restart` dan `cargo test --workspace --offline --locked` → lulus; pisahkan hasil per platform yang diuji.

### [x] T6. Settings Monitoring & Retention dan tampilan riwayat

- Waits on: T4, T5
- Files: `W/src/lib/routes.ts`, `F/settings/{services/settings-api.ts,state/settings-state.svelte.ts,ui/SettingsPage.svelte,ui/SettingsPage.css}`, baru `F/settings/ui/MonitoringRetentionCard.svelte`, `F/settings/logic/` types/helper, `F/live-monitoring/logic/{types,monitoring-pure}.ts`, `F/live-monitoring/ui/{ActiveStreamsChart,SystemHealthPanel}.svelte`, `W/tests/live-monitoring.test.ts`, `W/package.json` bila perlu registrasi test.
- Interface: dua select di `/dashboard/settings`, status storage T4 dan refresh saat buka/simpan/clear/manual. Tampilkan kapasitas, bytes logis, waktu simpan/cleanup dan error yang dapat ditindaklanjuti. Jelaskan TTL vs cap, Off menghapus salinan disk dan tidak mematikan live view. Konfirmasi Off dan Clear, batal tanpa mutation, disable saat pending, feedback accessible, tanpa inline CSS. Clear tidak menghapus billing atau request aktif. Render chart dengan gap downtime tanpa interpolasi atau tooltip palsu; reset pin/selection stale ketika riwayat dihapus.
- Test: `monitoring_retention_ui` dan chart helper: format bytes, belum pernah save, disabled/error, status terbaru setelah mutation, gap dan data kosong, CSP.
- Verify: `npm --prefix frontend/web run test:unit && npm --prefix frontend/web run check && npm --prefix frontend/web run build` → lulus, 0 diagnostics, CSP hashes valid.

### [x] T7. Bukti end-to-end, biaya penyimpanan dan dokumentasi

- Waits on: T1–T6
- Files: `README.md`, baru `W/tests/monitoring-persistence.spec.ts`, `W/playwright.production.config.ts`, `W/scripts/run-dashboard-e2e.mjs` bila perlu; gunakan launcher autentikasi produksi pada DB dan port terisolasi.
- Interface: dokumentasikan defaults, metadata, kehilangan data saat crash, expiry, batas logis bukan ukuran file, Off/Clear bukan secure erase WAL/backup, status dan troubleshooting. Tidak ada perubahan data pengguna nyata.
- Test: `monitoring-persistence.spec.ts`: save → restart → restore → clear → restart tetap kosong; Off, cancel, settings tab lain, SSE aktif, tidak ada error CSP/console atau overflow di 375/1440 px. Inspeksi screenshot dua viewport. Ukur write count, payload maksimum dan ukuran DB/WAL di fixture banyak siklus; bedakan pemeriksaan browser dari compile-only.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked`; ulangi T6, jalankan suite E2E dengan launcher produksi termasuk spec baru serta `git diff --check` → lulus. Jangan tandai selesai bila spec tidak terpilih, gagal atau screenshot belum diperiksa.

## Review focus

- Isolasi checkpoint dari backup dan tabel billing (T2/T4); stale write setelah Clear/Off/import dan DB busy (T3–T5); waktu tanpa data bukan nol (T1/T6); bukti restart nyata serta bounded growth (T7).

## Later phases

- Phase 2: audit Data Management untuk tabel permanen; usulkan retensi, pruning dan maintenance hanya setelah pengukuran dan persetujuan terpisah.
