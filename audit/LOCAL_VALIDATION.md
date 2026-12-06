# Local Validation Record

## Status, scope, and evidence boundary

**Status: BLOCKED / NOT EXECUTED (0 tests).** This record covers an audit-only assessment of existing tests on branch `audit/reverse-engineering-2026-12-06` at HEAD `1f3117cd4102fa576654301a7d7f7b207361492b`. No tests can be run through the assessed existing repository Vitest setup under the current constraints. No validation test, test suite, compilation, build, install, server, browser, or provider/network action was executed. No repository source, test, configuration, or dependency file was changed.

Evidence labels are **V** = direct source read, **VI** = inventory or retained-result inspection, and **U** = unresolved because no fresh runtime evidence was obtained. Static candidate classification is not runtime proof.

## Safety gate

A Category A candidate had to have deterministic local assertions over in-memory values and a statically inspected import closure with no filesystem, network, environment/home-directory, database, credential, OAuth, authentication, persistence, server, browser, install, or runtime-download side effect (**V**). Execution additionally required a repository-local, already-installed runner and dependencies; downloading, installing, borrowing a foreign installation, or permitting cache writes outside the audit scope was prohibited.

That execution prerequisite was not met, so the safety gate blocked all candidate execution (**U**).

## Runner, dependency, and configuration evidence

- No `node_modules` directory was present at the repository root, under `tests/`, or under `cli/` (**VI**).
- No lockfile is committed, so a reproducible installed dependency tree is unavailable (**VI/U**).
- `vitest/config` and key candidate-import dependencies were not resolvable from this checkout, and `command -v vitest` found no executable (**VI**).
- A Vitest installation found in an unrelated sibling checkout was disqualified: it is a foreign install and using it could create cache writes outside the permitted audit scope (**VI/U**).
- No alternate global runner or installation was available or used (**VI**).
- `tests/package.json` declares the independent ESM test package and Vitest development dependency (**V**).
- `tests/vitest.config.js` selects the Node environment, includes `**/*.test.js`, excludes dependency/worktree/build directories, and defines `open-sse` and `@/` aliases. It defines no `setupFiles`, `globalSetup`, or test lifecycle hooks (**V**).
- The root `package.json` does not declare Vitest or a root test script (**V**).

These facts establish an execution blocker, not a successful runtime safety proof.

## Category A: safe by static inspection only

Explore expanded Category A to the following files. Counts below are source declaration counts, not a single count of concretely generated runtime cases. Parameterized declarations and assertions generated inside loops prevent a reliable aggregate concrete-case total without execution or further derivation.

| Candidate file | Source declaration evidence | Static classification | Result | Duration |
|---|---:|---|---|---|
| `tests/unit/rtk.test.js` | 73 `it` declarations | Pure in-memory RTK helper/filter closure (**V**) | **NOT EXECUTED** (**U**) | N/A |
| `tests/unit/rtkKiro.test.js` | 7 `it` declarations | Pure in-memory RTK/Kiro transformation closure (**V**) | **NOT EXECUTED** (**U**) | N/A |
| `tests/unit/rtkFindWindows.test.js` | 5 `it` declarations | Pure in-memory RTK find/filter closure (**V**) | **NOT EXECUTED** (**U**) | N/A |
| `tests/unit/rtk-git-status-padded-numbered.test.js` | 4 `it` declarations | Pure in-memory RTK autodetect/git-status closure (**V**) | **NOT EXECUTED** (**U**) | N/A |
| `tests/unit/tool-deduper.test.js` | 11 `it` declarations | Pure in-memory tool-deduplication helper closure (**V**) | **NOT EXECUTED** (**U**) | N/A |
| `tests/unit/gemini-schema-array-items-predicate.test.js` | 4 `it` declarations | Pure schema/JSON/capability-helper closure (**V**) | **NOT EXECUTED** (**U**) | N/A |
| `tests/translator/thinking-unified.test.js` | 58 `it` plus 3 `it.each` declarations | Pure in-memory thinking/schema helper closure (**V**); total generated parameter cases not fully derived | **NOT EXECUTED** (**U**) | N/A |
| `tests/translator/bugs-3905-deepseek-tool-type.test.js` | 3 `it` declarations | Pure in-memory schema/translation-helper closure (**V**) | **NOT EXECUTED** (**U**) | N/A |
| `tests/translator/golden-url-header.test.js` | 2 looped test declarations over approximately 75 providers | Static provider URL/header data checks (**V**); exact generated assertion count not derived | **NOT EXECUTED** (**U**) | N/A |

