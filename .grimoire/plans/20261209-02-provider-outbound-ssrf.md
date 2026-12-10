<!-- plan
status: completed
phase: 1 of 1
-->
# Plan: P3 Provider Outbound Transport and SSRF Enforcement

_All 4 open approval gates were approved by the user (`gas jalan`); T1–T3 are complete, verified, and independently APPROVED._

**Goal:** Implement the real outbound provider HTTP(S) transport layer with unified save/use SSRF validation, resolver-to-connect IP pinning, explicit per-hop redirect validation, DNS-rebinding resistance, and deterministic local transport fixtures without external network probes.
**Branch:** feat/initial-skeleton
**Approach:** Build a pinned outbound client in `apps/server/src/outbound.rs` reusing `security.rs` (`is_non_public_ip`, `Resolver`, `MAX_REDIRECTS`) and locked `hyper` (`1.13.1`) / `hyper-util` (`0.1.21`) / `http-body-util` (`0.1.5`) (plus `tokio-rustls`/`rustls`/`webpki-roots` if HTTPS TLS is approved in Gate #1). Unify URL validation across `db.rs` save paths (`providerNodes`, `proxyPools`) and `api.rs` use paths (`/api/provider-nodes/validate`, `/api/providers/validate`) so every DNS lookup feeds directly into `TcpStream::connect` on the validated `SocketAddr` (`peer_addr` verified).
**Previous phase:** `.grimoire/plans/20261209-01-durable-persistence-and-keys.md` (committed at `b9edb4d`)
**Next phase:** `.grimoire/plans/20261210-01-provider-execution-streaming-metering.md`
**Created:** 2026-12-09 (WIB)
**Updated:** 2026-12-09 (WIB)

## Open approval gates before execution

1. **HTTPS TLS crate & `Cargo.lock` resolution (T0.3):** `Cargo.lock` already locks `hyper 1.13.1`, `hyper-util 0.1.21`, `http 1.6.0`, and `http-body-util 0.1.5`, which handle HTTP/1.1 pinned TCP transport with zero new crates, **but `Cargo.lock` has no TLS client crates (`tokio-rustls` / `rustls` / `webpki-roots`)**. Confirm whether to:
   - *(Recommended)* Enable `hyper` `"client"` + `"http1"` and add `tokio-rustls`, `rustls`, and `webpki-roots` (updating `Cargo.lock`) for full pinned HTTPS transport with SNI/cert verification; or
   - Defer TLS crates and implement pinned HTTP/1.1 + trait boundary (`TlsConnector`) first.
2. **Redirect policy details (T0.7 §6 #2):** Confirm explicit per-hop redirect re-validation up to `MAX_REDIRECTS = 5` (recommended: re-validate every hop with the same save/use SSRF guard and strip sensitive headers such as `authorization`, `cookie`, `x-api-key` on cross-origin redirects) vs rejecting all 3xx redirects.
3. **Legacy stored URLs & internal allow-list (T0.7 §6 #3–4):** Confirm fail-closed behavior at `use` time for any pre-existing `providerNodes`/`proxyPools` rows containing now-forbidden URLs (recommended: reject at `use` without silently deleting rows), and confirm no internal/self-hosted allow-list is enabled by default.
4. **Local-only probe & test boundary (T0.7 §5):** Confirm all dynamic transport/redirect/rebinding tests run strictly against deterministic local mock connectors and `#[cfg(test)]` loopback listeners—zero third-party or live internal-network probes.

## Out of scope

- Real LLM provider chat execution, protocol translation, SSE streaming/cancellation, and usage metering (P4).
- Historical 176-route compatibility corpus and cutover readiness review (P5).

## Tasks

### [x] T1. Resolver-to-connect SSRF policy & pinned outbound HTTP(S) client

- Waits on: approval gates #1, #2
- Files: `apps/server/Cargo.toml`, `Cargo.lock` (only if TLS/hyper client features approved), `apps/server/src/security.rs`, `apps/server/src/outbound.rs` (new), `apps/server/src/lib.rs`
- Interface:
  - Harden `security.rs` URL parsing/IP checks: reject URL `username`/`password` userinfo, reject non-`http`/`https` schemes, ensure IPv4 obfuscations (`0177.0.0.1`, integer/hex forms parsed by `url::Url`) and IPv4-mapped/compatible IPv6 fail closed via `is_non_public_ip`.
  - `DnsResolver` async/deterministic trait (`SystemDnsResolver` via `tokio::net::lookup_host`; `StaticDnsResolver` and `SequenceDnsResolver` for unit/rebinding tests).
  - `validate_and_resolve(url, resolver) -> Result<PinnedTarget, OutboundError>`: validates URL, resolves once, requires non-empty IP list where **every** IP is public (mixed public+internal fails closed), binds validated `(SocketAddr, hostname)` pairs.
  - `OutboundClient` (`hyper` client with auto-redirect disabled): connects `TcpStream::connect(pinned_addr)` directly to validated `SocketAddr`, verifies `stream.peer_addr()` matches `pinned_addr` (eliminating resolve-to-connect TOCTOU / DNS rebinding), sets `Host` + TLS SNI to original validated hostname, enforces connect/response timeouts and bounded body reads, and implements explicit per-hop redirect loop (`<= MAX_REDIRECTS`) re-calling `validate_and_resolve` and stripping credentials on cross-origin hops.
- Test:
  - IPv4, IPv6, compressed/mapped IPv6, encoded hosts, userinfo URLs, unresolved/empty DNS, and mixed public+internal DNS answers fail closed.
  - DNS-rebinding test (`SequenceDnsResolver` flips to `127.0.0.1` after validation) proves connect uses only the pinned validated IP without re-resolving.
  - Redirect tests: public -> internal rejected, >5 hops rejected, relative `Location` rejected, cross-origin redirect strips auth headers, valid public -> public succeeds.
- Verify: `cargo fmt --check && cargo test -p server outbound --offline --locked && cargo test -p server security --offline --locked`

### [x] T2. Unified save- & use-boundary enforcement in `db.rs` and `api.rs`

- Waits on: T1, approval gate #3
- Files: `apps/server/src/db.rs`, `apps/server/src/api.rs`
- Interface:
  - Enforce shared URL validation at DB save boundaries (`upsert_provider_node`, `upsert_proxy_pool`, and configurable base/validation URLs on `providerConnections`) before persistence.
  - Add authenticated + CSRF-protected production routes: `GET`/`POST /api/provider-nodes`, `POST /api/provider-nodes/validate`, and `POST /api/providers/validate` (covering both stored node IDs and user-supplied validation URLs through the exact same `OutboundClient::request` use boundary).
  - Pre-existing rows containing forbidden URLs fail closed at `use` time (`400 Bad Request`) without mutating stored rows or issuing any outbound connection.
- Test:
  - Save rejection for loopback/private/link-local/metadata/ULA/encoded/relative URLs on node creation and proxy pool save.
  - Use rejection on `/api/provider-nodes/validate` and all `/api/providers/validate` branches (both node-backed and direct-URL branches), including legacy forbidden-URL rows.
  - Auth & CSRF precedence (anonymous/missing-CSRF/invalid-origin denied before URL validation or outbound call).
- Verify: `cargo fmt --check && cargo test -p server db --offline --locked && cargo test -p server api --offline --locked`

### [x] T3. Deterministic local transport fixtures & regression verification

- Waits on: T2, approval gate #4
- Files: `apps/server/src/outbound.rs`, `apps/server/tests/ssrf_transport.rs` (new)
- Interface:
  - `#[cfg(test)]`-gated test-only connector override (`allow_loopback_in_test_only` or trait-injected loopback `TcpListener` server) so tests execute real HTTP wire connections, redirects, timeouts, and header stripping against an ephemeral local listener while release builds can never bypass `is_non_public_ip`.
  - Confirm `default` and `e2e-fixture` workspace builds, `npm run check && npm run build`, and existing E2E suites pass with zero external network traffic.
- Test:
  - Real local wire tests over pinned `TcpStream`: 200 positive control, 302 -> `127.0.0.1` rejected before second connect, 302 -> valid second public fixture succeeds with auth headers stripped, >5 redirects rejected, oversized response/timeout fails closed, and zero third-party requests.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked && npm --prefix frontend/web run check && npm --prefix frontend/web run build`

## Review focus

- Zero second DNS lookup between URL validation and `TcpStream::connect` (`peer_addr` verified against pinned `SocketAddr`).
- Save and use boundaries share one validator with zero silent exceptions across all configurable URL fields/branches.
- Test-only loopback fixture allowance is strictly `#[cfg(test)]` and unreachable in release binaries.
- Redirects cannot smuggle internal targets, relative paths, loops, or credentials across origins.
- No live external or internal network probes in any test or runtime path.
