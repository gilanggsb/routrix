<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Tool call yang utuh saat streaming antarformat

_Run or resume: read `references/plan-execute.md`._

**Goal:** agent seperti Claude Code dan Codex menerima tool call yang lengkap saat provider memakai format lain, jadi tidak berhenti di tengah kerja
**Branch:** `fix/streamed-tool-calls` dari `development` (`d75ffba`), di worktree sendiri; `feat/live-monitoring-dashboard` jadi PR terpisah
**Commits:** satu per task (`T<n>: <summary>`), tanpa push
**Approach:** satu penulis stream per format client, dengan state blok atau item yang sedang terbuka; semua sumber (chunk Chat, Claude, Responses, dan body JSON) lewat penulis yang sama - satu tempat untuk aturan urutan event. Rejected: menambal tool call saja (teks biasa juga dikirim tanpa event pembuka); penerjemah langsung untuk tiap pasangan format (enam jalur yang harus dijaga)
**Assumptions:**
- Urutan event Claude mengikuti dokumentasi resmi. Urutan event Responses tidak ditemukan utuh di dokumentasi resmi, jadi mengikuti tipe SDK resmi dan yang dibaca Codex: `output_item.done` berisi item lengkap, `response.completed` berisi `response.id`
- `index` tool call di format Chat dibuat berurutan dari 0, dengan `id` dan `name` hanya di chunk pertama. Ini kebiasaan umum, bukan aturan tertulis
- `development` belum punya frame error streaming (`error_frames.rs`), env `ROUTRIX_STREAM_*`, dan fallback `200`; ketiganya ada di PR live monitoring dan tidak disalin ke sini. Error di tengah stream tetap berperilaku seperti sekarang
- Jawaban yang terpotong batas token dikirim ke client Responses sebagai `response.incomplete`, bukan `response.completed`, supaya tool call yang terpotong tidak dijalankan
**Out of scope:** format sama ke format sama (tetap diteruskan apa adanya); reasoning untuk client Claude dan Responses (tetap tidak dikirim saat streaming, karena blok thinking butuh signature dan akibat tanpa signature belum diketahui); `tool_choice`; penerjemahan request
**Security:** tool call terpotong dijalankan client: ditandai tidak lengkap (T2, T3); argumen ditahan di memori: hanya satu salinan per tool call, dan totalnya dibatasi 16 MiB per stream; lewat dari itu relay berhenti dengan status 502 (T2, T3)
**Created:** 2026-12-22 (WIB)
**Updated:** 2026-12-22 (WIB)

Path relatif ke `apps/server/src/`. Folder `translate/` = `features/gateway/translate/`.

## Temuan

- Provider Chat ke client Claude atau Responses: `sse_to_client.rs` hanya membaca `content` dan `finish_reason`. Tool call hilang; client Claude tetap menerima `stop_reason: tool_use`.
- Client Claude tidak pernah menerima `content_block_start` dan `content_block_stop`, juga untuk teks. `message_start` tanpa `content` dan `usage`; `message_delta` tanpa `usage`.
- Client Responses hanya menerima `response.created`, `output_text.delta`, dan `response.completed` tanpa `id`, `output`, dan `usage`.
- Provider Responses: `response.incomplete` diabaikan di `development`, jadi stream tidak pernah ditutup.
- Provider Responses: `finish_reason` selalu `stop` walau ada tool call, dan chunk argumen memakai `item_id`, bukan `call_id`. Ini juga terbawa ke jawaban non-stream lewat `aggregate_sse_to_client_json`.
- Body JSON untuk permintaan stream (`render_json_as_sse_frames`): tool call hilang di ketiga format client.

## Tasks

### [x] T1. Tool call yang benar dari provider Claude dan Responses

- CODER: native
- Waits on: none
- Files: `translate/sse_from_responses.rs`, `translate/sse_from_claude.rs`, `translate/mod.rs` (state), `translate/tests.rs` (edit)
- Interface: chunk Chat hasil terjemahan memakai `index` berurutan dari 0 per tool call; `id` (`call_id`) dan `name` hanya di chunk pertama; `finish_reason` = `tool_calls` jika ada tool call dan jawaban selesai normal
- Test: stream Responses berisi reasoning lalu dua tool call menghasilkan index 0 dan 1, `call_id` yang tetap, argumen utuh, dan `tool_calls`; hasil agregasi non-stream sama
- Edge cases: argumen hanya datang di event `done` tanpa delta: tetap terkirim sekali; delta lengkap lalu `done`: tidak dobel; teks sebelum tool call: index tool tetap 0; `response.incomplete`: `length` atau `content_filter` (samakan kodenya dengan `git show feat/live-monitoring-dashboard:apps/server/src/features/gateway/translate/sse_from_responses.rs` supaya merge mudah); tool tanpa argumen: `arguments` kosong
- Verify: `cargo test --workspace --offline --locked` -> lulus

### [x] T2. Penulis stream untuk client Claude

