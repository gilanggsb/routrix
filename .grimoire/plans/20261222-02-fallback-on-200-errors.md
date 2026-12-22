<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Pindah provider saat error datang di dalam `200`

_Run or resume: read `references/plan-execute.md`._

**Goal:** combo dan alias dengan beberapa kandidat tetap menjawab walau provider pertama membalas `200` yang isinya error
**Branch:** `feat/live-monitoring-dashboard` (lanjutan kerja yang sama, tanpa branch baru)
**Commits:** satu per task (`T<n>: <summary>`), tanpa push
**Approach:** tahan awal stream sampai ada isi pertama, lalu putuskan: teruskan atau coba kandidat berikutnya - client belum menerima apa pun, jadi aman untuk pindah. Rejected: pindah di tengah jawaban (teks dobel atau campur dua model); menahan seluruh stream (hilang manfaat streaming)
**Assumptions:** penahanan hanya terjadi kalau masih ada kandidat berikutnya; paling lama 10 detik, setelah itu stream diteruskan seperti sekarang; reasoning dihitung sebagai isi; error di dalam `200` selalu dicoba ulang karena jenisnya tidak bisa dipastikan
**Out of scope:** pindah setelah isi pertama terkirim, pengaturan 10 detik lewat env atau Settings, urutan kandidat, cooldown provider
**Security:** penahanan memakan memori: dibatasi `ROUTRIX_STREAM_MAX_EVENT_BYTES` (T2); teks error upstream bocor ke client: pesan tetap umum (T1, T2)
**Created:** 2026-12-22 (WIB)
**Updated:** 2026-12-22 (WIB)

Path relatif ke `apps/server/src/`.

## Tasks

### [x] T1. Fallback untuk response non-stream

- CODER: native
- Waits on: none
- Files: `features/gateway/executor.rs`, `features/gateway/executor_io.rs`, `api_tests/` (edit)
- Interface: body `200` yang berisi error atau tidak bisa dibaca menghasilkan `AttemptControl::RetryNext(Some(502), detail)`
- Test: kandidat pertama membalas `200` berisi error, kandidat kedua sukses: client menerima `200` dari kandidat kedua
- Edge cases: tidak ada kandidat lagi: `502` seperti sekarang; semua gagal: satu log akhir; pencatatan usage gagal: tetap `503`, tidak dicoba ulang; percobaan gagal: tidak tercatat sebagai usage sukses
- Verify: `cargo test --workspace --offline --locked` -> lulus

### [x] T2. Fallback untuk stream sebelum isi pertama

- CODER: native
- Waits on: T1
- Files: `features/gateway/stream_peek.rs` (new), `features/gateway/executor.rs`, `features/gateway/streaming.rs`, `api_tests/` (edit)
- Interface: peek mengembalikan "teruskan" beserta chunk yang sudah dibaca, atau "gagal" beserta alasannya; relay memutar ulang chunk itu lebih dulu
- Test: di ketiga protokol, error sebelum isi pertama pindah kandidat dan client tidak melihat error pertama; stream sukses sama persis byte-nya dengan sekarang
- Edge cases: error setelah isi pertama: frame error seperti sekarang; EOF atau koneksi putus sebelum isi: pindah; selesai normal tanpa isi: diteruskan, bukan error; satu chunk berisi isi lalu error: diteruskan; tool call tanpa teks: diteruskan; lewat 10 detik atau batas ukuran: diteruskan; client menutup koneksi saat menunggu: upstream ditutup; body JSON padahal minta stream: error di dalamnya juga pindah
- Catatan desain:
  - Peek dipanggil di loop kandidat (`executor.rs`) hanya jika `client_wants_stream` dan masih ada kandidat berikutnya. Kandidat terakhir memakai jalur sekarang tanpa perubahan.
  - Hasil gagal memakai jalur yang sama dengan T1: `guard.finish_error()`, `finish_cleanup()`, lalu `(Some(BAD_GATEWAY), Some(detail))`. `detail` berupa teks umum, tanpa isi body upstream.
  - Pakai ulang `SseLineParser`, `is_upstream_failure`, `has_content`, dan deteksi "selesai" yang sudah ada di `streaming.rs`; jangan menulis deteksi kedua.
  - Chunk mentah diputar ulang apa adanya ke `relay_upstream_chunks`, termasuk item `Err` yang terlanjur terbaca bila stream tetap diteruskan.
  - Batas waktu jadi field `StreamLimits` (default 10 detik, tanpa env) supaya test bisa memendekkannya. Batas ukuran memakai `max_event_bytes`.
  - Test masuk ke `api_tests/gateway_error_in_200_tests.rs` (helper `ask` sudah ada: kandidat 1 OpenAI, kandidat 2 Claude).
- Verify: `cargo test --workspace --features server/e2e-fixture --offline --locked` -> lulus

### [ ] T3. Jejak di Live Monitoring dan Console Log

- CODER: native
- Waits on: T2
- Files: `features/gateway/executor.rs`, `api_tests/gateway_monitoring_hooks/`, `.grimoire/progress.md` (edit)
- Interface: tidak ada field baru; memakai tahap Fallback dan log "mencoba berikutnya" yang sudah ada
- Test: trace menampilkan percobaan pertama, Fallback 502, lalu kandidat kedua; TTFT dihitung dari jawaban yang sampai ke client
- Edge cases: request akhirnya sukses: status Completed; semua gagal: status Error dengan alasan
- Verify: `cargo fmt --all --check` dan kedua perintah test di atas -> lulus

## Review focus

- Header `200` baru dikirim setelah isi pertama atau 10 detik, jadi client menunggu sedikit lebih lama kalau ada kandidat cadangan: T2
- Percobaan yang gagal mungkin tetap ditagih provider, walau tidak tercatat di Usage: T1, T2
- Chunk hilang atau dobel saat diputar ulang: T2
