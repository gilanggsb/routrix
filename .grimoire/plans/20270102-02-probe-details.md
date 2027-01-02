<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Detail Probe Model

_Run or resume: load the grimoire-plan skill, read its `references/plan-execute.md`._

**Goal:** hasil probe lebih pendek, progress tiap question bisa dilihat, dan orang awam bisa baca cara kerjanya.
**Branch:** feat/probe-details (dari `fix/probe-stream-stuck`)
**Commits:** satu per task (`T<n>: <summary>`), tanpa push atau merge
**Approach:** accordion per round untuk ranking; drawer `ModalDialog` untuk detail question dan How it works. Ditolak: ranking di sidebar, How it works sebagai accordion di halaman.
**Assumptions:** detail question hanya untuk round terakhir tiap run, di memory (disimpan sampai 20 run selesai, supaya drawer tetap bisa baca setelah run selesai), tidak masuk database; teks jawaban disimpan maksimal 32 KB; "How accurate is this?" di card hasil tetap ada; teks UI bahasa Inggris.
**Out of scope:** detail question setelah run selesai atau di History; polling berhenti diam-diam saat satu GET gagal.
**Mockup:** `.grimoire/plans/20270102-02-probe-details/probe-details.html` (ranking = accordion; abaikan tombol mockup)
**Security:** route baru mengembalikan output provider. Tanpa login: 401 (T3). API key ikut bocor: detail tidak boleh berisi header atau key (T3). Memory membengkak: batas 32 KB (T3). XSS: teks dirender sebagai teks biasa (T4).
**Created:** 2027-01-02 07:51 WIB
**Updated:** 2027-01-02 WIB

## Tasks

### [x] T1. Closest known models jadi accordion per round

- Waits on: none
- Read first: grimoire/references/code-rules.md, grimoire-ui/references/rules.md
- CODER: agy
- Files: `frontend/web/src/features/probe/ui/ProbeResultView.svelte`, `ProbePage.css`, `tests/probe-ui.spec.ts`
- Interface: satu `<details>` per round; hanya round terakhir terbuka. Summary: `Round n`, model teratas, persen atau `No %`. Catatan "Not enough valid answers" tetap di dalam round-nya.
- Test: 3 round: hanya round 3 terbuka; klik round 1 membukanya.
- Edge cases: 1 round: tetap accordion, terbuka. Tanpa hasil: "What went wrong" tidak berubah.
- Verify: `npm run check`, Playwright probe lolos

### [x] T2. Icon info membuka sidebar How it works

- Waits on: none
- Read first: grimoire/references/code-rules.md, grimoire-ui/references/rules.md
- CODER: agy
- Files: `ui/ProbeHowItWorks.svelte` (baru), `ui/ProbePage.svelte`, `ui/ProbePage.css`, `logic/probe-pure.ts` (kalimat akurasi dipakai dua tempat), `tests/probe-ui.spec.ts`
- Interface: tombol icon `How it works` di `headerActions`; drawer berisi 3 langkah timeline dan 3 pertanyaan buka-tutup, sesuai mockup.
- Test: klik icon membuka dialog berisi 3 langkah; Esc menutupnya.
- Edge cases: 375 px: tidak ada scroll horizontal.
- Verify: `npm run check`, Playwright probe lolos

### [x] T3. Backend: endpoint detail per question

- Waits on: none
- Read first: grimoire/references/code-rules.md
- CODER: agy
- Files: `apps/server/src/features/probe/{send,run,handlers}.rs`, `routes.rs`, `api.rs`
- Interface (public API baru): `GET /api/probe/runs/{id}/samples/{index}` -> `{ round, index, prompt, text, textTruncated, elapsedMs, firstReplyMs | null }`. Auth sama seperti route probe lain. Snapshot run yang sudah ada tidak berubah bentuk.
- Test: detail berisi prompt dan teks yang sudah masuk; teks lebih dari 32 KB dipotong dengan `textTruncated: true` dan hitungan angka tetap jalan; tanpa session 401; run atau index tidak ada 404; response tidak berisi API key.
- Edge cases: belum ada balasan: `text` kosong, `firstReplyMs` null. Sampel selesai atau gagal: `elapsedMs` berhenti. Round baru: detail lama diganti.
- Verify: `cargo test -p server probe` lolos

### [x] T4. Klik question membuka sidebar detail

- Waits on: T3
- Read first: grimoire/references/code-rules.md, grimoire-ui/references/rules.md, grimoire-perf/references/general.md (timer)
- CODER: agy
- Files: `ui/ProbeSampleDrawer.svelte` (baru), `ui/ProbeRunPanel.svelte`, `state/probe-state.svelte.ts`, `services/probe-api.ts`, `ui/ProbePage.css`, `tests/probe-ui.spec.ts`, `DESIGN.md`
- Interface: tiap baris question jadi tombol. Drawer berisi status, jumlah angka, waktu, first reply, prompt, jawaban sejauh ini. Detail di-poll hanya selama drawer terbuka.
- Test: klik Question 2 menampilkan prompt dan jawaban; menutup drawer menghentikan request detail.
- Edge cases: round ganti: ikut round baru, judul menyebut round. Run selesai: drawer tetap terbuka dengan data terakhir dan tulisan "This check has finished". Fetch gagal: banner di drawer, coba lagi di poll berikutnya.
- Verify: `npm run check`, `npm run test:unit`, `npm run build`, Playwright probe lolos

## Review focus

- Detail membuat poll utama berat: dicegah dengan route terpisah (T3, T4).
- Timer detail tetap jalan setelah drawer ditutup: test T4.
