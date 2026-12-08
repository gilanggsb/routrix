# Reproducible dirty snapshot manifest

**Captured:** 2026-12-08 (WIB)
**Branch:** `feat/initial-skeleton`
**HEAD:** `29d707df362b173181091747898316844b2d8dc1`

## Inclusion and exclusion rules

Included: root `Cargo.toml` and `Cargo.lock`; `apps/server/Cargo.toml` and `apps/server/src/**`; frontend `package.json`, `package-lock.json`, `playwright.config.ts`, `vite.config.ts`, `tsconfig.json`, `src/**`, and `tests/**`.

Excluded: `.git/`; generated `target/`, `node_modules/`, `.svelte-kit/`, `build/`, and Playwright outputs; all `.env`/secret/credential material; immutable `audit/**`; and this closure evidence directory itself. No environment, secret, credential, token, or user data is included.

## Full dirty file inventory

```text
 M .grimoire/plans/20261206-01-mvp0-contract-plan.md
 M .grimoire/plans/decisions/T0.1-baseline-contract.md
 M .grimoire/plans/decisions/T0.11-mvp0-exit-gate.md
 M .grimoire/plans/decisions/T0.3-reproducibility-lockfile-policy.md
 M .grimoire/progress.md
 M Cargo.lock
 M apps/server/Cargo.toml
 M apps/server/src/main.rs
 M frontend/web/package.json
 M frontend/web/playwright.config.ts
?? .grimoire/evidence/20261208-mvp0-revised-scope/closure-report.md
?? .grimoire/evidence/20261208-mvp0-revised-scope/snapshot-manifest.md
?? .grimoire/plans/20261208-01-security-compatibility-foundation.md
?? apps/server/src/api.rs
?? apps/server/src/lib.rs
?? apps/server/src/security.rs
?? apps/server/src/storage.rs
?? frontend/web/src/routes/dashboard/chat/+page.svelte
?? frontend/web/tests/security-compatibility.spec.ts
```

## Included file SHA-256

```text
024ec56571f093db8f14406af7efb6a50ec198eaea0da2e50b96e9b25d53abbc  Cargo.toml
ef1b61907a25d8a45b6b9d9e6feff7a6d2fa4c24f2128d554c48831104359da3  Cargo.lock
b86440efd14a1ba832646fbc8f36688e13ce310945ccefad58959d506784421f  apps/server/Cargo.toml
e36b0293341fd385030e3cbcae4e230ba1bf7e6dffcd889ffe5b428ce3002f6c  apps/server/src/api.rs
b0810c5b852d4a6cfff9ee77607ad37a6e7f6f49c78be2a8f3ee1503affc5956  apps/server/src/lib.rs
95f6ff0ed4e54a4ad7b2a562299d920d44298816d1382d4369a4f3333dc15a12  apps/server/src/main.rs
67be6beb6a4a1db5c2260a07b564f1aaea65641bcfaed426b75567147c1eff47  apps/server/src/security.rs
18d34a4c79019b8bae47cb25dcf126b27dc6940d2240c7866c7c7d347b5dd732  apps/server/src/storage.rs
ebc9d5a8a3d948a946656857654c6afd5c56b524e4f49702b7894b9c91b5116d  frontend/web/package.json
eeac6f97d6806c4c250e1d34f7f5048c2421c989545467a446444586a1cc85cf  frontend/web/package-lock.json
f9ee69aa54d2b01d8dd1ce71631b8878f45ce6e42f0e741b455b818141a1ba86  frontend/web/playwright.config.ts
952051a94d6e213b07be9e61c9e19720575f1926aea655c5be62041e6322ddae  frontend/web/vite.config.ts
ab23669228f3ed5efaa68c0d49ea6464ab08c12afc9ec3aed25a70b995bd4168  frontend/web/tsconfig.json
11b8e69e89a31e87e25ec43c92ffcddd0cb794db757d6167ae31ee058f9ea425  frontend/web/src/app.css
05836746e38b5028adbcf960715fb37504746fb8644949aa2267552774eaa696  frontend/web/src/app.d.ts
260c0040233e5ba93fd9e64c8127a20c15ff4602053ba045ad64842f702f7547  frontend/web/src/app.html
87ca54dcb39a771ca5c3f762375cd56729c716bab534153f846365d9fdd0c5c5  frontend/web/src/routes/+layout.svelte
30eec0a0e67c08341a51c51fa019afb5f4815eec5a183501f2e39d5da1c4e67d  frontend/web/src/routes/+layout.ts
09fab037e12cd379ba5160b342fe77c8b96251ffd6141f914dfc2dfcb0c4a691  frontend/web/src/routes/+page.svelte
992a1b24766c692bfff65290e09e99ebbedaf278a3f21800b9c6f1cbba67e965  frontend/web/src/routes/dashboard/chat/+page.svelte
3a2e41e863421514558daae976807df8d6cd47b235ce6ba9d14cfefd01b2cece  frontend/web/tests/foundation.spec.ts
e129ba516976ab316779924a6cd1a53a050f59fc69efd95567411f1a52901ac0  frontend/web/tests/security-compatibility.spec.ts
```

## Aggregate hash method

The aggregate is SHA-256 of the exact UTF-8 bytes of the sorted manifest lines `SHA256  relative/path`, one line per included file, joined with LF and terminated by one LF. The aggregate is computed below from the same inclusion list.

```text
a15cd269fad5c771a759b5afb968d3c627ff0e60bbab2e6fd695dc8045881fa9  -
```

## Safe reproduction commands

```sh
git branch --show-current
git rev-parse HEAD
git status --short --untracked-files=all
shasum -a 256 <each included file in sorted path order>
LC_ALL=C sort -k2 <hash-lines> | shasum -a 256
```
