---
status: in-progress
---

# Probe: sampel berhenti begitu angka cukup

## Penyebab (dari run asli 2027-01-02, pbr/bgn/glm-5.3-flash)

- `send.rs` baru menandai sampel selesai saat stream ditutup (EOF).
- 3 sampel sudah mencapai jumlah angka yang diminta (`N of N`), tapi stream tidak selesai. Ketiganya dipotong di 120 detik (status 499, tanpa `finish_reason`), lalu dianggap gagal. Hasil: 6 dari 9 valid, `Inconclusive`.
- `lmfpd` hanya memakai `expected` angka pertama, jadi sisa stream tidak berguna.
- Belum diketahui: model terus mengoceh atau stream diam. Fix-nya sama untuk keduanya.

## Tasks

- [x] T1 (native) Stop baca stream begitu angka cukup
  - Files: `apps/server/src/features/probe/send.rs`
  - Terima jika: stream yang tidak pernah ditutup tapi sudah berisi N angka selesai sebagai `complete` (jalur gateway dan Other API); sisa frame yang terpotong tidak membuat error; stream dengan angka kurang dari N tetap berjalan seperti sekarang; refusal tetap gagal.
  - Verify: test regresi baru gagal sebelum fix, lolos sesudahnya; `cargo test` fitur probe.
- [ ] T2 (native) Jangan tampilkan `0%` kalau `probability` null
  - Files: `frontend/web/src/features/probe/ui/ProbeResultView.svelte`, test di `frontend/web/tests/`
  - Terima jika: round tanpa probability tidak menampilkan persentase atau bar, dan menjelaskan bahwa jawaban valid kurang.
  - Verify: test baru, `npm run check`, `npm run test:unit`, Playwright probe.

## Konsekuensi

- Request yang dipotong lebih awal tercatat `499` dengan 0 token di Usage, walaupun provider tetap bisa menagih token yang sudah dibuat.

## Di luar scope

- Polling UI berhenti diam-diam kalau satu GET gagal (`probe-state.svelte.ts:336-341`). Tidak terjadi di run ini.

Commits: satu commit lokal per task di branch `fix/probe-stream-stuck`. Tanpa push atau merge.
