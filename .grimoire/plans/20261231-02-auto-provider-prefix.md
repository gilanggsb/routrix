<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Auto-Prefix Singkat untuk Provider Node & Add Connection

_Run or resume: load the grimoire-plan skill, read its `references/plan-execute.md`. Each `Read first` path names its skill._

**Goal:** Mencegah prefix UUID pada custom node dan memudahkan setup koneksi dengan auto-prefix singkat berbasis nama (membuang kata generik + pembeda pendek + anti-bentrok) di backend dan frontend, serta membuat `Model prefix` editable saat tambah koneksi pertama di drawer `Add Connection`.
**Branch:** feat/provider-models-bulk-delete
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Opsi A (auto-prefix identik di Frontend & Backend + editable pada koneksi pertama di `Add Connection` + preview jelas untuk legacy node kosong saat Edit/Add Connection). Ditolak: Opsi B frontend-only (API langsung tetap bisa jatuh ke UUID & cek bentrok telat); Opsi C auto-migrate massal saat startup (berisiko memutus Combo/client lama yang memakai prefix UUID).
**Assumptions:**
- Kata generik yang dilewati jika masih ada kata lain: `router`, `api`, `proxy`, `gateway`, `cloud`, `ai`, `node`, `provider`, `compatible`, `service`, `server`.
- Aturan kandidat singkat: 1 kata tersisa → maks 12 char (`"Weize Router"` → `weize`); ≥2 kata tersisa → kata pertama (maks 10 char) + `"-"` + kata terakhir (maks 4 char) (`"Weize Router Premium"` → `weize-prem`, `"Weize Router Pro"` → `weize-pro`); tanpa alfanumerik → fallback `node` / `provider`. Bentrok → tambah `-2`, `-3`, dst. (selalu valid `^[a-z0-9][a-z0-9._-]{0,63}$`).
- Pada `Add Connection` koneksi pertama, validasi & penyimpanan prefix terjadi sebelum menyimpan koneksi sehingga `409 Conflict` / `400 Bad Request` tidak pernah menghasilkan koneksi tersimpan parsial dan menjaga draft/API key tetap utuh di drawer.
- `DESIGN.md` sudah ada di root repo dan diperbarui in-place di T3.
**Out of scope:** Auto-migrate massal node lama di background saat startup/load, mengubah prefix koneksi ke-2+ dari drawer `Add Connection`, mengubah routing alias/combo yang sudah ada di luar `rename_model_prefix`.
**Security:**
- Input prefix tidak valid / path separator (`a/b`, panjang >64) pada `POST/PUT /api/provider-nodes` dan `POST /api/providers`: validasi ketat `is_valid_prefix` -> covered by T1.
- Race condition alokasi auto-prefix atau overwrite prefix koneksi yang sudah berjalan: dijalankan di bawah `credential_destination_lock` + tolak `prefix` baru saat provider sudah punya ≥1 koneksi -> covered by T1.
**Created:** 2026-12-31 10:33 (+07:00)
**Updated:** 2026-12-31 10:50 (+07:00)

## Tasks

### [x] T1. Generator auto-prefix & kontrak backend pada `/api/provider-nodes` dan `/api/providers`

- Loaded: grimoire/references/code-rules.md (earlier), grimoire-plan/references/plan-execute.md (earlier); skills: none
- Waits on: none
- Read first: grimoire/references/code-rules.md
- Files: `apps/server/src/features/providers/prefix.rs` (edit), `apps/server/src/features/providers/node_handlers.rs` (edit), `apps/server/src/features/providers/handlers.rs` (edit), `apps/server/src/api_tests/model_meta_tests.rs` (edit)
- Interface:
  - `prefix.rs`: ekspos `pub(crate) fn is_valid_prefix(prefix: &str) -> bool`, `pub(crate) fn suggest_auto_prefix_base(name: &str, fallback: &str) -> String`, dan `Database::unique_auto_prefix(&self, owner: &str, name: &str, fallback: &str) -> Result<String, DbError>`, serta `Database::change_provider_prefix` sebagai `pub(crate)`.
  - `POST /api/provider-nodes` & `PUT /api/provider-nodes/{id}` (`node_handlers.rs`): di bawah `credential_destination_lock`, jika `data.prefix` kosong/tidak ada, otomatis isi `data["prefix"] = unique_auto_prefix(&id, &name, "node")` (pada update dari node lama tanpa prefix / prefix dikosongkan, `prefix_changed = true` sehingga `upsert_provider_node_renaming` memindahkan model tersimpan); jika `data.prefix` diisi manual tapi tidak valid `is_valid_prefix`, tolak `400 Bad Request`.
  - `POST /api/providers` (`handlers.rs`, kontrak API baru yang disetujui bersama plan ini): terima field opsional top-level `"prefix"?: string` (tetap pertahankan response `{ "connection": ... }`). Di bawah `credential_destination_lock` dan **sebelum** menyimpan koneksi:
    - Jika `"prefix"` non-kosong: validasi `is_valid_prefix` (`400`); jika provider sudah punya ≥1 koneksi dan prefix berbeda dari `effective_prefix`, tolak `409 Conflict`; jika berbeda pada koneksi pertama, cek `prefix_taken` (`409`) lalu simpan lewat `change_provider_prefix` (`409` jika `rename_conflict`).
    - Jika `"prefix"` kosong/absen dan `provider` adalah custom node yang belum punya `data.prefix` serta masih 0 koneksi: otomatis tetapkan `unique_auto_prefix(&node.id, &node.name, "node")` lewat `change_provider_prefix`.
