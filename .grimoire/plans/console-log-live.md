# Plan (DRAFT v2): Live Console Log

Status: approved (semua task CODER = agy, atas permintaan user). Branch usulan: `feat/console-log-live`.

## Tujuan
Halaman dashboard "Console Log" di routrix, mirip 9router, tapi lebih berguna: log server tampil live, terstruktur, bisa difilter, bisa dikaitkan ke request.

## Acuan 9router (jangan salin bug-nya)
- Buffer in-memory + SSE + Clear.
- Bug yang dihindari: tanpa timestamp/level, warna salah, auto-scroll memaksa user turun, pending lines tidak dikosongkan saat clear.

## Kode yang dipakai ulang
| Kode | Status | Dipakai untuk |
|---|---|---|
| `authenticate_production`, `clear_cookie_on_denied` (`guards.rs:70,109`) | apa adanya | auth GET snapshot + SSE |
| `authorize_mutation` (`guards.rs:143`) | apa adanya | DELETE (Clear) |
| Pola route DELETE (`models/handlers.rs:136`, dipasang di `api.rs`) | contoh | wiring route Clear |
| Loop SSE `usage/stream.rs:51` (select recv + keepalive 25 dtk + closed, header `:103-111`) | refactor kecil | ekstrak jadi helper SSE generik `shared/http/sse.rs`, dipakai Usage dan Console Log |
| `Redactor` (`redaction.rs:43`) + `scrub_inline_secrets_in_value` (`executor_io.rs:176`, jadikan `pub(crate)`) | refactor kecil | redaksi baris log |
| `subscribeUsageStream` (`usage-api.ts:209`) | refactor kecil | jadikan `subscribeEventSource(url, onMessage, onError)` generik |
| Pola `UsageState` runes (`usage-state.svelte.ts:38`) | acuan | state Console Log |
| `.rx-card`, `SearchInput`, `PillToggle`, `CopyButton`, `StatusBanner`, `RecentRequestsFeed` (acuan layout) | apa adanya | UI |
| `live_usage.rs` (`broadcast<()>`) | JANGAN diubah | channel `()` tidak cocok; Console Log pakai `broadcast<LogEntry>` sendiri (hindari risiko ke Usage) |

Yang harus baru: ring buffer, skema entry, emitter di titik log, aturan lag (marker "N baris terlewat"), halaman + state.

## Desain
- `LogEntry { seq, ts, level, source, message, request_id?, provider?, model?, status?, duration_ms? }`. Terstruktur, bukan teks polos.
- `ConsoleLog`: ring buffer 500 baris + `broadcast<LogEntry>` (kapasitas 256) + global `OnceLock`. Tiap pesan lewat redaksi sebelum disimpan. Output stderr tetap ada.
- Lag di SSE: kirim event `dropped {count}`, bukan snapshot ulang.
- Endpoint: `GET /api/console-logs` (snapshot), `GET /api/console-logs/stream` (SSE), `DELETE /api/console-logs`.
- Frontend: `features/console-log/`, route `/dashboard/console-log`, item sidebar.

## Improvement (dibanding 9router)
1. Entry terstruktur: kolom waktu, level (warna benar), sumber, pesan.
2. Filter level (All/Info/Warn/Error) dan search teks.
3. Pause/resume stream tanpa kehilangan baris (buffer di client), auto-scroll hanya saat di bawah.
4. `request_id`: klik untuk filter semua baris satu request. Link ke detail request di halaman Usage (datanya sudah di SQLite).
5. Copy baris / copy semua yang terfilter.
6. Marker "N baris terlewat" saat client lambat.
7. Indikator connected/reconnecting.
Di luar scope: persist log ke DB/file, migrasi ke `tracing`.

## Tasks

### T1: Helper SSE generik (refactor, tanpa ubah perilaku)
- Files: `shared/http/sse.rs` (baru), `shared/http/mod.rs`, `features/usage/stream.rs`.
- Acceptance: Usage stream berperilaku sama; semua test Usage lolos.
- CODER: agy

### T2: Buffer ConsoleLog
- Files: `shared/console_log.rs` (baru), `shared/mod.rs`, `shared/security/redaction.rs` (scrubber dipindah ke sini dari `executor_io.rs`; `executor_io.rs` memanggil versi baru, perilaku sama), `apps/server/Cargo.toml` (tambah `serde = { version = "1", features = ["derive"] }`).
- Keputusan (user setuju): scrubber dipindah ke redaction.rs karena `executor_io` private; serde derive ditambah.
- Acceptance: unit test batas buffer, clear, redaksi secret, urutan `seq`, subscribe menerima baris baru.
- CODER: agy

