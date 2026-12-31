<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Bulk Delete Model (Click-to-Select), Cleanup Referensi, Warning, & Family Group

_Run or resume: load the grimoire-plan skill, read its `references/plan-execute.md`. Each `Read first` path names its skill._

**Goal:** Menambahkan bulk delete model (hard delete atomik + click-to-select + modal konfirmasi dengan daftar Combo/Alias terdampak & checkbox opsional cleanup), warning kecil di Combo/Alias saat model hilang, merapikan baris status test model (2-line agar tidak nabrak & sejajar), serta merapikan filter `Family` menjadi `Claude, GPT, Gemini, DeepSeek, GLM, Kimi, Others`.
**Branch:** feat/provider-models-bulk-delete
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Opsi C (endpoint `POST /api/models/alias/bulk-delete` atomik **hard delete** + `cleanupReferences` opsional dalam 1 transaksi SQLite) + selection mode tanpa checkbox permanen (muncul saat baris diklik atau klik `Select`, action bar sticky di bawah `.models-foot`) + `family_from_id` dihitung dinamis saat read sehingga model lama di `kv` ikut ter-group tanpa migrasi.
**Assumptions:**
- **Hard delete** permanen (tanpa `deleted_at`/undo).
- `cleanupReferences: true` (checkbox **default unchecked**): hapus alias terkait (multi-hop aman siklus) dan keluarkan model dari array `models` combo (support string & object `{ "model": ... }`), **combo tetap ada** walau `models` jadi `[]`.
- Hanya model `source: 'alias'` (`row.aliasKey !== null`) yang bisa dipilih; `Imported` (`custom_models`) tidak ikut dipilih.
- `Select all` & `Delete` hanya berlaku pada baris selectable yang sedang **tampil** sesuai search/filter aktif.
- Family group: `Claude` (`claude*`), `GPT` (`gpt-*`, `gpt`, `o1`/`o3`/`o4`), `Gemini` (`gemini*`), `DeepSeek` (`deepseek*`), `GLM` (`glm*`), `Kimi` (`kimi*`, `moonshot*`), selain itu `Others` (urutan tetap: `Claude, GPT, Gemini, DeepSeek, GLM, Kimi, Others`; `Others` selalu di akhir).
- Warning di Combos/Aliases dihitung live dari `models ∪ Object.keys(aliases) ∪ combos.name ∪ customModels.{rawId,scopedId}` (case-insensitive).
- `DESIGN.md` sudah ada dan diperbarui in-place di T4/T5.
**Out of scope:** Soft delete/undo, hapus `custom_models` (`Imported`), hapus combo utuh, ubah pembatasan API key.
**Security:**
- Auth/CSRF bypass pada endpoint mutasi baru: wajib `authorize_mutation(&state, &headers)` -> covered by T2.
- Payload array tanpa batas / field ekstra: `request_json` + strict `{ "aliases": string[], "cleanupReferences"?: boolean }`, tolak kosong/blank/non-string/`> 500` -> covered by T1, T2.
- Penghapusan parsial atau orphan `model_meta` / combo korup: 1 transaksi SQLite + `enforce_sidecar_modes()` -> covered by T1.
**Created:** 2026-12-31 08:50 (+07:00)
**Updated:** 2026-12-31 09:19 (+07:00)

## Tasks

### [x] T1. Perbaiki grouping `family_from_id` & hitung `family` dinamis saat read

- Loaded: grimoire/references/code-rules.md (earlier), grimoire-plan/references/plan-execute.md (earlier); skills: none

