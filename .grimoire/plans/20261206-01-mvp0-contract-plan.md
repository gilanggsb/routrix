<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: MVP-0 Contract & Decision Plan (dokumentasi saja)

**Goal:** Membekukan definisi baseline, kontrak, dan keputusan kebijakan MVP-0 (baseline hardening & reproducibility) sebagai dokumen/keputusan — tanpa implementasi, tanpa edit source, tanpa lockfile, tanpa test.

**Branch:** `feat/initial-skeleton` (baseline dokumentasi saat ini di commit `32337862cb7a55421e5fa61e4496858c21b490ee`; tidak berpindah branch)
**Approach:** Planning kontrak/keputusan dulu (opsi 1, dipilih user) — Grimoire menjadi sumber kebenaran MVP→task→dependency→acceptance; board Pragma hanya tampilan eksekusi, tanpa plugin feature-board kustom. Rejected: langsung implementasi remediasi (tidak diotorisasi oleh APPROVED_MVP_SCOPE.md); perencanaan semua fase MVP (di luar MVP-0).
**Assumptions:** (1) Arah/scope MVP disetujui (audit/APPROVED_MVP_SCOPE.md), eksekusi BELUM diizinkan — [EVIDENCE]. (2) Baseline audit: branch `audit/reverse-engineering-2026-12-06`, commit `1f3117cd...` (bukti statis; HEAD saat ini tidak diklaim identik) — [EVIDENCE]. (3) Estimasi MVP-0 15–35 PD adalah INFERENCE provisional, bukan komitmen; tidak ada keputusan daftar provider, tim, budget, atau deadline — [EVIDENCE]. (4) Semua item high-level MVP-0 berikut belum tentu perubahan yang disetujui; tiap task menandai gate keputusan/persetujuan dan apakah mengubah perilaku (deviasi disengaja dari baseline) — [INFERENCE]. (5) Branch aktif sudah sesuai task; working tree berisi file audit/.grimoire yang dibuat user dan dipertahankan.
**Out of scope:** implementasi Rust/SvelteKit; implementasi fixture harness (MVP-1); instalasi dependency atau pembuatan lockfile; validasi runtime/test/build/typecheck; provider jaringan/akses jauh; secret/env/user state; cleanup artifact eksternal; commit/merge/push; plan implementasi fase berikutnya; perubahan source code apa pun.
**Security:** paparan kredensial & bypass re-auth: covered by T0.4–T0.6; SSRF: T0.7; permission file: T0.8. Semua di level kebijakan/kontrak, bukan kode.
**Created:** 2026-12-06 17:20 (WIB) | **Updated:** 2026-12-07 (WIB) — seluruh task dokumentasi T0.1–T0.11 selesai; kebijakan T0.2–T0.10 disetujui pengguna sebagai **approval kebijakan** (bukan approval implementasi/eksekusi); detail eksekusi tersisa berstatus implementation-time detail; MVP-0 belum dieksekusi

## Tasks

Semua task ini adalah **task dokumentasi/keputusan** (file: `.grimoire/plans/decisions/` atau bagian dokumen keputusan; bukan edit source). Grup paralel P1 boleh dikerjakan paralel karena hanya menulis dokumen berbeda; task keamanan berbagi policy file (T0.5) dan remediasi source nantinya **wajib serial**.

### [x] T0.1. Pembekuan baseline & kontrak MVP-0

- Waits on: none — Parallel: P1
- Files (masa depan): `audit/BASELINE_CONTRACT.md` (baru, fase eksekusi) + catatan keputusan Grimoire
- Contract: daftar perilaku baseline yang MUST PRESERVE (routing/retry/sticky/capability/quota, skema SQLite, count inventaris 176 route/148 registry aktif), kategori bukti (statis V/VI vs runtime U), dan definisi "deviasi disengaja yang disetujui".
- Acceptance: dokumen memetakan setiap klaim ke sumber audit; status MVP-0 dinyatakan belum dieksekusi; tidak ada klaim paritas baru.
- Verify (masa depan): review manual cross-check terhadap `SOURCE_TRACEABILITY.md` -> semua klaim teranchored.
- Keputusan/gate: persetujuan isi kontrak baseline (tidak mengubah perilaku).
- Security risks: klaim paritas keliru dianggap bukti; kontrak rancu menyebabkan cutover longgar. Edge cases: HEAD ≠ baseline audit commit; item niche hilang diam-diam.