### T3: Endpoint snapshot, stream, clear
- Files: `features/console_log/{mod,handlers}.rs` (baru), `api.rs`, `routes.rs` (termasuk `DASHBOARD_HTML_ROUTES`).
- Acceptance: tanpa login 401; DELETE tanpa CSRF ditolak; SSE kirim snapshot lalu baris baru; test integrasi.
- CODER: native (diganti dari agy: ManageTask DENIED di headless run)

### T4: Emitter di titik log
- Ganti `eprintln!/println!` (`main.rs:420,426,445`, `admission.rs:82`, `executor_io.rs:131,294`, `streaming.rs:99`, `outbound/types.rs:234`). Tambah baris siklus request: mulai (`executor.rs:235`), selesai/error (`executor_io.rs:283,293,308`, `streaming.rs:110,112`), fallback antar kandidat (lokasi dicari saat implementasi).
- Acceptance: request lewat gateway muncul dengan `request_id`; tidak ada secret/API key di baris; stderr tetap ada.
- CODER: native (diganti dari agy: kuota agy habis, 429)

### T5: Frontend service + state
- Files: `features/console-log/services/console-log-api.ts`, `features/console-log/state/console-log-state.svelte.ts`, refactor `usage-api.ts` jadi `subscribeEventSource` generik.
- Acceptance: `npm run check` lolos; Usage tetap jalan; state punya filter, search, pause, dropped, connected.
- CODER: native (diganti dari agy: kuota agy habis, 429)

### T6: Frontend halaman + nav
- Files: `features/console-log/ui/ConsoleLogPage.svelte`, `routes/dashboard/console-log/+page.svelte`, `lib/routes.ts`, `features/dashboard/logic/shell.ts`, `DashboardShell.svelte` (ikon).
- Acceptance: baris live muncul, filter/search/pause/clear/copy jalan, request_id filter, ikut `DESIGN.md`, build static + CSP hash lolos.
- CODER: native (diganti dari agy: kuota agy habis, 429)

### T7: Perbaikan log disconnect dan nama provider (dari temuan user)
- Goal: (a) disconnect setelah `[DONE]` terkirim bukan error; disconnect sebelum itu jadi WARN (bukan ERROR), status usage 499 tetap untuk disconnect awal. (b) Log menampilkan `Nama Node [8 char id]`; field `provider` terstruktur tetap id penuh.
- Files: `features/gateway/streaming.rs` (~:122-154,:177-260,:266-272, deteksi `[DONE]` ~:320-345), `features/gateway/executor.rs` (~:248-258), `shared/db_core/routing_models.rs` (ExecutionCandidate tambah field nama node), `features/models/candidate_repo.rs` (~:114, isi nama dari providerNodes), test terkait.
- Acceptance: test stream: client tutup setelah `[DONE]` -> tidak ada ERROR dan usage tidak 499; client tutup sebelum `[DONE]` -> WARN + 499; log "started" memuat nama node; nama kosong fallback ke id; test gateway lain lolos.
- CODER: native

### T8: Rapikan label provider dan level "trying next" (dari log user)
- Goal: (a) label provider pakai 8 karakter pertama UUID (setelah prefix `openai-compatible-chat-` atau prefix `<jenis>-` lain sebelum UUID), bukan 8 karakter pertama id; hapus id penuh dari teks pesan (tetap di field terstruktur `provider`). (b) "error ...: trying next" jadi WARN hanya bila masih ada kandidat berikutnya; bila tidak ada kandidat berikutnya, jangan tulis "trying next" (langsung ERROR "all candidates failed").
- Files: `features/gateway/streaming.rs`, `features/gateway/executor.rs`, `features/gateway/executor_io.rs` (bila ikut menyebut provider), tempat fungsi label dari T7.
- Acceptance: unit test label (id dengan prefix + UUID -> `Nama [6edf9186]`; id tanpa UUID -> fallback aman; nama kosong -> id); test: satu kandidat gagal -> tidak ada "trying next", tidak ada id penuh di message; dua kandidat, pertama gagal -> WARN "trying next"; test gateway/console_log/usage lolos.
- CODER: native

