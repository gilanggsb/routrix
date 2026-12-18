<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Lengkapi Katalog Providers & Logo dari Referensi 9router

_Run or resume: read `references/plan-execute.md`._

**Goal:** Melengkapi daftar built-in LLM provider (Free Tier & API Key) dan menampilkan logo asli setiap provider di `/dashboard/providers` (grid & detail view) mengacu pada `9router`, dengan tetap kompatibel penuh dengan gateway Rust Routrix dan tema dark `--rx-*`.
**Branch:** `feat/providers-catalog-and-logos`
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Salin aset PNG pilihan dari `9router/public/providers/` ke `frontend/web/static/providers/`, buat `ProviderIcon.svelte` + `provider-icon.ts` (alias & 404 session-cache), perluas `BUILTIN_PROVIDER_DEFS` khusus provider LLM API Key & Free Tier yang kompatibel dengan format OpenAI/Claude/Responses di gateway Routrix, lalu sinkronkan `default_provider_base_url()` di Rust. Rejected: menyalin seluruh ~150 entry registry 9router (banyak yang OAuth-only, Web Cookie, atau media-only TTS/STT/Image/Video yang tidak didukung backend Routrix).
**Assumptions:** `DESIGN.md` sudah ada dan menjadi acuan gaya dark control plane (`--rx-*`); provider yang ditambahkan difokuskan ke ~28 LLM API Key & Free Tier provider dengan endpoint OpenAI-compatible, Claude Messages, atau OpenAI Responses; `ProviderCatalog` tetap mempertahankan `builtinCards` agar consumer lain (`chat-pure.ts`, `model-picker.ts`) tidak breaking, sambil menambahkan `freeTierCards` & `apiKeyCards` (atau field `category`) untuk section UI.
**Out of scope:** OAuth browser/CLI login flow, Web Cookie provider, media-only provider (TTS/STT/Image/Video/Search), dan perubahan protokol translasi baru di `apps/server/src/features/gateway/translate/`.
**Security:** Path traversal / injeksi URL gambar pada `ProviderIcon`: `resolveProviderIconId()` menormalkan ID ke `[a-z0-9-]` saja dan hanya membentuk path `/providers/${id}.png` yang lolos CSP `img-src 'self'` (covered by T2 & T5). Semua `defaultBaseUrl` menggunakan HTTPS publik yang valid terhadap SSRF guard (covered by T4).
**Created:** 2026-12-18 14:06 (WIB)
**Updated:** 2026-12-18 14:06 (WIB)

## Tasks

### [x] T1. Salin aset logo provider dari 9router ke `frontend/web/static/providers/`

- Waits on: none
- Files: `frontend/web/static/providers/*.png` (new — 33 file PNG dari `~/Documents/Workspace/frontend/9router/public/providers/`: `openai.png`, `claude.png`, `anthropic.png`, `anthropic-m.png`, `oai-cc.png`, `oai-r.png`, `openrouter.png`, `gemini.png`, `nvidia.png`, `deepseek.png`, `groq.png`, `mistral.png`, `xai.png`, `together.png`, `fireworks.png`, `cerebras.png`, `perplexity.png`, `cohere.png`, `nebius.png`, `sambanova.png`, `siliconflow.png`, `alicode-intl.png`, `venice.png`, `vercel.png`, `glm.png`, `minimax.png`, `kimi.png`, `ollama.png`, `chutes.png`, `hyperbolic.png`, `huggingface.png`, `byteplus.png`, `azure.png`)
- Interface: Static files disajikan di `/providers/<id>.png` pada dev (`vite dev`) dan production build (`adapter-static` → `ServeDir`).
- Test: Cek keberadaan seluruh 33 file PNG dan ukuran file > 0 byte.
- Edge cases: Provider custom node (`openai-compatible`, `anthropic-compatible`) menggunakan `oai-cc.png`, `oai-r.png`, atau `anthropic-m.png` agar tetap memiliki logo jelas.
- Verify: `ls frontend/web/static/providers/*.png | wc -l` -> `33`

### [ ] T2. Tambah utilitas `provider-icon.ts` dan komponen `ProviderIcon.svelte`

- Waits on: T1
- Files: `frontend/web/src/features/providers/logic/provider-icon.ts` (new), `frontend/web/src/features/providers/ui/ProviderIcon.svelte` (new), `frontend/web/tests/feature-logic.test.ts` (edit)
- Interface:
  - `resolveProviderIconId(providerId: string): string` (sanitasi `[a-z0-9-]`, terapkan `ICON_ALIASES`, cek `failedIds`)
  - `getProviderIconSrc(providerId: string): string | null` → `/providers/${id}.png` atau `null`
  - `markProviderIconMissing(providerId: string): void` & `resetMissingProviderIcons(): void` (untuk unit test)
  - `<ProviderIcon providerId={...} alt={...} shortCode={...} color={...} size={32 | 44} custom={...} />`
- Test: Unit test di `feature-logic.test.ts`: resolusi alias (`openai-compatible` → `oai-cc`, `openai-responses` → `oai-r`, `anthropic-compatible` → `anthropic-m`, `vercel-ai-gateway` → `vercel`), penolakan karakter ilegal (`../secret` → `''`), dan session cache `markProviderIconMissing` mengembalikan `null`.
- Edge cases: Gambar 404 / gagal load → `onerror` menandai ID di `failedIds` dan langsung render fallback `shortCode` tanpa spam request ulang; ID kosong/asing → langsung fallback `shortCode`.
- Verify: `npm --prefix frontend/web run test:unit` -> semua test termasuk suite `provider-icon` lulus

### [ ] T3. Perluas katalog `BUILTIN_PROVIDER_DEFS`, section Free Tier / API Key, logo di Card & Detail, dan auto-sync Base URL di Form

