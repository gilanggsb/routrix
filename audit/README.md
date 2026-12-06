# Audit Paritas 9Router

## Tujuan dan status

Dokumentasi di direktori ini adalah **static source review** untuk audit paritas fitur dan perilaku yang ketat terhadap target berikut:

- backend **Rust + Axum + Tokio**;
- frontend **SvelteKit + TypeScript**;
- modular monolith/workspace dengan **SQLite + SQLx**;
- distribusi sebagai **standalone binary + Docker**.

Target cutover adalah strict parity, bukan sekadar kesamaan endpoint atau daftar fitur. **Belum ada rewrite maupun implementasi target yang dimulai.** Review dokumentasi independen telah disetujui, tetapi persetujuan tersebut bukan izin untuk menjalankan validasi lokal, memasang dependency, menulis test, atau memulai implementasi.

Baseline sumber yang telah diverifikasi:

- Branch: `audit/reverse-engineering-2026-12-06`
- Commit: `1f3117cd4102fa576654301a7d7f7b207361492b`

## Status bukti dan validasi

Temuan audit saat ini berasal dari pembacaan statis source code dan inventaris. Validasi lokal berstatus **BLOCKED / NOT EXECUTED**:

- **0 tests** dijalankan;
- tidak ada compilation, build, atau typecheck;
- tidak ada runtime validation.

Karena itu, temuan statis, asumsi desain target, dan hasil runtime di masa depan harus dilaporkan sebagai kategori bukti yang terpisah.

### Cakupan inventaris

Inventaris saat ini mencatat:

- **176 route files**;
- **151 provider modules / 148 active registry entries**;
- **executor map 47 entries / 36 unique executor classes**.

Angka tersebut adalah ukuran inventaris dan permukaan migrasi; **bukan bukti behavioral parity**.

## Urutan baca yang direkomendasikan

Catatan keputusan terbaru: [APPROVED_MVP_SCOPE.md](./APPROVED_MVP_SCOPE.md) — arah/scope yang disetujui dan batas otorisasi eksekusi.

### 1. Orientasi, bukti, dan batas validasi

1. [EXECUTIVE_SUMMARY.md](./EXECUTIVE_SUMMARY.md) — ringkasan eksekutif mengenai kondisi audit, keputusan utama, dan prioritas risiko.
2. [REPOSITORY_INVENTORY.md](./REPOSITORY_INVENTORY.md) — peta source tree dan ukuran permukaan yang harus dicakup oleh audit/migrasi.
3. [SOURCE_TRACEABILITY.md](./SOURCE_TRACEABILITY.md) — indeks keterlacakan klaim audit ke sumber dan batas kekuatan buktinya.
4. [LOCAL_VALIDATION.md](./LOCAL_VALIDATION.md) — status runner/dependency lokal, validasi yang tidak dijalankan, kategori yang dikecualikan, dan insiden scope.
5. [ARCHITECTURE_AUDIT.md](./ARCHITECTURE_AUDIT.md) — analisis arsitektur sistem saat ini dan dependensi antar-area.
6. [RISK_REGISTER.md](./RISK_REGISTER.md) — daftar risiko, dampak, prioritas, serta kebutuhan mitigasi atau keputusan.

### 2. Kontrak eksternal dan alur inti

7. [API_COMPATIBILITY.md](./API_COMPATIBILITY.md) — kontrak kompatibilitas API dan aspek perilaku yang perlu dipertahankan.
8. [API_ROUTE_APPENDIX.md](./API_ROUTE_APPENDIX.md) — inventaris rinci route sebagai pendamping analisis API.
9. [ROUTING_ENGINE.md](./ROUTING_ENGINE.md) — perilaku pemilihan route/provider, fallback, retry, dan alur routing inti.
10. [PROTOCOL_TRANSLATION.md](./PROTOCOL_TRANSLATION.md) — transformasi request/response, streaming, tool use, dan risiko fidelity antarprotokol.
11. [PROVIDER_MATRIX.md](./PROVIDER_MATRIX.md) — matriks kemampuan dan variasi perilaku provider yang perlu dicocokkan.
12. [PROVIDER_REGISTRY_APPENDIX.md](./PROVIDER_REGISTRY_APPENDIX.md) — detail registry provider dan pemetaan executor untuk rekonsiliasi inventaris.
13. [OAUTH_AUDIT.md](./OAUTH_AUDIT.md) — alur OAuth, token lifecycle, callback, refresh, dan kontrak keamanan terkait.

### 3. Data, keamanan, UI, dan karakteristik operasional

14. [DATABASE_MIGRATION.md](./DATABASE_MIGRATION.md) — strategi dan risiko pemindahan schema/data/perilaku persistence ke SQLite + SQLx.
15. [SECURITY_AUDIT.md](./SECURITY_AUDIT.md) — temuan keamanan, prasyarat eksploitasi, dampak, serta area yang masih memerlukan verifikasi.
16. [FRONTEND_AUDIT.md](./FRONTEND_AUDIT.md) — cakupan dashboard, state, interaksi, dan kontrak frontend yang harus dipertahankan.
17. [PERFORMANCE_AUDIT.md](./PERFORMANCE_AUDIT.md) — karakteristik performa, concurrency, streaming, dan kebutuhan benchmark.

### 4. Target, pengujian, dan urutan delivery

18. [RUST_ARCHITECTURE.md](./RUST_ARCHITECTURE.md) — rancangan target Rust/Axum/Tokio, batas modul/workspace, dan integrasi SQLx.
19. [COMPATIBILITY_TEST_PLAN.md](./COMPATIBILITY_TEST_PLAN.md) — strategi fixture dan validasi paritas setelah lingkungan uji disetujui.
20. [FEATURE_ROADMAP.md](./FEATURE_ROADMAP.md) — urutan delivery berbasis dependensi, gate, dan risiko yang belum ditutup.

