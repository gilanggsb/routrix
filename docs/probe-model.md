# Probe Model

Verify the underlying LLM identity behind a configured provider, a gateway model/alias/combo, or a public custom endpoint directly from the Routrix dashboard (`/dashboard/probe`).

## How It Works

1. **Challenge Prompts:** Routrix uses the [`lmfpd`](https://crates.io/crates/lmfpd) crate (Dubias Rust SDK, MIT) to generate random-number challenges (3 prompts per round, up to 3 rounds / 9 requests total).
2. **Local Scoring:** Model replies are scored locally inside Routrix against cached Dubias reference data (`unified_bank.json` and `shared_detector.bin`). **No API keys or provider credentials are ever sent to third parties.**
3. **Target Modes:**
   - **Provider:** Targets a single provider connection as `prefix/model` without combos or fallback.
   - **Model / Combo:** Targets a gateway model, alias, or combo through normal Routrix routing (including fallback).
   - **Custom endpoint:** Fetches available models via `POST /api/probe/custom/models` (`GET <base_url>/models`) and sends challenges directly via `OutboundClient` (SSRF-checked, public hosts only). The custom API key stays in memory only and is never written to the database, logs, or history.
4. **Protocols:** Supports **Chat Completions** (`/v1/chat/completions`, default), **Responses** (`/v1/responses`, like Codex), and **Messages** (`/v1/messages`, like Claude Code).

## Temporary Gateway Keys (Provider & Model Modes)

When probing through the Routrix gateway (`Provider` or `Model / Combo` mode):

- Routrix creates a temporary API key named `Probe Model <UTC timestamp>` scoped strictly (`accessRestricted`) to the target model.
- Global privacy firewall, custom headers, proxy pools, rate limits, and usage tracking apply normally, so probe traffic can be filtered by key name in Usage.
- The temporary key is deleted in cleanup on completion, error, timeout, user cancellation, or task panic. Any orphaned `Probe Model` keys older than 1 hour are swept on server startup.

## Rounds, Thresholds & Verdicts

- **Early stop after Round 1:** If top-candidate confidence is $\ge 0.95$.
- **Multi-round confirmation:** Up to 3 rounds; a decisive verdict is emitted when 2 rounds agree on the same model with confidence $\ge 0.80$ each.
- **Calibration basis:** Thresholds come from the Dubias 2026-12-30 holdout evaluation (180 groups, 90 identities): $\ge 0.95$ achieved 153/154 accuracy; $\ge 0.80$ achieved 160/167 accuracy.
- **Verdict levels:** `Verified`, `Twin Match`, `Same Family`, `Likely Substituted`, `Inconsistent`, `Inconclusive`, `Unverifiable`, and `Failed`.

## Reference Data & Settings

Configure Probe Model in **Settings &rarr; Data & Sync &rarr; Probe Model**:

- **Feature toggle:** When disabled, Probe Model is hidden from the sidebar, `/api/probe/*` returns `404`, and no reference downloads occur.
- **Daily check (00:00 UTC):** Checks for updated `bundle.json` once per UTC day and re-downloads only when the detector SHA-256 changes.
- **Sources:** `lm.ikale.io` (default), `jsdmirror` CDN, custom URL, or local directory (`unified_bank.json` + `shared_detector.bin`).

## Limitations

- Closed-set scoring applies only to models present in the Dubias reference library.
- Results reflect only the requests sent during the probe.
- A provider that intentionally detects or spoofs probe prompts can still bypass detection.