### [x] T0.2. Keputusan kanonikalisasi port (20127 vs 20128)

- Waits on: none — Parallel: P1
- Files (masa depan): catatan keputusan + `README.md`/`.env.example`/`Dockerfile`/`docker-compose.yml` (edit di fase eksekusi)
- Contract: satu port operasional kanonik + mapping script→deploy; sifat: keputusan dokumentasi dulu, perubahan script/compose = deviasi potensial.
- Acceptance: dokumen menyebut satu port kanonik, alasan, dampak per file (sumber: `package.json:9-18` vs README/Docker/compose; R-17), dan gate persetujuan deviasi.
- Verify: review dokumen -> referensi file:line konsisten.
- Security risks: salah port membuka bind publik tak disengaja (kaitan S-6). Edge: deploy lama di port lama; health check.

### [x] T0.3. Kebijakan reproducibility & lockfile (keputusan saja)

- Waits on: none — Parallel: P1
- Files (masa depan): catatan keputusan; `package-lock.json` + `.gitignore` (edit di fase eksekusi, butuh persetujuan)
- Contract: kebijakan: commit lockfile atau tidak; skandal scan (Dependabot/audit per release); definisi bukti versi terpasang. TIDAK membuat lockfile sekarang.
- Acceptance: dokumen berisi keputusan, alasan, langkah masa depan per finding S-5, dan status UNDECIDED bila menunggu persetujuan.
- Verify: review -> tidak ada instruksi instalasi yang bisa dijalankan sekarang.
- Security risks: advisory drift; supply chain saat instalasi nanti. Edge: CI tanpa lockfile; renv berbeda antar engineer.

### [x] T0.4. Kebijakan re-auth DB export/import (S-1, High)

- Waits on: none — Parallel: P2 (keamanan)
- Files (masa depan): catatan kebijakan keamanan bersama; `src/app/api/settings/database/route.js` (remediasi fase eksekusi)
- Contract: definisi "trust validasi CLI token di dalam handler" (primitif validasi bersama), daftar test negatif masa depan (forged/invalid/missing header); MENGUBAH PERILAKU (fix S-1) → butuh gate keputusan.
- Acceptance: kebijakan menyatakan validasi nilai header (bukan presence), primitif bersama dipakai lintas route sensitif, dan test fixture didefinisikan.
- Verify (masa depan): kategori test negatif route (tidak dijalankan sekarang).
- Security risks: bypass re-auth; primitif trust salah dipakai; regresi middleware. Edge: header kosong/duplikat; JWT+CLI token bersamaan.

### [x] T0.5. Kebijakan enkripsi/redaksi/export kredensial & API key (S-2, High)

- Waits on: none — Parallel: P2 (keamanan); policy file bersama → eksekusi nanti SERIAL
- Files (masa depan): catatan kebijakan; `src/lib/db/schema.js`, `settings/database/route.js`, modul backup (fase eksekusi)
- Contract: skema enkripsi secret columns dengan external key, kebijakan redaksi export/backup, rotasi, file permission backup, threat model lokal vs remote. MENGUBAH FORMAT DATA → gate keputusan + migrasi.
- Acceptance: kebijakan menetapkan kolom mana dienkripsi, bentuk export terredaksi, kebijakan kunci, dan acceptance test export.
- Verify (masa depan): kategori test export terredaksi + round-trip dekripsi.
- Security risks: kunci lemah/di-repo; export bocor; rusak DB lama. Edge: DB tanpa secret terenkripsi; rotasi kunci; restore lintas mesin.

### [x] T0.6. Kebijakan redaksi `mitmSudoEncrypted` (S-2a / R-20)