- Waits on: T2
- Files: `frontend/web/src/features/providers/logic/providers-pure.ts` (edit), `frontend/web/src/features/providers/ui/ProviderCard.svelte` (edit), `frontend/web/src/features/providers/ui/ProviderDetailView.svelte` (edit), `frontend/web/src/features/providers/ui/ProvidersCatalogView.svelte` (edit), `frontend/web/src/features/providers/ui/ProviderConnectionForm.svelte` (edit), `frontend/web/src/features/providers/ui/ProvidersPage.css` (edit), `frontend/web/tests/feature-logic.test.ts` (edit)
- Interface:
  - `ProviderCategory = 'free-tier' | 'apikey'`
  - `BuiltinProviderDef` + `ProviderCardItem` ditambah `category: ProviderCategory`, `iconId: string`, `color: string`, `priority: number`
  - `BUILTIN_PROVIDER_DEFS` mencakup ~28 provider LLM:
    - **Free Tier**: `openrouter`, `gemini`, `nvidia`, `groq`, `cerebras`, `byteplus`, `huggingface`, `ollama`
    - **API Key**: `openai`, `claude`, `openai-responses`, `deepseek`, `xai`, `mistral`, `together`, `fireworks`, `perplexity`, `cohere`, `nebius`, `sambanova`, `siliconflow`, `alicode-intl`, `venice`, `vercel-ai-gateway`, `glm`, `minimax`, `kimi`, `chutes`, `hyperbolic`, `openai-compatible`
  - `ProviderCatalog` tetap mengekspor `customCards` & `builtinCards` (kompatibel dengan `chat-pure.ts` & `model-picker.ts`), ditambah helper/field `freeTierCards` & `apiKeyCards` (terurut: connected duluan, lalu `priority`, lalu `name`).
  - `ProvidersCatalogView.svelte`: tampilkan 3 section (**Custom Providers (Compatible Nodes)**, **Free Tier Providers**, **API Key Providers**) + tombol *"Show all N providers"* di section API Key saat daftar > 16 dan tidak sedang search/filter.
  - `ProviderCard.svelte` & `ProviderDetailView.svelte`: ganti `<span class="provider-avatar">` statis dengan `<ProviderIcon>`.
  - `ProviderConnectionForm.svelte`: saat mode Create dan user mengubah `<select id="conn-provider">`, otomatis perbarui `draft.baseUrl` ke `defaultBaseUrl` provider terpilih (jika user belum mengedit URL secara manual atau URL masih bernilai default provider sebelumnya).
- Test: Unit test di `feature-logic.test.ts`: verifikasi jumlah & keunikan ID `BUILTIN_PROVIDER_DEFS`, pemisahan `freeTierCards` vs `apiKeyCards`, sorting connected-first, kompatibilitas `filterProviderCards(catalog.builtinCards, 'claude', 'empty')`, dan helper resolusi `defaultBaseUrl` saat ganti provider.
- Edge cases: Koneksi orphan/legacy (provider ID tidak ada di `BUILTIN_PROVIDER_DEFS` maupun `nodes`) tetap muncul di `apiKeyCards`/`builtinCards` dengan fallback icon/shortCode; perubahan dropdown provider di mode Edit tidak menimpa `baseUrl` yang sudah tersimpan; dark theme & mobile layout (`<=640px`) tetap rapi sesuai `DESIGN.md`.
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run test:unit && npm --prefix frontend/web run build` -> 0 error TypeScript/Svelte, semua unit test lulus, `frontend/web/build/providers/*.png` terbentuk

### [ ] T4. Sinkronkan `default_provider_base_url()` di backend Rust

- Waits on: T3
- Files: `apps/server/src/shared/db_core/models.rs` (edit)
- Interface: `pub fn default_provider_base_url(provider: &str) -> Option<&'static str>` mencakup seluruh provider ID baru yang ada di `BUILTIN_PROVIDER_DEFS` (case-insensitive) dengan base URL HTTPS yang konsisten dengan frontend (tanpa suffix `/chat/completions`, `/messages`, atau `/responses` karena `provider_endpoint_url()` menambahkannya otomatis).
- Test: Unit test di `models.rs` memastikan mapping `default_provider_base_url` untuk provider utama (`openrouter`, `gemini`, `deepseek`, `groq`, `nvidia`, `mistral`, `xai`, `together`, `fireworks`, `cerebras`, `perplexity`, `cohere`, `nebius`, `sambanova`, `siliconflow`, `alicode-intl`, `venice`, `vercel-ai-gateway`, `glm`, `minimax`, `kimi`, `chutes`, `hyperbolic`, `byteplus`, `huggingface`, `ollama`) mengembalikan URL yang valid dan provider tidak dikenal tetap mengembalikan `None`.
- Edge cases: Case-insensitivity (`"OpenRouter"`, `"DEEPSEEK"`) tetap cocok; tidak memutus perilaku `openai`, `openai-responses`, `claude`, `anthropic`.
- Verify: `cargo test --manifest-path apps/server/Cargo.toml` -> semua unit & integration test lulus

## Review focus

- Kesesuaian `defaultBaseUrl` antara frontend (`providers-pure.ts`) dan backend (`models.rs`), terutama tidak adanya double-suffix `/chat/completions`: covered by T3 & T4.
- Aset `/providers/*.png` ikut ter-bundle di `frontend/web/build/providers/` dan tampil rapi di dark theme (logo gelap seperti `openai`/`vercel`/`xai` tetap terlihat kontras di atas container): covered by T1, T2, T3.
- Tidak ada regresi pada test existing (`feature-logic.test.ts`, `chat-pure.ts`, `model-picker.ts`, dan `apps/server` compatibility tests): covered by T3 & T4.