## Temuan keamanan utama

Temuan berikut harus dibaca bersama prasyarat dan batas buktinya:

- **DB reauthentication bypass** memerlukan request yang sebelumnya telah lolos middleware authentication; ini bukan bypass authentication tanpa prasyarat.
- **Conditional settings ciphertext disclosure** menunjukkan kondisi disclosure ciphertext, tetapi tidak membuktikan kompromi plaintext.
- Terdapat risiko **plaintext credential/API-key exposure** pada penyimpanan at rest dan jalur export; desain target harus menghilangkan atau secara eksplisit menerima risiko ini.
- Risiko **SSRF melalui configurable URL** bergantung pada threat model deployment, pihak yang dapat mengubah konfigurasi, dan kontrol egress/network yang diterapkan.
- Status **dependency advisory belum terkonfirmasi** karena dependency closure dan pemeriksaan advisory lokal tidak tersedia/dijalankan.

## Risiko paritas dan migrasi utama

Prioritas risiko lintas dokumen meliputi:

- ketidaksesuaian kontrak API yang tampak kecil tetapi memengaruhi status code, header, error body, auth, dan side effect;
- perbedaan semantik routing, provider/account fallback, retry, quota, dan pemilihan executor;
- hilangnya fidelity pada protocol translation, tool calls, event ordering, cancellation, dan streaming;
- perbedaan OAuth/token refresh dan lifecycle credential;
- migrasi schema, data, transactional behavior, concurrency, dan recovery dari persistence saat ini ke SQLite + SQLx;
- ketidakcocokan state dan interaksi dashboard ketika berpindah ke SvelteKit;
- perbedaan startup, shutdown, packaging, konfigurasi, filesystem, dan observability antara runtime saat ini, standalone binary, dan Docker;
- asumsi performa/concurrency yang belum dibuktikan dengan runtime validation.

Semua risiko tersebut tetap terbuka sampai kontrak diturunkan menjadi fixture yang disetujui dan hasil target dibandingkan dengan baseline yang sah.

## Mengapa validasi lokal belum dijalankan

Seperti dirinci dalam [LOCAL_VALIDATION.md](./LOCAL_VALIDATION.md), lingkungan lokal tidak memiliki `node_modules` untuk root, `tests`, maupun `cli`; tidak ada committed lockfile; dan tidak tersedia Vitest lokal maupun dependency closure yang dapat digunakan secara aman. Instalasi dependency atau pembuatan runner juga belum disetujui.

Kategori yang sengaja tidak dijalankan mencakup:

- chain `registerAll` yang dapat mencapai DB atau home state;
- real/E2E tests;
- DB, migration, filesystem, dan home-state tests;
- auth/SAML tests;
- key-access tests;
- security/OAuth tests.

Pengecualian ini mencegah akses secret/state pengguna, network access yang tidak disetujui, serta write di luar scope. Pengecualian bukan hasil lulus dan tidak boleh dipakai sebagai klaim kompatibilitas.

### Insiden scope yang belum diselesaikan

`LOCAL_VALIDATION.md` merekam atau mewajibkan pelaporan insiden berikut:

- `/tmp/closure.sh` dibuat di luar scope yang diizinkan dan belum dihapus;
- sebuah npm diagnostic log di luar repository dilaporkan/berpotensi ada; lokasi persisnya tidak dicantumkan di sini;
- pemeriksaan presence/status environment variable dan `.env` melampaui scope, tanpa mengekspos nilainya;
- status metadata network probe **uncertain** dan tidak boleh dinyatakan sebagai network access yang terkonfirmasi maupun sebagai bukti bahwa tidak ada akses.

Dalam task dokumentasi ini, kepatuhan scope pada repository berarti hanya `audit/README.md` yang dibuat dan dokumen audit lain dipertahankan. Pernyataan itu **tidak** menghapus atau menyangkal insiden eksternal di atas, dan tidak boleh disalahartikan sebagai klaim bahwa tidak ada perubahan di luar `audit/`. Artifact eksternal tersebut tidak diinspeksi atau dibersihkan. Inspeksi atau cleanup memerlukan persetujuan eksplisit.

## Checklist kelanjutan — tidak dijalankan otomatis

1. Baca README ini, [SOURCE_TRACEABILITY.md](./SOURCE_TRACEABILITY.md), dan [LOCAL_VALIDATION.md](./LOCAL_VALIDATION.md).
2. Konfirmasi branch/source baseline saat itu serta identifikasi dan pertahankan perubahan pengguna.
3. Dapatkan persetujuan eksplisit untuk isolated test environment, dependency installation, seluruh cache/write path, dan cleanup artifact apa pun.
4. Setelah import inspection, bangun synthetic tests yang tidak membaca secret, tidak menggunakan state pengguna, dan network-isolated.
5. Jalankan hanya test yang telah disetujui; laporkan hasilnya terpisah dari static evidence.
6. Tutup kontrak yang belum selesai untuk API/perilaku, OAuth, streaming/protocol translation, dan database migration.
7. Minta review dan persetujuan pengguna sebelum menulis test code atau memulai implementasi Rust.

**Gate wajib:** seluruh mandatory scoped fixtures harus lulus, atau setiap deviasi harus mendapatkan persetujuan eksplisit sebelum cutover atau implementasi dinyatakan memenuhi paritas.