### T9: Log lebih ringkas dan mudah dibaca (nama node, chip meta)
- Goal: (a) `LogEntry` dapat field `provider_name: Option<String>` (nama node); `provider` tetap id penuh untuk filter/tooltip. (b) Pesan dipendekkan, tidak mengulang meta: started `<alias> -> <node>/<model>`, done `200 · 1.5s` (+ `node/model`), fallback `402 <node>/<model>, mencoba berikutnya`. (c) UI: baris meta jadi chip (node name, model, status, durasi), id penuh hanya di tooltip `title`; Copy memakai format pendek tanpa id penuh.
- Files: `shared/console_log.rs`, `features/gateway/executor.rs`, `features/gateway/streaming.rs`/`executor_io.rs` bila ikut menulis baris, `frontend/web/src/features/console-log/{services/console-log-api.ts,logic/console-log-view.ts,ui/ConsoleLogPage.svelte,ui/ConsoleLogPage.css}`, tes terkait.
- Acceptance: LogEntry JSON memuat `provider_name`; tidak ada id penuh di message maupun di teks UI/hasil Copy; tooltip berisi id penuh; filter request_id/search tetap jalan; fallback bila nama kosong (tampil id pendek); test backend (console_log/gateway/usage) dan frontend (check, unit, build) lolos.
- CODER: native

### T10: Modal detail per baris log (approved)
- Goal: tiap baris punya ikon kecil (Info) yang membuka modal detail. Klik chip `request_id` tetap = filter.
- Isi modal:
  1. Header: badge level, waktu lengkap, source.
  2. Ringkasan: nama node + id penuh (tombol copy), model upstream, alias/combo, status, durasi.
  3. Pesan lengkap tanpa dipotong + `detail` (teks error upstream, cause, alamat/timeout bila ada; sudah lewat scrubber, dibatasi ~4 KB).
  4. Timeline: semua baris dengan `request_id` yang sama, urut waktu dengan offset relatif (+0ms, +949ms, ...), baris yang dipilih disorot.
  5. Aksi: Copy detail (teks/JSON), Filter request ini.
- Backend: `LogEntry.detail: Option<String>` (scrub + batasi panjang), diisi di titik gagal gateway dari error upstream yang sudah tersedia. TIDAK pernah berisi body prompt/respons, header, atau secret.
- Frontend: tombol ikon per baris (aria-label "Detail"), komponen modal memakai `ModalDialog.svelte`, timeline dari entries di state (tanpa API baru).
- Constraint: `detail` hanya di ring buffer memori (maks 500 baris x ~4 KB), TIDAK ditulis ke SQLite; tidak ada perubahan skema/penulisan usage DB.
- Acceptance: modal terbuka/tutup (Esc, klik luar), fokus kembali ke ikon; detail error muncul penuh; timeline benar saat ada >1 baris per request; tidak ada id/secret yang bocor di detail; test backend dan frontend lolos.
- CODER: native

### T11: Poles modal detail (fokus + alias/combo)
- Goal: (a) fokus kembali ke ikon pemicu setelah modal ditutup lewat aksi "Filter request ini" (dan semua cara tutup). (b) Tampilkan baris "Model diminta" (alias/combo yang dikirim client, mis. `ont/deepseek-v4-pro-0813`) di ringkasan modal: tambah `LogEntry.requested_model: Option<String>` (diisi dari nilai yang sudah dipakai di baris "started"; lewat scrubber/panjang dibatasi seperti message).
- Files: `shared/console_log.rs`, `features/gateway/executor.rs` (+ executor_io/streaming bila baris selesai/error ikut mengisi), `frontend/web/src/features/console-log/{logic/console-log.ts,logic/console-log-view.ts,ui/LogDetailModal.svelte,ui/ConsoleLogPage.svelte}`, test.
- Acceptance: test fokus kembali (unit/logic atau cek handler), field muncul di JSON, modal menampilkan baris bila ada dan menyembunyikannya bila kosong; semua test lolos.
- CODER: native

### T12: Tampilan mobile Console Log
- Goal: halaman dan modal nyaman di layar sempit (360-430px) tanpa horizontal overflow.
- Arah: toolbar bertumpuk (search penuh di atas, pill level bisa scroll horizontal, tombol aksi ikon + label ringkas), baris log bertumpuk (waktu+level+source, pesan wrap, chip meta wrap, ikon detail target sentuh >= 40px), modal jadi bottom-sheet/penuh layar di < 640px dengan timeline scrollable, tinggi daftar pakai dvh tanpa scroll ganda, aman terhadap safe-area.
- Files: `frontend/web/src/features/console-log/ui/{ConsoleLogPage.svelte,ConsoleLogPage.css,LogDetailModal.svelte}` (dan CSS modal bila terpisah). Tidak mengubah backend atau logika state.
- Acceptance: tidak ada horizontal scroll di 360px dan 390px; semua kontrol bisa dijangkau; desktop tidak berubah; check/unit/build lolos; screenshot sebelum/sesudah bila Playwright bisa jalan.
- CODER: native

## Setelah semua task
Full test sekali: cargo test, frontend check/build, e2e.