- Waits on: none
- Read first: grimoire/references/code-rules.md
- Files: `apps/server/src/features/models/meta.rs` (edit), `apps/server/src/api_tests/model_meta_tests.rs` (edit), `frontend/web/src/features/providers/logic/providers-pure.ts` (edit), `frontend/web/tests/providers-actions.test.ts` (edit)
- Interface: `family_from_id(model)` mengembalikan salah satu dari `"Claude"`, `"GPT"`, `"Gemini"`, `"DeepSeek"`, `"GLM"`, `"Kimi"`, `"Others"`. Di `complete()` (`meta.rs`), selalu timpa field `"family"` dari `family_from_id(model)` agar entri `model_meta` lama (`GPT-4o`, `o-series`, dll.) langsung rapi tanpa migrasi DB. Di `providers-pure.ts`, `modelFamilies` mengurutkan sesuai `['Claude', 'GPT', 'Gemini', 'DeepSeek', 'GLM', 'Kimi', 'Others']` (default fallback `'Others'`).
- Test: update `families_group_by_base_name` di `meta.rs`, assertion di `model_meta_tests.rs`, dan `providers-actions.test.ts` (termasuk `claude-*`, `gpt-5`, `gpt-4.1`, `o3-mini`, `gemini-2.5-pro -> Gemini`, `deepseek-r1`, `glm-4.5`, `kimi-k2`, `moonshot-*`, `llama-3.3 -> Others`).
- Edge cases:
  - row `model_meta` lama di SQLite masih menyimpan `"family": "GPT-4o"`: hasil API `/api/models` tetap mengembalikan `"GPT"`.
  - model tanpa meta entry: fallback di frontend memakai `"Others"`.
- Verify: `cargo test -p server --offline --locked families_group_by_base_name model_meta_and_provider_prefix` dan `npm --prefix frontend/web run test:unit` -> lulus.

### [x] T2. Tambah transaksi DB `delete_aliases_bulk` + endpoint `POST /api/models/alias/bulk-delete`

- Loaded: grimoire/references/code-rules.md (earlier), grimoire-plan/references/plan-execute.md (earlier); skills: none
- Waits on: none
- Read first: grimoire/references/code-rules.md
- Files: `apps/server/src/features/models/repo.rs` (edit), `apps/server/src/routes.rs` (edit), `apps/server/src/api.rs` (edit), `apps/server/src/features/models/handlers.rs` (edit), `apps/server/src/features/models/mod.rs` (edit), `apps/server/src/db_tests/compatibility_crud_tests.rs` (edit), `apps/server/src/api_tests/model_bulk_delete_tests.rs` (new), `apps/server/src/api_tests/mod.rs` (edit)
- Interface: Public API baru (approval-gated bersama plan ini): `routes::MODELS_ALIAS_BULK_DELETE = "/api/models/alias/bulk-delete"` (`POST`). Auth: `authorize_mutation`. Request strict `{ "aliases": string[], "cleanupReferences"?: boolean }` (default `false`, max `MAX_BULK_DELETE_ALIASES = 500`, tanpa DB -> `503`). Response `200 OK`: `{ "deleted", "deletedCount", "notFound", "removedAliases", "updatedCombos" }`.
  - Dalam 1 transaksi SQLite: deduplikasi, hapus `kv` (`model_aliases`) + `model_meta`. Jika `cleanup_references == true`, hapus alias yang merujuk ke alias terhapus secara iteratif (aman siklus) + keluarkan entry string/`{ "model": ... }` dari `models` combo & update `updatedAt` (combo tidak dihapus walau `[]`). Akhiri dengan `enforce_sidecar_modes()`.
- Test: DB tests (`bulk_delete_aliases_is_atomic_and_cleans_meta`, `bulk_delete_aliases_cleanup_references_handles_chains_and_combos`, `bulk_delete_aliases_rejects_invalid_input`) dan API test (`bulk_delete_aliases_endpoint_enforces_auth_validation_and_contract`: 401/403/400/200 untuk `false` & `true`).
- Edge cases:
  - list kosong / blank / `> 500` / extra key: `400` / `InvalidInput` tanpa ubah DB.
  - alias chaining melingkar (`a -> b -> a`): berhenti aman.
  - combo berisi model lain atau object `{ "model": ... }`: model lain tetap utuh.
- Verify: `cargo test -p server --offline --locked bulk_delete_aliases` dan `cargo check --workspace --offline --locked` -> lulus.

### [x] T3. API client, action, state, dan helper deteksi referensi di frontend

