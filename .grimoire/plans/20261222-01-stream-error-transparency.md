<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Error streaming yang jelas dan batas response besar

_Run or resume: read `references/plan-execute.md`._

**Goal:** stream yang gagal selalu terlihat sebagai error dengan alasan jelas di client, Live Monitoring, dan Playground, dan response besar tidak diputus oleh batas total.
**Branch:** `feat/live-monitoring-dashboard` (keputusan user: tanpa branch baru)
**Commits:** satu per task di branch ini (`T<n>: <summary>`), tanpa push
**Approach:** batas per event dan frame error sesuai protokol client - memori tetap terjaga tanpa menghukum provider dengan chunk besar. Rejected: batas total 32/128 MiB (cepat habis kalau chunk besar); batas di halaman Settings (env cukup untuk sekarang)
**Assumptions:** semua task lewat task-runner dan reviewer, berurutan; `mockup/` tidak disentuh; pesan error gateway bersifat umum; timeout 60s/120s juga berlaku untuk request gateway non-stream karena jalurnya sama
**Out of scope:** combo peek ala 9router, batas di Settings, mapping `Tool results` untuk Anthropic/Responses
**Security:** event raksasa menghabiskan memori: T1; detail internal atau URL upstream bocor lewat error: T2; reasoning/refusal dirender sebagai HTML: T4
**Created:** 2026-12-22 (WIB)
**Updated:** 2026-12-22 (WIB)

Path Rust relatif ke `apps/server/src/`, path frontend relatif ke `frontend/web/src/`.

## Tasks

### [x] T1. Batas stream yang bisa diatur lewat env

- CODER: native
- Waits on: none
- Files: `shared/stream/mod.rs`, `shared/outbound/mod.rs`, `shared/http/state.rs`, `main.rs`, `features/gateway/executor.rs`, `docs/deployment.md`, `deploy/.env.example`, `deploy/compose.yaml` (edit)
- Interface: `ROUTRIX_STREAM_HANDSHAKE_TIMEOUT_SECS=60`, `ROUTRIX_STREAM_IDLE_TIMEOUT_SECS=120`, `ROUTRIX_STREAM_MAX_EVENT_BYTES=16777216`, `ROUTRIX_STREAM_MAX_TOTAL_BYTES` (kosong = tanpa batas); parser punya error `EventTooLarge`
- Test: stream di atas 8 MiB lolos; event di atas batas menghasilkan `EventTooLarge`; default dan override env terbaca
- Edge cases: satu baris tanpa newline: ditolak; banyak baris `data:` dalam satu event: dihitung bersama; satu chunk besar berisi banyak event kecil: lolos; env nol atau bukan angka: startup gagal dengan nama variabelnya; pemakai outbound lain: tetap 15s / 30s / 8 MiB
- Verify: `cargo test --workspace --offline --locked` -> lulus

### [x] T2. Frame error dan deteksi stream terputus

- CODER: native
- Waits on: T1
- Files: `features/gateway/streaming.rs`, `features/gateway/translate/` (edit), `features/gateway/translate/error_frames.rs` (new)
- Interface: alasan `idle_timeout` (504), `upstream_disconnected`, `response_too_large`, `upstream_error`, `invalid_stream` (502). OpenAI Chat: `data: {"error":{message,type,code}}` lalu `[DONE]`; Claude: `event: error`; Responses: `response.failed`
- Test: stub TCP yang macet, putus, dan mengirim event terlalu besar menghasilkan tepat satu error di ketiga protokol; frame error upstream diterjemahkan, tidak dibuang
- Edge cases: EOF tanpa `[DONE]`, `finish_reason`, `message_stop`, `response.completed`, atau `response.incomplete`: `upstream_disconnected`; OpenAI upstream mengirim `finish_reason` tanpa `[DONE]`: sukses dan gateway menambahkan `[DONE]`; gagal setelah tanda selesai terkirim: tidak ada frame error; error upstream sudah diteruskan: tidak dobel; client disconnect: tetap `499`; JSON non-SSE di atas 2 MiB: `response_too_large`; usage parsial: tetap tercatat
- Verify: `cargo test --workspace --features server/e2e-fixture --offline --locked` -> lulus

### [x] T3. Status dan alasan error di Live Monitoring

- CODER: native
- Waits on: T2
- Files: `shared/http/monitoring_metadata.rs`, guard dan checkpoint monitoring, `features/live-monitoring/logic/types.ts`, `monitoring-stream.ts`, `RequestTraceDetail.svelte` (edit)
- Interface: `status` dan `reason` opsional pada tahap Error; di checkpoint disimpan di `SavedRecent` dengan `serde(default)`, bentuk `"error"` lama tidak diubah
- Test: checkpoint lama terbaca; status dan alasan bertahan setelah restart; UI menampilkan status dan alasan
- Edge cases: data tanpa alasan: tampil seperti sekarang; alasan tidak dikenal: teks umum; Completed dan Cancelled: tanpa alasan
- Verify: `cargo test --workspace --offline --locked`, `npm run check`, `npm run test:unit` -> lulus

### [ ] T4. Playground: teks parsial, error, dan reasoning

- CODER: native
- Waits on: T2
- Files: `features/dashboard/logic/chat.ts`, `chat-pure.ts`, `chat-state.svelte.ts`, `features/dashboard/ui/ChatThreadPane.svelte`, unit test, spec Playwright (edit)
- Interface: hasil error membawa teks parsial dan alasan; delta memisahkan `content`, `reasoning_content`, dan `refusal`; panel reasoning tertutup secara default, mengikuti DESIGN.md dan pola `aria-expanded` yang ada
- Test: error di tengah teks tetap menyimpan teks; EOF terputus menjadi error; panel reasoning bisa dibuka lewat keyboard
- Edge cases: hanya reasoning: panel dan status jelas, bukan `(empty response)`; refusal: tampil sebagai jawaban; selesai tapi kosong: `(empty response)`; pesan berikutnya: reasoning tidak dikirim ulang; user menekan stop: bukan error
- Verify: `npm run check`, `npm run test:unit`, `npm run build`, `npx playwright test` -> lulus

## Review focus

- Error dobel atau stream sukses yang salah dianggap terputus: T2
- Riwayat monitoring lama hilang setelah upgrade: T3. Kembali ke binary lama kemungkinan membuang riwayat baru
- Provider macet baru gagal setelah 60s, jadi fallback lebih lambat: T1
- Tanpa batas total, upstream yang mengirim terus baru berhenti saat client menutup koneksi: T1
- Setelah T4: jalankan `cargo fmt --check` dan semua perintah Verify sekali lagi, termasuk `live-monitoring.spec.ts`
