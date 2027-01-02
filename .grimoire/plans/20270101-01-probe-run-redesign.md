<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Redesign tab Run Probe

_Run or resume: load the grimoire-plan skill, read its `references/plan-execute.md`. Each `Read first` path names its skill._

**Goal:** Orang awam paham cara pakai Run Probe (3 langkah) dan paham hasilnya.
**Branch:** feat/probe-run-redesign (dari `feat/probe-model`)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** ubah UI yang ada, pisahkan view hasil ke `ProbeResultView.svelte`. Rejected: wizard Next/Back (kebanyakan klik, field sudah terisi otomatis).
**Assumptions:**
- Ruling: hasil `unverifiable` menulis "No model to compare with" (ikut mockup), diterapkan di T3.
- Ruling: T3 juga memperbaiki `resetRun()` supaya request yang masih jalan tidak memunculkan lagi hasil lama.
- User menyetujui plan dengan CODER agy (2027-01-01). agy hanya menjalankan `npm run check` dan `npm run test:unit` di foreground; Playwright dijalankan main session sebelum commit (agy pernah gagal di sandbox).
- Mockup adalah acuan layout dan teks. Komponen tetap pakai `Button` (ada check `check-no-raw-button`) dan `SearchableSelect`.
- API format tetap 3 tombol (protocol strip) di dalam "Change settings", bukan dropdown.
- Kalimat penjelas dipakai di card hasil.
- "3 of 3 valid" tetap muncul dua kali, sama seperti screenshot acuan.
- Teks UI bahasa Inggris (tidak ada i18n).
**Out of scope:** tab History, Settings, backend, restore run setelah reload.
**UI:** form -> Start check -> running (di bawah form) -> hasil (menggantikan form) -> Re-run | Probe Another; mockups: `.grimoire/plans/20270101-01-probe-run-redesign/run-probe.html` (abaikan baris "Mockup only"); 1 card 3 langkah; hasil 2 card (summary + evidence).
**Security:** API key custom tersimpan di `lastRequest` untuk Re-run: hanya di memory, dihapus saat `resetRun()` dan unmount, covered by T1.
**Created:** 2027-01-01 23:33 (WIB)
**Updated:** 2027-01-01 23:59 (WIB)

## Tasks

### [x] T1. Logika teks hasil, re-run, dan reset (CODER: agy)

- Loaded: none (agy coder, reviewer APPROVED 0 fix rounds); skills: none

- Waits on: none
- Read first: `grimoire/references/code-rules.md`, `grimoire/references/self-learn.md` (kalau `.grimoire/learnings.md` ada)
- Files: `frontend/web/src/features/probe/logic/probe-pure.ts` (edit), `frontend/web/src/features/probe/state/probe-state.svelte.ts` (edit), `frontend/web/tests/probe-logic.test.ts` (edit)
- Interface:
  - `describeVerdict(run: ProbeRunSnapshot): { sure: string; behavesLike: string; sentence: string }`. Teks per 8 level diambil dari `DATA` di mockup.
  - `sure`: >=0.95 `Very sure (N%)`, >=0.80 `Sure (N%)`, lainnya `Not sure (N%)`, null `No answer to judge`, inconsistent `Not settled`.
  - `ProbeState.canRerun: boolean`, `rerun(): Promise<void>` (POST ulang request terakhir), `resetRun(): void`.
- Test: tiap level menghasilkan `behavesLike` dan `sentence` yang benar; batas 0.95 dan 0.80.
- Edge cases: run dibuka lewat "View progress" (bukan dari form ini): `canRerun` false. Re-run kena 409/400: hasil lama tetap, `errorMsg` terisi.
- Verify: `cd frontend/web && npm run test:unit` -> semua pass

### [x] T2. Form 3 langkah (CODER: agy)

- Loaded: none (agy coder, reviewer APPROVED 0 fix rounds); skills: none

