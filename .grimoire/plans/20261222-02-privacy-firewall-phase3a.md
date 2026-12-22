# Plan: Privacy firewall phase 3a — key-shape heuristic, custom rules, test text

- Status: in progress
- Branch: feat/privacy-firewall-phase2 (user keeps one branch)
- Size: Large (6 tasks). Phase 3b (Betterleaks catalog, tokenRatio/tiktoken, FilterExpr,
  1,766-case suite, 100 KB bench) is a separate plan after this one.
- Design doc: docs/privacy-firewall.md (Detection :185-264, Roadmap :420)

## Decisions (grill 2026-12-22)
- Split phase 3: 3a = heuristic + custom rules + test text; 3b = catalog.
- New category `secret` for heuristic, custom rules (and the catalog later). `credential` stays
  only for credentials known to Routrix (gateway keys, provider secrets). Placeholder for both: SECRET.
  Recommended preset: `secret = redact`. Install default stays `log_only` everywhere.
- Heuristic follows the `secret` action but never blocks: `block` is capped to `redact` for
  `heuristic-key-shape` hits. Custom rules follow their category action fully.
- Custom rules + Test text live in the Settings privacy card for now (Privacy page is phase 4).

## Heuristic redesign
The doc regex misses the real cases (`wz-ut-…`, `sk-ont-…` have no env marker in its list). New shape:
vendor prefix, 0–2 short segments, separator, long random value:
`\b[A-Za-z]{2,8}(?:[-_][A-Za-z0-9]{1,10}){0,2}[-_]([A-Za-z0-9]{20,})\b`
Value filters (all required): length >= 20; letters and digits mixed (or hex >= 24); Shannon entropy
>= 3.0 bits/char; not made only of dictionary-like words (snake/kebab identifiers); not a UUID,
git SHA without prefix, or a path/URL segment. Prefixes known to Routrix credentials are left to
`known.rs` (dedupe keeps the credential hit).

## Tasks

### T1: `secret` category + per-policy rule set plumbing (backend)
- CODER: native
- Files: features/privacy/types.rs, policy.rs, mod.rs, guard.rs, pii.rs (or a new rules.rs),
  frontend privacy-pure.ts (PRIVACY_CATEGORIES + preset), tests.
- Change: add `Category::Secret` ("secret", placeholder SECRET). Recommended preset gets `secret: redact`.
  Replace the process-wide fixed detector use with a `RuleSet` built per policy (built-in PII +
  heuristic slot + custom rules), cached with the policy in `PrivacyCache`; pass it to scan_all,
  guard rescan and mask_text so the guard always rescans with the same set. Dedupe overlapping
  findings in the report (one finding per merged span, longest/most specific wins:
  credential > custom > heuristic > PII).
- Acceptance: existing privacy tests unchanged and green; new tests: secret category parses,
  preset contains it, guard rescan uses the same rule set, overlapping hits counted once.

### T2: Key-shape heuristic detector
- CODER: native
- Files: features/privacy/heuristic.rs (new), mod.rs/rules wiring, heuristic tests.
- Change: rule id `heuristic-key-shape`, category secret, regex + filters above; action cap
  block→redact for this rule.
- Acceptance: catches fake `sk-ont-<48 hex>`, `wz-ut-<32 alnum>`, `sk-proj-<40>`, `ghp_<36>`,
  `xyz_live_<24>`; ignores `get_live_status_handler`, UUIDs, bare 40-hex SHA, `node_modules/...`
  paths, CSS classes, long snake_case/kebab identifiers, base64 data URIs in a sample, URL slugs.
  With `secret: block`, a heuristic hit is redacted, not blocked. 1 MB scan perf test still passes.

### T3: Custom rules in the policy (backend)
- CODER: native
- Files: features/privacy/policy.rs, custom_rules.rs (new), shared/http/state.rs, settings repo
  validation hook, api_tests/privacy_policy_tests.rs.
- Change: `privacyFirewall.customRules: [{id, keywords[], regex, category, enabled}]`.
  Validation on PATCH: id slug unique, max 50 rules, 1–20 keywords (each >= 3 chars), regex
  compiles with a size limit (ASCII mode), category valid; error names the rule id. Round trip in
  to_value. Aho-Corasick keyword prefilter, regex only on keyword hit. Loading stored settings:
  an invalid rule is skipped with a console warning (no value text); the rest of the policy stays
  enforced (no fallback of the whole policy to default).
- Acceptance: PATCH accepts valid, rejects each invalid case with 400 + rule id; GET returns rules;
  a custom rule hit redacts/blocks per category; a corrupt stored rule does not disable the policy.

### T4: Test text endpoint
- CODER: native
- Files: features/privacy/handlers.rs (new) or settings handlers, routes.rs, api.rs, api tests.
- Change: `POST /api/privacy/scan {text, rules?}` (auth + CSRF, max 64 KB) runs the current
  policy rule set (or the unsaved custom rules sent in `rules`, validated the same way) and returns
  `[{category, ruleId, start, end, action}]` plus counts. No values are logged or stored.
- Acceptance: tests for auth, CSRF, size limit, unsaved-rule preview, invalid rule 400,
  nothing written to requestDetails/console with the text.

### T5: Settings card UI — secret category, custom rules, test text
- CODER: native
- Files: features/settings/ui/PrivacyFirewallCard.svelte (+ a child component if it grows past
  ~400 lines), logic/privacy-pure.ts, services/settings-api.ts, tests/feature-logic.test.ts,
  tests/privacy-firewall-ui.spec.ts.
- Change: secret row in the category table; Custom rules section (list, add/edit/delete,
  enable toggle, client-side checks mirroring T3, server error shown per rule); Test text box that
  calls T4 and highlights findings by category. Follows DESIGN.md.
- Acceptance: unit tests for rule form validation and patch building; Playwright: add rule,
  test text highlights it, save, reload shows it; `npm run check` 0 errors.

### T6: Docs
- CODER: native
- Files: docs/privacy-firewall.md, .grimoire/progress.md.
- Change: secret category, heuristic redesign + cap, custom rules schema, scan endpoint,
  3a/3b split in the roadmap.
- Acceptance: doc matches shipped behavior.

## Verification (after T6)
`make test-rust`, `npm run test:unit`, `npm run check`, `npm run build`, privacy Playwright spec.
Manual: `sk-ont-…` and `wz-ut-…` fake keys get `<RTX_SECRET_n>` with the Recommended preset.