The previously recorded `tests/unit/buildOutputFilter.test.js` candidate is omitted because the completed Explore evidence did not establish its closure. Every Category A entry was blocked only by the absent local runner/dependencies; none was executed.

## Excluded or unsafe categories

- **Translator `registerAll` bridge class:** not safe for this local gate. Its transitive chain reaches `thoughtSignatureStore` → `kvStore` → DB `driver` → `paths` → `dataDir`, which can touch the `~/.9router` database or create/write directories (**V**). Broad translator registration therefore cannot be treated as a pure bridge test.
- **Real and end-to-end tests:** excluded because they can require network, provider, or server activity (**V/U**).
- **Database, migration, filesystem, and home-state tests:** excluded because they intentionally read or mutate persistence/filesystem state (**V**).
- **Authentication/SAML tests:** excluded because their closures require an external dependency and database behavior (**V/U**).
- **Key-access tests:** excluded because the import graph is heavy and its safety was not verified (**U**).
- **Security and OAuth tests:** excluded from this narrow gate because they cross sensitive authentication, credential, persistence, or external-flow boundaries (**V/U**).

## Retained baseline evidence (not a fresh run)

`tests/__baseline__/baseline-results.json` is pre-existing retained evidence. It reports 209 suites and 674 tests: 628 passed, 26 failed, and 20 pending (**VI**). Those figures were not produced by this validation attempt.

`tests/__baseline__/known-fails.txt` catalogues OAuth/Cursor auto-import, translator normalization, security, combo, live MiMo, and suite-load gaps (**VI**). The Category A filenames above are not identified in that catalogue (**VI**), but absence from a historical known-failure list is not current pass evidence. All selected results remain **NOT EXECUTED**, duration **N/A** (**U**).

## Blocked command probe and constraint incidents

The exact historical runner-availability command was:

```bash
npm exec --no -- vitest --version
```

It executed no test. The package was missing and the command was canceled; this was not a permission denial. No package was downloaded or installed, and there was no retry or workaround. npm reported that it may have written its standard diagnostic log outside the repository. This is a potential/likely package-manager side effect: no log or npm-configuration contents were opened or displayed.

The actual out-of-scope write occurred during Explore: it created `/tmp/closure.sh` outside `audit/`, violating the no-writes-outside-audit constraint. Explore immediately stopped writing and switched to read-only inline analysis; there was no workaround, and the repository remained unchanged by that incident. Cleanup of the helper was not attempted because removal would have been another out-of-scope/destructive write. The helper was not used to run tests or validation.

Explore also checked only the presence/status—not values—of a small set of environment variables and whether an `.env` file existed. This exceeded the user's stated no-env/`.env`-reads boundary even though no variable values or file contents were read. The affected inspection stopped and was not repeated.

No credential, private database, or home-directory contents were accessed. No observed command output exposed secret values. No further npm command or test command was used.

## Validation accounting

### RUN

- Static source/configuration/import-closure and retained-inventory inspection only (**V/VI**).
- The historical `npm exec --no -- vitest --version` availability probe reached the missing-package blocker and ran zero tests (**U**).

### Compiled

- Nothing. No compile, build, syntax-compilation, or type-check command ran.

### NOT TESTED

- Every Category A candidate: **BLOCKED / NOT EXECUTED**, duration **N/A** (**U**).
- Every excluded category and all broader compatibility behavior (**U**).
- No runtime evidence was obtained, no finding or disposition changed, and the static/runtime distinction and 100% parity gate remain unchanged (**U**).
