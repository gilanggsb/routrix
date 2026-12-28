# Test text: fall back to regex when NER fails

Status: done
Branch: fix/preview-scan-regex-fallback

## Goal

`POST /api/privacy/scan` returns `502 ner_failed` when the model fails or the 10 s budget runs out.
On a slow VPS a long text always hits this, and the user sees no result at all. The gateway already
falls back to regex in this case. Make the preview do the same, and say so clearly.

## Behavior

- Model fails / budget runs out: rescan with `regex_only` (no model, no cache write) and return 200
  with `"nerPartial": true`. Regex findings and known credentials are still reported.
- No free permit: unchanged, `429 ner_busy` (retry gives the full result).
- Regex fallback itself fails: `502 ner_failed` (unchanged code).
- UI (Test text): a warning line "Names and addresses were not checked (NER failed or ran out of
  time). Regex rules only." when `nerPartial` is true. Findings still highlight.

## Tasks

| ID | Goal | Files | CODER |
|---|---|---|---|
| T1 | Backend fallback + tests | `features/privacy/handlers.rs`, `ner/tests/preview_tests.rs` | native |
| T2 | UI warning + parse `nerPartial` + test | `logic/privacy-scan.ts`, `services/settings-api.ts`, `ui/PrivacyTestText.svelte`, `ui/CustomRulesEditor.svelte` (type only), a unit test | native |
| T3 | Docs | `docs/ner.md`, `docs/privacy-firewall.md` if it mentions 502 | native |

## Acceptance

- T1: failing-model test now expects 200 with `nerPartial: true` and the regex finding (e.g. an email)
  present; permit is back. (Budget-exceeded is the same `Err` path; a direct test would need the 10 s budget, so it is not run.) `cargo test -p` privacy preview tests pass.
- T2: `parseScanResult` returns `{findings, nerPartial}`; warning renders only when true. `make check`
  and `make test-unit` pass.
- T3: docs no longer say Test text returns 502 on model failure; troubleshooting row updated.
- Final: `make check`, `make test-unit`, privacy Rust tests.