- Loaded: grimoire/references/code-rules.md (earlier), grimoire-plan/references/plan-execute.md (earlier); skills: none
- Waits on: T2
- Read first: grimoire/references/code-rules.md
- Files: `frontend/web/src/lib/routes.ts` (edit), `frontend/web/src/features/providers/services/providers-api.ts` (edit), `frontend/web/src/features/providers/logic/providers.ts` (edit), `frontend/web/src/features/providers/state/providers-state.svelte.ts` (edit), `frontend/web/src/features/models/logic/models-pure.ts` (edit), `frontend/web/src/features/models/state/models-state.svelte.ts` (edit), `frontend/web/tests/providers-actions.test.ts` (edit), `frontend/web/tests/models-actions.test.ts` (edit)
- Interface:
  - `API_ROUTES.modelAliasBulkDelete`, `deleteProviderModels(aliases, cleanupReferences = false)`, `deleteProviderModelsAction` (pending key `providerActionKey(providerId, 'delete-models')`).
  - `ProvidersState`: `deleteModels(providerId, aliases, cleanupReferences)` + `loadModelReferences()`.
  - `models-pure.ts`: `buildKnownModelSet`, `isModelMissing`, `findModelReferences` (multi-hop aman siklus).
  - `ModelsState`: simpan `availableModels` & `customModels` dari `fetchModelsAndCombos()`.
- Test: unit test di `providers-actions.test.ts` dan `models-actions.test.ts`.
- Edge cases:
  - array kosong: return cepat tanpa `fetch`.
  - `customModels` (`rawId` vs `scopedId`): keduanya masuk `known`.
  - self-mapping `alias === target`: tidak dihitung referensi.
- Verify: `npm --prefix frontend/web run test:unit` -> lulus.

### [x] T4. Click-to-select bulk delete & modal konfirmasi di `ModelsPanel`

- Loaded: grimoire/references/code-rules.md (earlier), grimoire-plan/references/plan-execute.md (earlier); skills: grimoire-ui
- Waits on: T1, T3
- Read first: grimoire/references/code-rules.md, grimoire-ui/SKILL.md
- Files: `DESIGN.md` (edit ringkas), `frontend/web/src/features/providers/ui/ProvidersPage.svelte` (edit), `frontend/web/src/features/providers/ui/ProviderDetailView.svelte` (edit), `frontend/web/src/features/providers/ui/ModelsPanel.svelte` (edit), `frontend/web/src/features/providers/ui/ProvidersPage.css` (edit), `frontend/web/tests/providers-env-headers.spec.ts` (edit)
- Interface:
  - **Default tanpa checkbox** dan tanpa bar seleksi atas (tampilan ringkas seperti sekarang).
  - Tambah tombol `Select` / `Done` di `.models-bar`, DAN klik baris model alias mana pun (di luar tombol Copy/Test/Remove) langsung masuk mode seleksi dengan baris tersebut terpilih.
  - Saat mode seleksi aktif: checkbox muncul di baris `aliasKey !== null`, dan bar aksi **sticky di bawah** (`.models-foot`): `Select all (N)` (`indeterminate`), count terpilih, `Cancel`, dan `Delete K` / `Delete All (K)`.
  - Layout `.model-row` 2-baris (ID + badge `Imported`/`alias:` di baris 1, status test `● Passed / Failed / Not tested` dengan `text-overflow: ellipsis` + `title` tooltip di baris 2) | kolom `model-caps` sejajar lurus | kolom `model-actions` lebar tetap (`4.35rem`) sehingga error panjang tidak pernah menabrak tombol Test dan baris `Imported` tetap sejajar.
  - `ModalDialog` konfirmasi (`title="Remove selected models"`, `closeDisabled={bulkDeleting}`): preview model (maks 10 + `and X more`), catatan hard delete, blok warning (`--rx-warning`) daftar Combo/Alias terdampak + **checkbox default unchecked** untuk `cleanupReferences: true` (disembunyikan jika cek referensi gagal).
  - Kunci saat `locked || run !== null`; `Select all` & `Delete` hanya untuk baris yang **sedang tampil**.
