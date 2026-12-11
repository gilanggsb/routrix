<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P12 Legacy 9router `db.json` Importer & Prefix Routing Compatibility

_Approved by user (`/goal oke gas kerjain semua`) on branch `feat/initial-skeleton` (`2026-12-11 08:02 WIB`)._

**Goal:** Support atomic dual-format database import (`routrix-encrypted-export-v1` strict ciphertext OR legacy `9router` `db.json` export with plaintext normalization + AES-256-GCM sealing + SSRF validation), enable prefix-based & `nodeId` model routing across `providerSpecificData.prefix` / `providerNodes.prefix` + `anthropic-compatible*` Claude protocol mapping, and add a JSON file loader in `/dashboard/settings`.
**Branch:** feat/initial-skeleton
**Previous phase:** `.grimoire/plans/20261210-08-probes-streaming-proxy-pricing-hardening.md` (`done`, committed at `e649fe9`, followed by `71e0cad`)

## Approved Decisions (2026-12-11)
1. **Dual-Format `POST /api/settings/database`**: Keep `routrix-encrypted-export-v1` (`schemaVersion: 2`) strict (`allow_legacy_plaintext = false`), while detecting legacy `9router` `db.json` exports (missing `format` / `schemaVersion`, holding 9router structure) and normalizing flat connections/nodes/keys/aliases/combos/customModels/pricing into Schema v2 with full SSRF validation and AES-256-GCM sealing under `active_key` before touching live SQLite state.
2. **Settings & Secret Safety**: Strip `settings.password` / `mitmSudoEncrypted` from imported `9router` payloads and preserve local `mitmSudoEncrypted`; never weaken `requireLogin` or local dashboard password auth (`auth.json`).
3. **Prefix & Node Routing Compatibility**: Match combo/model prefixes (`prefix/model`) against `provider`, `data.prefix`, `data.providerSpecificData.prefix`, and linked `providerNodes.prefix` in `resolve_execution_candidates`, and map `anthropic-compatible*` providers to `FormatLabel::Claude`.

## Tasks
- [x] **T1**: Add `normalize_9router_db_import` dual-format support in `apps/server/src/db.rs`, `anthropic-compatible*` support in `apps/server/src/translate.rs`, prefix/node matching in `Database::resolve_execution_candidates`, plus Rust unit/API integration tests.
- [x] **T2**: Add JSON file picker loader & dual-format copy in `DatabaseRecoveryCard.svelte`, `settings-pure.ts`, `settings.ts`, and `SettingsPage.svelte`.
- [x] **T3**: Add frontend unit tests (`tests/feature-logic.test.ts`), E2E test (`tests/dashboard-management.spec.ts`), run `make check` + `make test` (`cargo test` default & `e2e-fixture`, `test:unit`, `svelte-check`, `vite build`, all 3 Playwright suites), complete independent `research` subagent review (`APPROVED`), and finalize docs/commits.