- Test: unit tests di `prefix.rs` (`auto_prefix_drops_generic_words_and_shortens_distinct_words`) + API tests di `model_meta_tests.rs` (`provider_node_auto_assigns_unique_short_prefix_when_omitted`, `first_connection_sets_or_auto_assigns_prefix_atomically_and_rejects_conflicts`).
- Edge cases:
  - `"Weize Router"` lalu `"Weize Router Premium"` lalu `"Weize Router"` lagi → `weize`, `weize-prem`, `weize-2` (test: unit & API test).
  - Nama semua kata generik (`"AI Proxy"`) atau simbol saja (`"---"`) → `ai-prox` / `node` valid (test: unit test).
  - Prefix bentrok atau karakter ilegal (`"a/b"`) saat `POST /api/providers` → `409`/`400` dan **0 koneksi tersimpan** (test: API test).
  - `POST /api/providers` dengan `"prefix"` berbeda pada provider yang sudah punya koneksi → `409` tanpa mengubah prefix maupun menambah koneksi (test: API test).
  - Legacy node (tanpa `data.prefix`) saat `PUT /api/provider-nodes/{id}` tanpa prefix atau `POST /api/providers` koneksi pertama → auto-assign prefix rapi & rename model lama (test: API test).
- Verify: `cargo test -p server --offline --locked auto_prefix provider_node_auto_assigns first_connection_sets_or_auto_assigns` dan `cargo test -p server --offline --locked model_meta` -> lulus.

### [x] T2. Helper auto-prefix frontend & dukungan payload `prefix` di layanan/state provider

- Loaded: grimoire/references/code-rules.md (earlier), grimoire-plan/references/plan-execute.md (earlier); skills: none
- Waits on: none
- Read first: grimoire/references/code-rules.md
- Files: `frontend/web/src/features/providers/logic/providers-pure.ts` (edit), `frontend/web/src/features/providers/services/providers-api.ts` (edit), `frontend/web/src/features/providers/logic/providers.ts` (edit), `frontend/web/tests/providers-actions.test.ts` (edit)
- Interface:
  - `providers-pure.ts`: ekspor `isValidProviderPrefix(prefix: string): boolean`, `suggestAutoPrefixBase(name: string, fallback?: string): string`, `suggestUniqueAutoPrefix(name: string, takenPrefixes: Iterable<string>, fallback?: string): string`, serta `hasExplicitPrefix(card: ProviderCardItem): boolean`.
  - `ConnectionDraft`: tambah `prefix: string`; `ProviderConnectionPayload`: tambah `prefix?: string`. `buildConnectionPayload` menyertakan `prefix` hanya jika diisi (non-kosong) pada koneksi baru.
- Test: unit tests di `providers-actions.test.ts` (matriks slug identik dengan Rust: `Weize Router -> weize`, `Weize Router Premium -> weize-prem`, `Weize Router Pro -> weize-pro`, collision `weize -> weize-2`, simbol -> `node`, validasi `isValidProviderPrefix`, serta `buildConnectionPayload` menyertakan/mengabaikan `prefix`).
- Edge cases:
  - Case-insensitive collision terhadap prefix dan provider ID lain (`"WEIZE"` dianggap terpakai -> `"weize-2"`) (test: `providers-actions.test.ts`).
  - Prefix panjang >64 karakter saat ditambah suffix `-2` tetap dipotong aman ≤64 karakter (test: `providers-actions.test.ts`).
  - Edit koneksi (`editing !== null`): `buildConnectionPayload` tidak mengirim field `prefix` (test: `providers-actions.test.ts`).
