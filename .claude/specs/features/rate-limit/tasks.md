# Rate Limit — Tasks

**Spec:** `./spec.md` · **Design:** `./design.md`
**Status:** Done
**Branch:** `feat/rate-limit` (already created from `develop`)

> **Project rule:** no commits, pushes or PRs by the implementer (`commit-validation.md`). Every
> task leaves its changes uncommitted on `feat/rate-limit`; the user tests manually and commits at
> the end, gateway first and then the monorepo submodule pointer (`submodule-commits.md`).
>
> **Parallelism:** `[P]` tasks touch disjoint files and may be written in parallel, but `cargo`
> and `git` run from one place only (shared `target/` and working tree).

---

## Execution Plan

```
Phase 1 — Domain (sequential)
  T1 → T2 → T3

Phase 2 — Stores (parallel after T3)
  T3 ─┬→ T4 [P]  memory store + deny cache   (mem_db)
      ├→ T5 [P]  Redis store + Lua           (kv_db)
      └→ T6 [P]  Postgres store + SQL        (postgres_kv, diesel_postgres)

Phase 3 — Gateway wiring (sequential)
  T4,T5,T6 → T7 → T8 → T9

Phase 4 — Delivery
  T9 → T10 [P] CI job
  T9 → T11 [P] docs, pt-BR, OpenAPI/OpenRPC, ROADMAP/CONCERNS
  T10,T11 → T12 final gate + performance + hand-off summary
```

| Task | What | Requirements | Depends on | Group |
|---|---|---|---|---|
| T1 | Config DTOs + `Route`/`Service`/`ApiConfig` fields | RL-01..03 | — | — |
| T2 | GCRA, locks, clamp, subject, tag, key, port, use cases, error codes | RL-05..12, RL-16, RL-26 | T1 | — |
| T3 | `http_tools`: key derivation, 429/503, header constants | RL-12, RL-24 | T2 | — |
| T4 | Memory store + local deny cache | RL-20, RL-21 | T3 | P |
| T5 | Redis store + Lua script + live tests | RL-17, RL-18 | T3 | P |
| T6 | Postgres migration, function, store, pool, sweeper + live tests | RL-17, RL-19 | T3 | P |
| T7 | `ports/api/src/rate_limit/*`: boot, resilience, breaker, IP, subject, MCP proof, headers, metrics | RL-04, RL-05, RL-10..14, RL-22..27 | T4, T5, T6 | — |
| T8 | Router steps, `mod.rs`, MCP loopback, access log, app state, HTTP integration tests | RL-04, RL-13..15, RL-24, RL-25, RL-27 | T7 | — |
| T9 | Example configs + `config_handler` tests | RL-29 | T8 | — |
| T10 | CI job `rate-limit-integration` | RL-17 | T9 | P |
| T11 | Docs, pt-BR, OpenAPI/OpenRPC, webapp schema, ROADMAP/CONCERNS | RL-30 | T9 | P |
| T12 | Full gate, live tests, performance test, hand-off summary | Success criteria | all | — |

Gate per task: `cargo fmt --all -- --check` plus build and tests of the touched crates in the
three build modes (`full` default, `--no-default-features --features postgres-only`,
`--no-default-features --features standalone`). T12 runs the full project gate.

---

## Task Breakdown

### T1: Configuration DTOs and fields

**What:** Newtypes, `RateLimitPolicy`, `RouteRateLimit`, mode enums, `GlobalRateLimits`,
`RateLimitSettings` (flat `[api.rateLimit]` via `try_from`); `rate_limit` on `Route` and
`Service`; `rateLimit` on `ServiceIntermediate`; `rate_limit` on `ApiConfig`.
**Where:** `core/src/domain/dtos/rate_limit/{request_count,period_secs,burst_size,ipv6_prefix_length,backend_timeout,rate_limit_key_prefix,rate_limit_policy,route_rate_limit,rate_limit_mode,rate_limit_failure_mode,rate_limit_headers_mode,global_rate_limits,rate_limit_settings,mod}.rs`,
`core/src/domain/dtos/{mod,route,service}.rs`, `ports/api/src/models/api_config.rs`, every literal
`Route { .. }` / `Service { .. }` constructor in the workspace.
**Reuses:** `core/src/domain/dtos/route_retry_policy.rs` pattern. **Plan:** §4.1–4.5, §7.1.
**Done when:**
- [ ] Every field and range of the policy and `[api.rateLimit]` (design.md) parses and validates with field-named errors.
- [ ] `"unlimited"` accepted only on routes; `max` with `shadow` refused; unknown fields refused.
- [ ] `perClientIp` is a policy subject to `max`.
- [ ] All three build modes compile.
**Tests:** parsing and validation; `api_config.rs` test mirroring
`route_retry_policy_parses_from_the_service_path_table` and `invalid_route_retry_policy_fails_config_load`.

### T2: Domain logic, port, use cases, error codes