- CODER: native
- Waits on: T1
- Files: `translate/sse_to_claude.rs` (new), `translate/sse_to_client.rs`, `translate/mod.rs`, `translate/tests.rs`, `features/gateway/streaming.rs` (edit, sekecil mungkin)
- Interface: `message_start` (dengan `content: []`, `usage`) -> per blok `content_block_start`, `content_block_delta`, `content_block_stop` -> satu `message_delta` (`stop_reason`, `usage.output_tokens`) -> `message_stop`. Tool: `content_block_start` berisi `{type: tool_use, id, name, input: {}}`, lalu `input_json_delta`
- Test: teks lalu dua tool call dari provider Chat menghasilkan urutan event lengkap; argumen yang disambung adalah JSON yang sama
- Edge cases: `usage` datang setelah `finish_reason`: `message_delta` ditahan sampai akhir supaya usage ikut; argumen dua tool datang selang-seling: blok tetap berurutan, argumen tidak tertukar; `name` atau `id` telat: blok dibuka setelah `name` ada, `id` dibuat bila tidak pernah datang; `index` tidak ada: dipasangkan lewat `id`, atau tool terakhir; finish `stop` padahal ada tool call: `tool_use`; finish `length`: `max_tokens`; jawaban kosong: tanpa blok; provider berhenti setelah `finish_reason` tanpa `[DONE]`: `finalize_stream_tail` mengirim penutup sekali; provider berhenti tanpa `finish_reason`: tidak ada penutup palsu
- Verify: `cargo test --workspace --offline --locked` -> lulus

### [x] T3. Penulis stream untuk client Responses

- CODER: native
- Waits on: T1
- Files: `translate/sse_to_responses.rs` (new), `translate/sse_to_client.rs`, `translate/mod.rs`, `translate/tests.rs` (edit)
- Interface: `response.created` -> per item `output_item.added`, (`content_part.added`, `output_text.delta/done`, `content_part.done`) atau (`function_call_arguments.delta/done`), `output_item.done` dengan item lengkap -> `response.completed` dengan `id`, `model`, `output`, `usage`. Semua event membawa `sequence_number` yang naik
- Test: teks lalu dua tool call menghasilkan `output_item.done` dengan `call_id`, `name`, dan `arguments` utuh; `output` di event penutup sama dengan item yang sudah dikirim
- Edge cases: sama dengan T2 untuk selang-seling, `name` telat, `index` tidak ada, dan usage telat; finish `length`: `response.incomplete` dengan `max_output_tokens`, dan item tool yang terpotong tidak dikirim sebagai `output_item.done`; provider berhenti tanpa `finish_reason`: tidak ada `response.completed`
- Verify: `cargo test --workspace --offline --locked` -> lulus

### [x] T4. Body JSON, test ujung ke ujung, dan catatan

- CODER: native
- Waits on: T2, T3
- Files: `translate/sse_to_client.rs`, `api_tests/gateway_tool_call_tests.rs` (new), `api_tests/mod.rs`, plan ini (edit)
- Interface: `render_json_as_sse_frames` memakai penulis T2 dan T3, dan menyertakan `tool_calls` untuk client Chat
- Test: lewat router, untuk semua pasangan format yang berbeda, stream dan body JSON memberi client tool call dengan nama, ID, dan argumen yang sama; request berikutnya yang membawa hasil tool diterima dengan ID yang cocok
- Edge cases: format sama: byte tidak berubah; token di Usage: sama seperti sebelumnya
- Verify: `cargo fmt --all --check`, `cargo test --workspace --offline --locked`, dan yang sama dengan `--features server/e2e-fixture` -> lulus

## Hasil

- T1 (native, task-runner): 1 putaran perbaikan. Ditambah: argumen Claude tetap terkirim walau `content_block_stop` tidak ada.
- T2 (native, task-runner): 1 putaran perbaikan. T3 (native, task-runner): 0 putaran.
- T4 (native, langsung): merah 3 test, lalu hijau. Jalur non-stream ikut berubah: jawaban yang terpotong sekarang dilaporkan `length` / `incomplete`, bukan selesai.
- Tool kedua dan seterusnya ke client Claude dikirim di akhir jawaban, supaya argumen yang datang selang-seling tidak tertukar.
- Beda dari rencana: untuk body JSON, `response.completed` membawa body asli, jadi ID item di `output` bisa berbeda dari yang di-stream.
- Akhir: default 373 lulus, `server/e2e-fixture` 374 lulus, `cargo fmt` bersih. Belum dicoba dengan Claude Code atau Codex asli.
- Konflik dengan `feat/live-monitoring-dashboard`: `streaming.rs`, `sse_from_responses.rs`, `sse_to_client.rs`.

## Review focus

- PR live monitoring menyentuh `streaming.rs`, `sse_to_client.rs`, dan `sse_from_responses.rs` juga: yang kedua masuk perlu penyesuaian merge
- Client yang selama ini jalan dengan event lama: event baru hanya menambah dan melengkapi, kecuali `message_delta` yang pindah ke akhir dan `response.incomplete`: T2, T3
- Argumen tertukar atau dobel saat dua tool datang selang-seling: T2, T3
- Token yang tercatat berubah karena event client sekarang membawa `usage`: T4
- Uji akhir dengan Claude Code dan Codex asli perlu dilakukan user, karena test memakai server tiruan