- Verify: `npm --prefix frontend/web run test:unit` -> lulus.

### [x] T3. UI auto-prefix di `ProviderNodeForm` & editable first-connection prefix di `ProviderConnectionForm`

- Loaded: grimoire/references/code-rules.md (earlier), grimoire-plan/references/plan-execute.md (earlier); skills: grimoire-ui
- Waits on: T1, T2
- Read first: grimoire/references/code-rules.md, grimoire-ui/SKILL.md
- Files: `DESIGN.md` (edit ringkas), `frontend/web/src/features/providers/ui/ProviderNodeForm.svelte` (edit), `frontend/web/src/features/providers/ui/ProviderConnectionForm.svelte` (edit), `frontend/web/src/features/providers/ui/ProvidersPage.svelte` (edit), `frontend/web/tests/providers-env-headers.spec.ts` (edit)
- Interface:
  - `ProviderNodeForm`: terima `takenPrefixes: string[]` (dari `providersState.allCards`, mengecualikan node yang sedang diedit). Saat `draft.prefix` kosong, tampilkan live preview di placeholder & hint (`Auto: <slug>/`, dan untuk Edit Node lama tanpa `data.prefix` tambahkan catatan bahwa model tersimpan akan ikut di-rename saat disimpan). Jika user mengetik manual, validasi inline `isValidProviderPrefix` dan hormati input user.
  - `ProviderConnectionForm`: terima `takenPrefixesFor: (providerId: string) => string[]` dan `cardFor: (providerId: string) => ProviderCardItem | null`.
    - Pada **koneksi pertama** (`!editing && (card?.connections.length ?? 0) === 0`): input `Model prefix` **editable** (bukan `readonly`), placeholder/hint menampilkan auto-prefix (`Auto: <slug>/`), default menampilkan prefix rapi (untuk built-in: `openrouter` / prefix tersimpan; untuk custom node tanpa prefix: auto-slug dari nama node; jika dikosongkan lalu submit, otomatis pakai auto-prefix). Validasi inline jika format tidak valid; saat server balas `409`, error tampil di drawer tanpa menghapus input/API key.
    - Pada **koneksi ke-2+** (`(card?.connections.length ?? 0) > 0`) atau **Edit Connection**: tetap `readonly` + link *"Change on the provider page"*.
  - `DESIGN.md`: perbarui ringkas aturan Providers drawer untuk auto-prefix node dan editable first-connection prefix.
- Test: Playwright E2E di `providers-env-headers.spec.ts` (create node `"Weize Router"` & `"Weize Router Premium"` tanpa isi prefix → otomatis `weize/` & `weize-prem/`; add connection pertama pada provider kosong bisa edit/biarkan auto-prefix, error `409` menjaga API key tetap di form; add connection ke-2 tetap `readonly`; edit node lama tanpa prefix menampilkan preview auto-prefix; 375px tanpa overflow).
- Edge cases:
  - Ganti pilihan provider di step 1 -> step 2 (`Add Connection`): nilai/preview prefix ikut berpindah sesuai provider terpilih (test: E2E).
  - Node lama dengan `data.prefix` kosong saat dibuka di Edit Node: preview auto-prefix terlihat sebelum klik Save, tidak mengubah apa pun jika klik Cancel (test: E2E).
  - Input prefix invalid (`a/b`) di form Node atau Add Connection: menampilkan pesan error inline dekat field dan memblokir submit (test: E2E).
- Verify: `npm --prefix frontend/web run check`, `npm --prefix frontend/web run test:unit`, dan Playwright `providers-env-headers.spec.ts` -> lulus.

## Review focus

- Paritas algoritma auto-prefix Rust (`prefix.rs`) vs TypeScript (`providers-pure.ts`) untuk kasus normal, generik, dan bentrok: covered by T1 & T2.
- Atomisitas `POST /api/providers` saat prefix bentrok (`409`) atau koneksi sudah ada (tidak ada koneksi tersimpan parsial & draft/API key tetap aman): covered by T1 & T3.
- Legacy node tanpa `data.prefix` tidak diubah diam-diam dan aman saat di-rename lewat Edit Node / koneksi pertama: covered by T1 & T3.