- Waits on: none
- Read first: `grimoire/references/code-rules.md`, `grimoire-ui/SKILL.md`
- Files: `frontend/web/src/features/probe/ui/ProbeRunPanel.svelte`, `ProbePage.svelte`, `ProbePage.css` (edit), `frontend/web/tests/probe-ui.spec.ts` (edit)
- Mockup: `.grimoire/plans/20270101-01-probe-run-redesign/run-probe.html`
- Interface:
  - Satu card, 3 langkah bernomor. Badge nomor terisi kalau langkah sudah lengkap.
  - Other API: Base URL, API key, Model sebaris; tombol ikon refresh di samping Model (`aria-label` Load/Reload models, berputar saat loading, disabled kalau URL atau key kosong).
  - "Change settings" membuka Expected identity + protocol. Terbuka otomatis dengan warning kalau model tidak dikenali.
  - Start disabled menampilkan alasannya. Teks langkah 3 menyebut biaya token.
  - Testid yang ada tetap.
- Test: e2e 1440 dan 375: 3 heading langkah tampil, settings tertutup, tombol load di Other API mengisi dropdown.
- Edge cases: tidak ada provider: note + link `/dashboard/providers` (tidak tampil saat masih loading). Library belum siap: tidak ada warning "tidak dikenali".
- Verify: `cd frontend/web && npm run check && npx playwright test -c tests/probe-playwright.config.ts` -> pass

### [x] T3. View hasil dan running (CODER: agy)

- Loaded: none (agy coder, reviewer APPROVED setelah 2 fix rounds); skills: none

- Waits on: T1, T2
- Read first: `grimoire/references/code-rules.md`, `grimoire-ui/SKILL.md`
- Files: `frontend/web/src/features/probe/ui/ProbeResultView.svelte` (new), `ProbeRunPanel.svelte`, `ProbePage.css`, `frontend/web/tests/probe-ui.spec.ts`, `DESIGN.md`, `probe-pure.ts`, `probe-state.svelte.ts`, `frontend/web/tests/probe-logic.test.ts` (edit)
- Mockup: sama dengan T2
- Interface:
  - Card summary: badge `verdictLabel`, `sure`, jumlah round, Checked model, Re-run (kalau `canRerun`), Probe Another, kalimat, 4 kolom.
  - Card evidence: top 3 per round (heading round kalau >1), tag `Expected`, "How accurate is this?" tertutup.
  - Form disembunyikan hanya kalau run selesai dan punya verdict.
  - Running card pakai kata awam ("Question 1: Answered").
  - `DESIGN.md`: bagian Probe Model diupdate ke layout baru.
- Test: e2e: setelah run, form hilang, "Verified" tampil, Probe Another mengembalikan form, Re-run mengirim POST kedua.
- Dari review T2: hapus CSS yang tidak terpakai (`.probe-claim-row`, `.probe-claim-info`, `.probe-footer-note`). Select "Model it should be" harus bisa balik ke "I don't know" setelah dipilih manual.
- Dari review T1: `sure` untuk `unverifiable` = `No model to compare with`. Klik Probe Another saat Re-run atau poll masih jalan tidak boleh memunculkan lagi run lama (tambah generation counter di state; Probe Another disabled saat `starting`). E2E: Re-run kena 409 -> hasil lama tetap + banner.
- Edge cases: failed tanpa hasil: "What went wrong" (error sample, fallback `round.error`, lalu `verdict.reason`). Selesai tanpa verdict: form tetap + banner error. Cancelled: meta menulis "Stopped early". Error Re-run: banner di view hasil.
- Verify: `cd frontend/web && npm run check && npm run test:unit && npx playwright test -c tests/probe-playwright.config.ts` -> pass; screenshot 1440 dan 375

## Flow

```mermaid
flowchart TD
  A([Buka /dashboard/probe]) --> F[Form 3 langkah]
  F -->|Start check| R[Running]
  R -->|verdict| H[Hasil]
  R -->|Stop check| H
  R -->|error tanpa verdict| F
  H -->|Re-run| R
  H -->|Probe Another| F
  H -->|tab History| Y([History])
```

## Review focus

- API key bocor ke DOM, URL, atau storage lewat `lastRequest`: covered by T1.
- Form hilang tanpa hasil (layar kosong): covered by T3.
- Overflow di 375px karena nama model panjang: covered by T3.