- Test: E2E di `providers-env-headers.spec.ts` (default tanpa checkbox, klik baris memunculkan checkbox & `.models-foot`, filter menyembunyikan model, modal warning + unchecked/checked cleanup, plus existing scroll/import/family tests).
- Edge cases:
  - hanya baris `Imported`: tombol `Select` disabled, klik baris tidak memicu seleksi; badge `Imported` berada di samping ID agar kolom `model-caps` tetap sejajar lurus.
  - pesan status/error test panjang (mis. HTTP 404): terpotong `ellipsis` dengan tooltip `title` penuh, tidak pernah menabrak tombol Test.
  - aksesibilitas keyboard: tombol `Select`/`Done`, checkbox, dan `ModalDialog` sepenuhnya bisa dioperasikan dengan Tab/Enter/Space/Escape.
  - uncheck baris terakhir lewat klik baris: keluar mode seleksi (atau lewat `Done`/`Cancel`).
  - mobile `<=860px`: tanpa overflow horizontal.
  - setelah UI asli selesai & terverifikasi, hapus `.grimoire/mockups/provider-bulk-delete.html` (dan folder `.grimoire/mockups/` bila kosong).
- Verify: `npm --prefix frontend/web run check`, `npm --prefix frontend/web run test:unit`, dan Playwright `providers-env-headers.spec.ts` -> lulus.

### [x] T5. Warning kecil di Combo & Alias (row + modal detail) saat model sudah dihapus

- Loaded: grimoire/references/code-rules.md (earlier), grimoire-plan/references/plan-execute.md (earlier); skills: grimoire-ui
- Waits on: T3
- Read first: grimoire/references/code-rules.md, grimoire-ui/SKILL.md
- Files: `DESIGN.md` (edit ringkas), `frontend/web/src/features/models/ui/ModelsPage.svelte` (edit), `frontend/web/src/features/models/ui/CombosTab.svelte` (edit), `frontend/web/src/features/models/ui/ComboRow.svelte` (edit), `frontend/web/src/features/models/ui/ComboFormModal.svelte` (edit), `frontend/web/src/features/models/ui/AliasesTab.svelte` (edit), `frontend/web/src/features/models/ui/AliasRow.svelte` (edit), `frontend/web/src/features/models/ui/AliasFormModal.svelte` (edit), `frontend/web/src/features/models/ui/ModelsPage.css` (edit), `frontend/web/tests/models-missing-warning.spec.ts` (new)
- Interface: Teruskan `knownModels: ReadonlySet<string>` dari `ModelsState`; badge warning kecil (`--rx-warning` + `AlertTriangle`) di `ComboRow` & `AliasRow`, dan warning inline kecil di `ComboFormModal` & `AliasFormModal` (`"Not in registered models"`). Tidak memblokir Save/Edit/Delete.
- Test: Playwright `models-missing-warning.spec.ts` (baris valid tanpa warning, baris model terhapus ada badge & warning inline saat detail dibuka).
- Edge cases:
  - saat `loading` atau fetch `/api/models` gagal: tidak ada false warning.
  - `customModels.scopedId`, combo name, atau alias lain: tidak diberi warning.
- Verify: `npm --prefix frontend/web run check`, `npm --prefix frontend/web run test:unit`, dan Playwright `models-missing-warning.spec.ts` -> lulus.

## Review focus

- Checkbox tidak tampil di state default; muncul mulus saat baris diklik atau klik `Select` tanpa merusak tinggi scroll `.models-body`: covered by T4.
- `family_from_id` menimpa cache `"family"` lama (mis. `GPT-4o`) secara konsisten ke `Claude/GPT/Gemini/DeepSeek/GLM/Kimi/Others`: covered by T1.
- Pesan error test panjang di `.model-row` tidak menabrak `.model-actions`, dan baris `Imported` sejajar dengan baris alias: covered by T4.
- Transaksi SQLite atomik (hard delete + opsional cleanup alias chaining & combo entry tanpa hapus combo utuh): covered by T2.
- Sinkronisasi `visibleSelectedKeys` & default checkbox cleanup unchecked: covered by T4.
- Tanpa false positive warning di Combos/Aliases: covered by T3 & T5.