**What:** `LimitScope`, `ApplicableLimit(s)`, `PolicyClamp`, `GcraParameters`, `GcraStep`,
`RateLimitSubject`, `SubjectHashingKey`, `SubjectTag`, `RouteFingerprint`, `RateLimitKey`,
`LockRequest`, `ConsumeRequest`, `LockOutcome`, `ConsumeOutcome`, `RateLimitVerdict`; port
`RateLimitStore`; use cases `resolve_applicable_limits`, `build_consume_request`,
`decide_rate_limit_verdict`, `list_policy_clamps`; `MYC00046`, `MYC00047` (doc comment, `as_str`,
`as_doc`).
**Where:** `core/src/domain/dtos/rate_limit/*`, `core/src/domain/entities/{mod,rate_limit_store}.rs`,
`core/src/use_cases/gateway/rate_limit/*`, `core/src/domain/dtos/native_error_codes.rs`.
**Plan:** §4.6–4.11.
**Done when:**
- [ ] Lock resolution of D3 implemented, including the issue example and the
      five-routes example.
- [ ] GCRA in integer microseconds, `T` rounded up.
- [ ] Keys never contain email, IP or `accId`; all keys of a decision share `{tag}`.
- [ ] Write rule of D4 documented on the trait.
- [ ] `git grep "MYC0004[6-9]" origin/develop` checked before T12.
**Tests:** unit (GCRA, locks and ceiling, subject/tag/key, use cases with `mockall`).

### T3: `lib/http_tools`

**What:** `KeyDerivationPurpose::RateLimitSubject` + `hmac_label`;
`derive_rate_limit_subject_key`; `RateLimitRejection` (`from_micros`: `max(1, ceil)`);
`GatewayError::{TooManyRequests, ServiceUnavailable}`; optional `code` in `HttpJsonResponse`;
header constants.
**Where:** `lib/http_tools/src/models/{key_derivation_purpose,rate_limit_rejection,mod}.rs`,
`lib/http_tools/src/functions/{derive_rate_limit_subject_key,mod}.rs`,
`lib/http_tools/src/responses.rs`, `lib/http_tools/src/settings.rs`.
**Plan:** §5.
**Done when:**
- [ ] Existing error bodies serialize exactly as before (no `code` key).
- [ ] 429 carries `Retry-After` ≥ 1 and the quota headers; 503 carries `MYC00047`.
**Tests:** unit (key derivation, error responses).

### T4: Memory store and deny cache [P]

**What:** `MonotonicMicros`, `SubjectLockStripes`, `MemoryRateLimitStore` (implements the port,
uses `GcraParameters::evaluate`), `LocalDenyCache`; `moka` promoted to a workspace dependency
(`sync` feature in `mem_db`, `future` kept in `moka_cache`).
**Where:** `adapters/mem_db/src/rate_limit/*`, `adapters/mem_db/Cargo.toml`,
`adapters/moka_cache/Cargo.toml`, root `Cargo.toml`.
**Plan:** §6.3, §3.
**Done when:**
- [ ] Write rule holds for two locks and for shadow locks.
- [ ] 64 concurrent tasks on one subject ⇒ exactly `burst` allowed.
- [ ] Capacities bounded (1 000 000 states, 100 000 denials).
**Tests:** unit (memory store, deny cache).

### T5: Redis store [P]

**What:** `redis` workspace feature `connection-manager`; `build_rate_limit_connection`;
`gcra_consume.lua`; `RedisRateLimitStore`.
**Where:** root `Cargo.toml`, `adapters/kv_db/src/scripts/gcra_consume.lua`,
`adapters/kv_db/src/repositories/{rate_limit_consume,build_rate_limit_connection,mod}.rs`.
**Plan:** §6.1, §3.
**Done when:**
- [ ] One `invoke_async` per decision; Redis `TIME` used; TTL set on written keys.
- [ ] Errors mapped without the key in the message.
- [ ] `cargo audit` clean (new transitive `backon`).
**Tests:** live, with `MYC_TEST_REDIS_URL` (concurrency across two stores, two-lock
atomicity, denial does not consume, `SCRIPT FLUSH`, TTL, `CLIENT KILL` reconnect, parity).

### T6: Postgres store [P]

**What:** migration `20261210_01_rate_limit_state.sql` (table, index, `rate_limit_consume`,
GRANTs) folded into `up.sql`; `diesel::table!`; dedicated pool with `statement_timeout`;
`PostgresRateLimitStore` on `spawn_blocking`; `spawn_rate_limit_sweeper`.
**Where:** `adapters/diesel_postgres/sql/migrations/20261210_01_rate_limit_state.sql`,
`adapters/diesel_postgres/sql/up.sql`, `adapters/postgres_kv/src/{schema,rate_limit_pool,rate_limit_sweeper,lib}.rs`,
`adapters/postgres_kv/src/repositories/{rate_limit_consume,mod}.rs`.
**Plan:** §6.2.
**Done when:**
- [ ] House-style header, "MUST BE APPLIED AS THE TABLE OWNER", idempotent; same DDL in both
      files (`CONVENTIONS.md` "two files, one commit").
