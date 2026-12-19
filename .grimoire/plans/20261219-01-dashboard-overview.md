<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Dashboard Overview V2

_Run or resume: read `references/plan-execute.md`._

**Goal:** `/dashboard` memberi ringkasan kondisi Routrix dalam 5–10 detik, lalu mengarahkan pengguna ke halaman detail.
**Branch:** `feat/dashboard-overview` (checkout ini).
**Commits:** satu lokal per task (`T<n>: <summary>`), tanpa push atau merge.
**Approach:** adaptasi mockup V2 dengan API dan komponen yang sudah ada. Alternatif menambah backend observability sekarang ditunda agar Overview bisa dikirim tanpa kontrak baru atau angka simulasi di produksi.
**Assumptions:** Today mengikuti UTC seperti API; chart dan top models memakai 7 hari terakhir; Active Requests tidak ikut periode. Provider Overview menyebut enabled/total, bukan healthy/available. Error terbaru hanya indikasi aktivitas, bukan status kesehatan provider. Pool `testStatus` dapat diedit pengguna dan tidak membuktikan kegagalan tes terakhir; alert pool dihilangkan sampai ada sinyal terverifikasi.
**Out of scope:** endpoint baru, perubahan schema/auth, actual provider quota/reset time, latency/uptime historis, host metrics, halaman Live Monitor terpisah, dan perubahan Serve.
**Security:** T2/T4 memastikan UI hanya memakai field yang dibutuhkan dari API dashboard existing; jangan render payload, prompt, credential, atau API key. Endpoint publik klien yang bisa disalin tidak boleh menyertakan query, fragment, atau userinfo.
**Created:** 2026-12-19 15:41 WIB
**Updated:** 2026-12-19 16:20 WIB

**T2 rulings:** When no authoritative deployment resolver is available, show relative `/v1` as an API path (not a URL), with a copy action, manual selection fallback, and an unknown deployment-base hint; never infer the dashboard origin. Onboarding is a current configuration checklist shown only when provider and key fetches both succeed and at least one collection is empty; API errors/unknown values never trigger it. Local Chat is the test-request CTA, not completion state.

## Tasks

Paths `dashboard/` di bawah ini relatif ke `frontend/web/src/features/`.

### [x] T1. Tetapkan aturan UI dan urutan baca
- Waits on: none.
- Files: `DESIGN.md` (read), plan ini (catat keputusan).
- Interface: jalankan `ui-design` build steps 1–3 sebelum edit UI; pertahankan shell, token `--rx-*`, dan hierarki V2: Gateway → alerts (jika ada) → Quick Stats → Provider/Usage → Live Activity → Resources.
- Test/Verify: bandingkan mockup V2 dengan `DESIGN.md` → pola kartu, status, spacing, dan stacking mobile ditetapkan tanpa style global baru.
- Keputusan T1: pertahankan `DashboardShell` termasuk sidebar 16rem dan mobile bar/drawer pada ≤860px; gunakan `--rx-*`, `.rx-card` (padding 1.25rem, border dan radius 0.85rem), tipografi sistem, dan Lucide existing, bukan palette atau style global mockup baru.
- Urutan baca: Gateway → alerts terverifikasi bila ada → Quick Stats → Provider/Usage → Live Activity → Resources; mockup adalah referensi visual, bukan sumber urutan atau data produksi. Cards Provider dan Usage boleh berdampingan di desktop; pada mobile susun satu kolom mengikuti urutan tersebut, sementara Quick Stats boleh dua kolom yang dapat menyusut dan membungkus teks.
- Status memakai teks dan warna token bersama, bukan warna saja: health berarti jangkauan API, provider enabled/total bukan healthy, SSE menampilkan keadaan koneksi yang sebenarnya; unknown/gagal tidak menjadi nol. Gunakan spacing shell `gap: 1.5rem`, konten kartu ringkas dan tautan detail; pertahankan fokus terlihat dan hindari overflow untuk nama panjang.
- Mockup menampilkan angka simulasi, quota, host metrics, dan onboarding terpisah dari shell; jangan salin itu. Onboarding tetap memakai shell dan checklist provider, key, test request sesuai T2; Resources adalah hitungan konfigurasi existing, bukan memory/disk/queue. Tidak ada perubahan `DESIGN.md` atau style global.

