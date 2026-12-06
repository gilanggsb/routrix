# Catatan Keputusan Scope MVP yang Disetujui

**Tanggal:** 2026-12-06  
**Status:** **Arah/scope disetujui; eksekusi belum diizinkan**

## Tujuan dan batas dokumen

Dokumen ini hanya mencatat keputusan arah dan scope yang telah disetujui. Dokumen ini **bukan kode, bukan izin eksekusi, dan bukan rencana implementasi terperinci yang dapat langsung dijalankan**.

## Keputusan yang disetujui

### Arah migrasi dan target akhir

- Migrasi dilakukan **bertahap (staged migration), bukan big bang**.
- Sasaran awal adalah MVP single-node yang benar-benar dapat digunakan secara internal. MVP tersebut mencakup konsep prioritas provider, tetapi daftar provider yang masuk dan urutan prioritas spesifiknya masih **UNDECIDED**.
- Node/Next hanya boleh menjadi fallback atau sidecar transisional, bukan arsitektur akhir.
- Target akhir tetap:
  - backend **Rust + Axum + Tokio**;
  - frontend **SvelteKit + TypeScript**;
  - persistence **SQLite + SQLx**;
  - distribusi **standalone binary + Docker**.

### Jalur penerimaan yang dipisahkan

Penerimaan harus dinilai secara terpisah untuk tiga jalur berikut; keberhasilan satu jalur tidak otomatis menerima dua jalur lainnya:

1. paritas terhadap baseline;
2. perbaikan keamanan;
3. roadmap 18 fitur baru.

Perilaku retry, sticky routing, capability, dan quota yang sudah ada harus dipertahankan sebagai perilaku baseline dan tidak boleh diberi label keliru sebagai fitur baru.

### Tahap delivery tingkat tinggi

Tahap berikut hanya menetapkan urutan tingkat tinggi, bukan scope atau acceptance criteria terperinci:

- **MVP0 — baseline hardening dan reproducibility:** memperkuat definisi baseline dan kemampuan reproduksi bukti.
- **MVP1 — isolated fixture harness:** menyiapkan harness fixture yang terisolasi sebagai dasar pembuktian perilaku.
- **MVP2 — restricted internally usable Rust vertical slice:** vertical slice Rust terbatas yang dapat digunakan internal, dengan alur minimum `auth -> routing -> provider -> streaming -> storage/usage -> minimum management`.
- **MVP3 — kelengkapan perilaku inti:** melengkapi protocol, provider, OAuth, dan perilaku backend.
- **MVP4 — dashboard SvelteKit:** membangun dashboard SvelteKit; pekerjaan ini boleh overlap setelah API terkait stabil.
- **MVP5 — kesiapan cutover:** regresi penuh, operasi, migrasi, recovery, packaging, dan strict cutover.

Untuk setiap slice, fixture harus tersedia dan disepakati **sebelum** klaim paritas dibuat. Final cutover mensyaratkan setiap mandatory fixture lulus, atau terdapat deviasi yang didokumentasikan dan disetujui secara eksplisit. Perilaku existing yang niche tidak boleh dihilangkan secara diam-diam.

Adaptive routing baru yang kompleks dan multi-node ditunda sampai core stabil. Disposisi akhir masing-masing dari 18 fitur baru masih belum diputuskan.

## Hal yang masih terbuka / belum diputuskan

Item berikut secara eksplisit berstatus **OPEN / UNDECIDED**:

- daftar provider MVP dan urutan prioritas spesifiknya;
- ukuran dan komposisi tim;
- budget;
- tanggal mulai, target tanggal, dan deadline;
- scope rinci serta acceptance criteria per tahap;
- desain remediasi keamanan yang terperinci;
- disposisi final feature-by-feature untuk seluruh 18 fitur;
- setiap deviasi dari mandatory fixture atau baseline yang mungkin diusulkan.

## Estimasi sementara — INFERENCE, bukan komitmen

Seluruh angka di bagian ini adalah **INFERENCE provisional untuk planning, BUKAN komitmen biaya, kapasitas, jadwal, deadline, atau scope final**.

| Tahap | Estimasi sementara |
|---|---:|
| MVP0 | 15–35 person-days (PD) |
| MVP1 | 40–90 PD |
| MVP2 | 70–150 PD |
| MVP3 | 70–160 PD |
| MVP4 | 50–110 PD |
| MVP5 | 30–70 PD |
| **Total** | **275–615 PD** |

Pemeriksaan aritmetika: minimum `15 + 40 + 70 + 70 + 50 + 30 = 275 PD`; maksimum `35 + 90 + 150 + 160 + 110 + 70 = 615 PD`.

Inference kapasitas/waktu sementara:

- Dengan asumsi **3 engineer skilled full-time**, initial core diperkirakan **3–7 bulan** dan planning menuju full parity **8–16 bulan**, termasuk risk allowance **20–25%**.
- Untuk **1 engineer (solo)**, estimasi sementara adalah **15–35 bulan**.
- Gap tersisa untuk roadmap 18 fitur baru diperkirakan terpisah sebesar **130–320 PD**.
- Subset P0 sebesar **45–100 PD sudah termasuk** dalam estimasi gap 18 fitur tersebut dan **bukan tambahan**.
- Setiap overlap antar-scope atau antar-tahap harus dideduplikasi; rentang tidak boleh dijumlahkan secara mekanis ketika mencakup pekerjaan yang sama.

Confidence estimasi adalah **low–medium** karena tidak ada runtime validation baru. Estimasi harus diulang setelah isolated fixture harness dan Rust vertical slice tersedia serta telah memperoleh bukti yang disetujui.

## Batas bukti

- Baseline audit statis adalah branch `audit/reverse-engineering-2026-12-06` pada commit `1f3117cd4102fa576654301a7d7f7b207361492b`.
- Dokumen ini **tidak mengklaim current HEAD sama dengan baseline audit** tersebut.
- Seluruh **21 dokumen audit** telah dibaca dalam sintesis read-only sebelumnya.
- Validasi yang menyertai baseline/sintesis tersebut: **0 tests, 0 compile/build/typecheck, dan 0 runtime validation**.
- Tidak ada fresh runtime evidence yang digunakan untuk keputusan atau estimasi dalam catatan ini.

## Batas otorisasi

Yang disetujui pada tahap ini **hanya perekaman keputusan ini dan penautannya dari README audit**. Tidak ada otorisasi untuk:

- implementasi;
- penulisan test;
- eksekusi test;
- build, compile, atau typecheck;
- instalasi dependency;
- perubahan dependency atau lockfile;
- akses network;
- akses runtime, secret, environment, atau state pengguna;
- cleanup artifact eksternal.

Eksekusi berikutnya memerlukan persetujuan baru yang scoped dan eksplisit, termasuk batas lingkungan serta seluruh repository/external write path dan cache path yang diperbolehkan. Persetujuan arah/scope dalam dokumen ini tidak boleh ditafsirkan sebagai persetujuan implementasi.