- Waits on: T0.5 (policy file keamanan bersama) — Parallel: P2
- Files (masa depan): bagian policy file T0.5; `src/app/api/settings/route.js`, `settingsRepo.js` (fase eksekusi)
- Contract: response GET/PATCH hanya `mitmSudoConfigured: boolean`; export redacted; definisi test GET/PATCH/export. MENGUBAH PERILAKU response (deviasi disengaja) → gate.
- Acceptance: kebijakan konsisten dengan T0.5 dan menyebut sifat ciphertext (bukan plaintext, kondisional).
- Verify (masa depan): kategori test response schema.
- Security risks: kebocoran ciphertext; boolean bocorkan keberadaan konfigurasi. Edge: setting belum ada; PATCH input filter.

### [x] T0.7. Keputusan konsistensi SSRF guard save/use (S-4)

- Waits on: none — Parallel: P2
- Files (masa depan): catatan keputusan; `provider-nodes/route.js`, `providers/validate/route.js`, `shared/utils/ssrfGuard.js` (fase eksekusi)
- Contract: guard dipakai di save DAN use, skema/allow-list, policy redirect, target terlarang (loopback/link-local/private/metadata). MENGUBAH PERILAKU save/validate → gate.
- Acceptance: keputusan mencakup semua field URL configurable dan test fixture probe SSRF masa depan.
- Verify (masa depan): kategori test probe (hanya dengan otorisasi).
- Security risks: probing internal; exfil kredensial; guard bypass via redirect. Edge: DNS rebinding; IPv6; URL relatif.

### [x] T0.8. Kebijakan permission file DB/backup/export (S-9)

- Waits on: T0.5 — Parallel: P2
- Files (masa depan): bagian policy file T0.5; `src/lib/db/paths.js` (fase eksekusi)
- Contract: mode `0600/0700` eksplisit saat create dir/file DB/backup/export + fsync-consistent backup. MENGUBAH PERILAKU (deviasi kecil) → gate.
- Acceptance: kebijakan menyebut semua titik create file dan verifikasi permission.
- Verify (masa depan): kategori test/inspeksi permission (runtime, nanti).
- Security risks: file DB readable luas; umask tidak konsisten. Edge: umask berbeda antar lingkungan; file lama sudah longgar.

### [x] T0.9. Disposisi basic-chat (route hilang)

- Waits on: none — Parallel: P1
- Files (masa depan): catatan keputusan; `BasicChatPageClient.js` atau route baru (fase eksekusi)
- Contract: keputusan fix route `/api/dashboard/chat/completions` ATAU retire eksplisit dengan komunikasi; tidak boleh hilang diam-diam (aturan cutover).
- Acceptance: dokumen memilih opsi, alasan, dampak, dan fixture E2E dashboard masa depan. Deviasi → gate.
- Verify: review -> keputusan konsisten dengan FEATURE_ROADMAP item 8 (P1).
- Security risks: route baru melewati auth guard; exposure chat API publik. Edge: requireLogin=false; SSE vs JSON.

### [x] T0.10. Kontrak fix urutan argumen alias `PUT /api/models`

- Waits on: none — Parallel: P1
- Files (masa depan): catatan keputusan + test kontrak; `src/app/api/models/route.js` (fase eksekusi)
- Contract: panggilan `setModelAlias(alias, model)` sesuai `aliasRepo.js:10-18`; `/api/models/alias` sudah benar sebagai referensi; satu unit/regression test.
- Acceptance: dokumen kontrak mendefinisikan perilaku benar dan fixture test argumen; fix = perbaikan bug, bukan deviasi desain.
- Verify (masa depan): kategori unit test repo/route.
- Security risks: tidak langsung; salah alias bingung access control. Edge: alias sama dengan model; overwrite alias existing.

### [x] T0.11. Definisi gerbang regresi & keamanan MVP-0 (exit gate)

- Waits on: T0.1–T0.10 — Parallel: P3 (serial, agregasi)
- Files (masa depan): `.grimoire/plans/` MVP-0 exit checklist + bagian policy keamanan
- Contract: daftar gate yang harus lulus sebelum MVP-0 dinyatakan selesai: semua keputusan approved, fixture terdefinisi, bukti terkategorikan, deviasi terdokumentasi & disetujui; daftar test keamanan regresi (forged CLI token, SSRF probe, header spoofing, cookie flags, limiter threshold) sebagai definisi, bukan eksekusi.
- Acceptance: checklist exit gate lengkap, tiap gate punya bukti yang diminta, dan status "belum lulus" eksplisit.
- Verify: review dokumen -> tiap T0.x terwakili.
- Security risks: gate dilompati; bukti statis dianggap runtime. Edge: deviasi baru muncul saat eksekusi.