### [x] T2. Gateway, resource counts, dan onboarding
- Waits on: T1.
- Files: `dashboard/services/overview-api.ts`, `dashboard/state/overview-state.svelte.ts`, `dashboard/ui/DashboardOverview.svelte`, `dashboard/ui/DashboardOverview.css`.
- Interface: pertahankan API konfigurasi dan health existing; health menunjukkan jangkauan API, bukan provider readiness. Tampilkan base URL klien dari resolver deployment yang benar; bila tidak dapat ditentukan, jangan tebak dari origin dashboard. Tambahkan copy serta link Local Chat/halaman pengelolaan sesuai route existing.
- Test/edge cases: setup baru → checklist provider, key, dan test request; setup siap → ringkasan normal; API gagal → nilai `—`, bukan `0` atau onboarding palsu; clipboard gagal → URL tetap dapat dipilih manual.
- Verify: `cd frontend/web && npm run check` → lulus; uji `/dashboard` dengan gateway sehat, health gagal, fresh install, dan satu API konfigurasi gagal.

### [x] T3. Quick Stats historis dan Usage Overview

**T3 ruling:** Overview calls the existing stats endpoint with explicit `today` and `7d` periods and the existing breakdown endpoint for the same 7-day period; it does not add a backend contract. Cost is labeled estimated and displayed unknown when non-zero requests have zero cost. A truncated model response is explicitly not presented as a global ranking. Partial fetches keep each usage block independently readable.
- Waits on: T2.
- Files: overview API/state/UI/CSS di T2; reuse komponen/helper Usage bila cocok.
- Interface: `/api/usage/stats?period=today` untuk Requests, Total Tokens (input + output), Est. Cost; `period=7d` untuk daily chart dan breakdown top models menurut request pada periode sama. Gunakan label estimated; link ke Usage. Active Requests dikerjakan di T4.
- Test/edge cases: data kosong → label belum ada penggunaan; harga tidak diketahui → jangan klaim biaya nol bila API tidak mendukung penentuan itu; salah satu fetch gagal → blok lain tetap terbaca; ranking terpotong → jangan klaim persentase global tanpa denominator valid.
- Verify: `cd frontend/web && npm run check` → lulus; bandingkan angka chart, total, dan ranking dengan respons API untuk periode identik.

### [x] T4. Provider Overview, Live Activity, dan Needs Attention
- Implemented and fixture-verified; pool `testStatus` is user-editable and cannot verify a last-test failure, so no pool alert is inferred from it. Independent review remains a separate step.
- Waits on: T3.
- Files: overview API/state/UI/CSS di T2; gunakan client SSE existing jika lifecycle bisa dipertahankan.
- Interface: tampilkan enabled/total per provider dan maksimal lima request terbaru; pakai `requestedModel → model` hanya bila berbeda dan tersedia. `/api/usage/stream` mengisi Active Requests dan status koneksi. Alerts hanya untuk kondisi yang terverifikasi seperti pool gagal tes terakhir atau provider tanpa connection enabled.
- Test/edge cases: stream putus → label reconnect/disconnected, bukan Live atau Active Requests `0`; reconnect → tidak menduplikasi entri; keluar halaman → subscription dibersihkan. Jangan tampilkan kuota provider/reset time tanpa data akurat. Tidak ada alert → panel tidak dirender.
- Verify: `cd frontend/web && npm run check` → lulus; kirim request via client biasa, putus-sambung stream dan navigasi keluar → feed/status sesuai, tanpa payload atau identitas rahasia.

### [ ] T5. Verifikasi integrasi dan responsive
- Waits on: T4.
- Files: overview UI/CSS dan hasil verifikasi di task log.
- Interface: `/dashboard` tetap dapat digunakan dengan keyboard, tanpa scroll horizontal pada 390 px, dan link detail menuju halaman yang tepat.
- Test/edge cases: mobile 390 px dan desktop 1440 px; nama provider/model panjang; focus terlihat; loading, kosong, partial failure, dan disconnected; cek onboarding tidak tertukar dengan API gagal.
- Verify: `cd frontend/web && npm run check && npm run build` → lulus; jalankan pengujian browser di kedua viewport, dan laporkan terpisah apa yang benar-benar diuji, hanya dibangun, atau belum diuji.

## Review focus

- Angka dan periode konsisten dengan API; unknown tidak disamarkan sebagai nol (T2–T3).
- Enabled tidak disebut healthy, status SSE jujur, dan tidak ada data dummy atau sensitif di produksi (T4).
- Overview bisa dipindai cepat dari HP; analisis mendalam tetap di Usage (T5).