- [ ] Rows locked in key order; one statement per decision.
**Tests:** live, with `MYC_TEST_DATABASE_URL` (concurrency, two-lock atomicity, `UNLOGGED`
check, app role can execute, sweeper, `statement_timeout`, parity).

### T7: Gateway rate limit module

**What:** everything under `ports/api/src/rate_limit/`: `prepare_rate_limiter`,
`build_rate_limit_store`, `resilient_rate_limit_store`, `circuit_breaker`, `rate_limiter`,
`rate_limit_gate`, `resolve_rate_limit_client_ip`, `mask_client_ip`, `mcp_loopback_proof`,
`resolve_rate_limit_subject`, `format_rate_limit_headers`, `rate_limit_metrics`,
`record_rate_limit_decision`, `rate_limit_log_field`, `warn_policy_clamps`; `subtle` added to
`ports/api/Cargo.toml`; store inputs exposed from `initialize_modules/{full,postgres_only,standalone}.rs`.
**Plan:** §7.2–7.8, §7.10, §7.11.
**Done when:**
- [ ] With no limit configured nothing is built (no connection, pool, sweeper or instruments).
- [ ] Breaker, timeout, fallback and closed mode behave as described in design.md.
- [ ] Headers follow design.md (only `a` on `RateLimit` until draft-12 §4 is re-read).
- [ ] No identity in metrics, spans or logs.
**Tests:** unit (breaker, resilient store, IP mask, client IP, subject, headers,
`prepare_rate_limiter` disabled path).

### T8: Router, MCP, access log, app state

**What:** `router/enforce_client_ip_rate_limit.rs`, `router/enforce_rate_limit.rs`,
`router/attach_rate_limit_headers.rs`; `router/mod.rs` (three calls, two `web::Data` params,
module doc); `mcp/handlers/call_tool.rs` (client IP + proof headers); `log_served_request.rs`
(`rate_limit=` field); `GatewayAppState` / `build_gateway_app.rs` / boot (call
`prepare_rate_limiter` where `prepare_profile_signing` runs).
**Plan:** §7.8, §7.9, §7.11.
**Done when:**
- [ ] Pipeline order matches design §1.1.
- [ ] Internal MCP headers never reach downstream or the client.
**Tests:** HTTP (429 flow, retries count once, spoofed XFF, 401 vs `perClientIp`, shadow,
open/closed, MCP headers stripped, downstream `RateLimit` preserved, no-config regression).

### T9: Example configs

**What:** commented `[api.rateLimit]` block and service/route examples in the three
`settings/config.*.example.toml`, each naming where counts live in that mode; `config_handler.rs`
tests parsing each example with the block uncommented (`uncomment_from`).
**Plan:** §8.
**Done when:**
- [ ] Each example parses commented and uncommented in its own feature.
**Tests:** config loading of every example and invalid `rateLimit` entries.

### T10: CI job [P]

**What:** job `rate-limit-integration` with `redis:6.2-alpine` and `postgres:12` services, apply
`up.sql`, run the live tests with `MYC_TEST_REDIS_URL` / `MYC_TEST_DATABASE_URL`.
**Where:** `.github/workflows/ci.yml`. **Plan:** §11.7.
**Done when:**
- [ ] Workflow YAML valid; existing jobs untouched.

### T11: Documentation and generated artifacts [P]

**What:** `docs/book/src/34-rate-limiting.md`, `SUMMARY.md`, chapters 04, 06, 13, 17, 23, 24, 25,
26; `docs/book/po/pt-BR.po` (mdbook xgettext + msgmerge + translate); OpenAPI/OpenRPC regenerated;
webapp `mycelium-schema.d.ts` regenerated (separate change in the webapp submodule); ROADMAP M4
and CONCERNS #22 updated.
**Plan:** §9, §7.12.
**Done when:**
- [ ] `mdbook build docs/book` succeeds; pt-BR has no untranslated new entries.
- [ ] Webapp `yarn build` and `yarn lint` pass if the schema changed.

### T12: Final gate and hand-off

**What:** full gate (`.claude/rules/gate-checks.md` plus the postgres-only and standalone builds
and tests, `cargo audit`); live tests against local Redis and Postgres; performance test
(`--ignored`); final check against the spec's success criteria.
**Plan:** §12, §11.6, §13.
**Done when:**
- [ ] Every command in `.claude/rules/gate-checks.md` passes.
- [ ] p50/p99/p999 recorded (target p99 < 1 ms with Redis on the same network).
- [ ] Hand-off summary written for the user: changes per task, gate output, performance numbers,
      anything not verified. **No commit, push or PR.**