## Grup paralel & rekomendasi dependency

- P1 (paralel, dokumentasi mandiri): T0.1, T0.2, T0.3, T0.9, T0.10 — tanpa file bersama.
- P2 (keamanan; drafting paralel diperbolehkan, tapi policy file bersama T0.5 dan semua remediasi source nantinya SERI): T0.4, T0.5 → T0.6, T0.8; T0.7.
- P3 (serial): T0.11 menunggu semua.
- Rekomendasi eksekusi nanti: mulai T0.5 (fondasi policy), lalu remediasi source satu per satu (serial) — tidak diotorisasi sekarang.
- Total estimasi task (inference, bukan komitmen): 18–34 PD (T0.1: 2–4; T0.2: 1–2; T0.3: 2–4; T0.4: 2–3; T0.5: 3–6; T0.6: 1–2; T0.7: 2–4; T0.8: 1–2; T0.9: 1–2; T0.10: 1–2; T0.11: 2–3). Konsisten dengan rentang MVP-0 15–35 PD dari APPROVED_MVP_SCOPE.md.

## MVP-0 exit gate

Semua task T0.1–T0.11 approved + checklist T0.11 terpenuhi; setiap deviasi dari baseline punya keputusan terdokumentasi dan persetujuan eksplisit; belum ada klaim paritas tanpa fixture.

**Status 2026-12-07:** seluruh task dokumentasi T0.1–T0.11 selesai; kebijakan T0.2–T0.10 **disetujui pengguna sebagai approval kebijakan** (port kanonik 20127 meng-override usulan 20128; commit `package-lock.json` sebagai future execution policy; re-auth validasi nilai token; enkripsi at-rest external key dengan export umum kredensial **opsi B encrypted-envelope**; GET/PATCH settings boolean-only dengan export `mitmSudoEncrypted` **opsi A redaksi penuh** dan semantik import tercatat; SSRF guard save+use default-deny + proteksi redirect; permission 0700/0600 + backup fsync-consistent; restore/fix basic-chat; `setModelAlias(alias, model)`). Persetujuan kebijakan **bukan** persetujuan implementasi/eksekusi: semua gate eksekusi terbuka dan detail eksekusi (provider/encoding kunci, enumerasi final SSRF, remediasi legacy permission, kontrak auth/fixture T0.9) berstatus **implementation-time detail**. Exit gate T0.11: **NOT PASSED**; MVP-0 belum dieksekusi.

**Amendemen 2026-12-08 (append-only):** status di atas tetap historis as-of 2026-12-07. Pengguna kemudian mengotorisasi implementasi/test lokal dan menerima MVP-0 revised scope terhadap target Rust + SvelteKit pada branch `feat/initial-skeleton`, base HEAD `29d707df362b173181091747898316844b2d8dc1`, ditambah dirty snapshot yang di-hash. Historical audited Node baseline tetap branch `audit/reverse-engineering-2026-12-06` commit `1f3117cd4102fa576654301a7d7f7b207361492b`; absent Node source paths N/A sebagai lokasi edit, sedangkan applicable historical behavior **DEFERRED**. G4 diterima retrospektif pada 2026-12-08: syarat approval-before-implementation asli tidak terpenuhi; revised-scope gate dapat ditutup, original production/historical gate tetap unmet/superseded; future deviations tetap butuh prior approval. Evidence, exact matrix, limitations, phase follow-up, dan final disposition: [`../evidence/20261208-mvp0-revised-scope/closure-report.md`](../evidence/20261208-mvp0-revised-scope/closure-report.md).

## Review focus

- Task yang paling berisiko salah tafsir jadi izin eksekusi: T0.3 (lockfile) dan T0.5 (enkripsi) — keduanya wajib berstatus keputusan/kebijakan saja.
- Coverage: 11 concern audit → 11 task; korespondensi S-1..S-9, R-6, R-8/R-17 tercantum per task.
