# Rate Limit — Design

**Spec:** `./spec.md` (decisions D1–D21, requirements RL-01..30)
**Status:** Implemented
**Created:** 2026-12-10

Guiding invariants: `core` stays pure (no I/O, no HTTP types); every backend sits behind one port;
with no limit configured, nothing is built and nothing changes (RL-04).

---

## 1. Architecture Overview

### 1.1 Router pipeline

```
route_request (ports/api/src/router/mod.rs)
 + 0. enforce_client_ip_rate_limit      perClientIp lock, before route match and auth   (D8)
   1. match_downstream_route_from_request
   2. check_source_reliability
   3. check_method_permission
   4. initialize_downstream_request      strips inbound x-mycelium-* headers
   5. prepare_body_idp_context
   6. check_security_group              → SecurityGroup + Option<UserInfo>
 + 7. enforce_rate_limit                 route + service locks                         (D3, D9)
   8. inject_downstream_secret
   9. buffer_request_body_for_retry
  10. stream_request_to_downstream       retries happen here — never counted
  11. build_the_gateway_response
 +12. attach_rate_limit_headers          RateLimit-Policy / RateLimit                  (D19)
```

### 1.2 Layers

```mermaid
graph TD
    subgraph core["core (pure)"]
        DTO["dtos/rate_limit/*<br/>policy, newtypes, locks, GCRA, subject, key, verdict"]
        PORT["entities/rate_limit_store.rs<br/>trait RateLimitStore"]
        UC["use_cases/gateway/rate_limit/*<br/>resolve locks, build request, decide verdict"]
    end
    subgraph adapters
        REDIS["kv_db: RedisRateLimitStore<br/>Lua + ConnectionManager (full)"]
        PG["postgres_kv: PostgresRateLimitStore<br/>UNLOGGED + plpgsql fn (postgres-only)"]
        MEM["mem_db: MemoryRateLimitStore + LocalDenyCache<br/>(standalone primary; fallback everywhere)"]
    end
    subgraph ports_api["ports/api"]
        RES["rate_limit/resilient_rate_limit_store.rs<br/>deny cache → breaker → timeout → fallback"]
        RL["rate_limit/rate_limiter.rs + RateLimitGate"]
        ROUTER["router/enforce_*.rs, attach_rate_limit_headers.rs"]
        MCP["mcp/handlers/call_tool.rs (loopback proof)"]
    end
    HT["lib/http_tools<br/>HKDF key, GatewayError 429/503, header names"]
    REDIS --> PORT
    PG --> PORT
    MEM --> PORT
    RES --> PORT
    RL --> UC
    UC --> PORT
    ROUTER --> RL
    ROUTER --> HT
```

### 1.3 One decision

```
subject (IP | email | accId) ──HMAC──► SubjectTag
route + service + globals ──resolve──► ApplicableLimits (0..2 locks, clamped by max)
tag + locks ──build──► ConsumeRequest
ResilientRateLimitStore.consume ──► ConsumeOutcome
decide ──► Allowed | Limited{retry_after} | ShadowLimited      (+ Unavailable in closed mode)
```

---

## 2. Code Reuse Analysis

| Component | Location | Use |
|---|---|---|
| Trusted client IP | `ports/api/src/client_context/resolve_trusted_client_ip.rs:19` | Public-route subject and `perClientIp` (RL-11). |
| HKDF derivation | `lib/http_tools/src/functions/derive_signing_seed.rs` | Same HKDF-SHA256 construction for the subject key, new label. |
| HMAC secrets at boot | `ports/api/src/profile_signing/prepare_profile_signing.rs` | Same `hmac_primary_version()` + `hmac_signing_keys()` with a 60 s budget. |
| Validated config DTO | `core/src/domain/dtos/route_retry_policy.rs` | `#[serde(try_from = "...Config")]` pattern for `RateLimitPolicy`. |
| Service config parsing | `ports/api/src/models/api_config.rs` (`ServiceIntermediate`) | Add `rateLimit`; route parsing comes from the DTO. |
| Existing 429 | `ports/api/src/rest/notifications/answer_quota_outcome.rs` | Shape of `Retry-After` + coded JSON body. |
| Header stripping | `ports/api/src/router/strip_inbound_mycelium_headers.rs` | Removes the MCP internal headers before downstream for free. |
| Response header forwarding | `ports/api/src/router/build_the_gateway_response.rs` | Uses `append_header`; we append the same way. |
| Redis client | `adapters/shared/src/models/config.rs` (`SharedClientImpl`) | Build the `ConnectionManager` from the existing `Client`. |
| Postgres KV adapter | `adapters/postgres_kv/src/{config.rs,schema.rs}` | Pool type, `schema.rs` placement, sweeper pattern. |
| moka per-entry expiry | `adapters/moka_cache/src/config.rs` (`PerKeyExpiry`) | Expiry for memory store and deny cache. |
| Live DB tests | `adapters/diesel_postgres/src/repositories/webhook/webhook_fetching.rs:439` | `MYC_TEST_DATABASE_URL`, `pool() -> Option`, `SERIALISE` mutex. |
| Config example tests | `ports/api/src/models/config_handler.rs` (`uncomment_from`) | Parse the three examples with the block uncommented. |
| Metrics | `global::meter(...)` as in `ports/api/src/middleware/fetch_and_inject_email_to_forward.rs` | New meter `mycelium.rate_limit`. |
| Access log | `ports/api/src/middleware/log_served_request.rs` (reads request extensions) | New `RateLimitLogField` extension. |

---

## 3. Components

### 3.1 `core/src/domain/dtos/rate_limit/`

One concept per file.

| Type | Purpose |
|---|---|
| `RequestCount`, `PeriodSecs`, `BurstSize`, `Ipv6PrefixLength`, `BackendTimeout`, `RateLimitKeyPrefix` | Validated newtypes (RL-03). |
| `RateLimitPolicy` | `{ requests, period_secs, burst, shadow }`, `try_from` raw config, `deny_unknown_fields`. |
| `RouteRateLimit` | `Limited(RateLimitPolicy)` \| `Unlimited` (table or the string `"unlimited"`). |
| `RateLimitSettings` | `{ mode, limits: GlobalRateLimits, keying, resilience, headers }` from a flat `[api.rateLimit]`. |
| `LimitScope`, `ApplicableLimit`, `ApplicableLimits` | Which locks apply (0..=2 per route decision). |
| `PolicyClamp` | Applies `max`: slower interval, smaller burst; reports whether it clamped. |
| `GcraParameters`, `GcraStep` | Integer-µs GCRA; `evaluate(now, stored_tat)`. |
| `RateLimitSubject`, `SubjectHashingKey`, `SubjectTag` | Subject, derived key (redacted `Debug`), HMAC tag (128 bits, base64url). |
| `RouteFingerprint`, `RateLimitKey` | Stable route id (service \| path \| sorted methods) and key builder. |
| `LockRequest`, `ConsumeRequest`, `LockOutcome`, `ConsumeOutcome`, `RateLimitVerdict` | Port I/O and final verdict. |

Fields added to existing DTOs: `Route.rate_limit: Option<RouteRateLimit>`,
`Service.rate_limit: Option<RateLimitPolicy>` (serde `rateLimit`, default `None`).

### 3.2 Port — `core/src/domain/entities/rate_limit_store.rs`

```rust
#[async_trait]
pub trait RateLimitStore: Interface + Send + Sync {
    async fn consume(&self, request: &ConsumeRequest)
        -> Result<ConsumeOutcome, MappedErrors>;
    fn backend_name(&self) -> &'static str;
}
```

**Write rule (all implementations):** evaluate every lock with one `now`; if any enforced lock
denies, write nothing; otherwise write every lock whose own step allowed (shadow locks that would
deny are not written). Satisfies D4 and D20 without skewing real counters.

### 3.3 Use cases — `core/src/use_cases/gateway/rate_limit/`

| Function | Behaviour |
|---|---|
| `resolve_applicable_limits` | Route lock (if `Limited`), service lock (service → `default` → `max`), `Unlimited` → route lock = `max` only. All clamped. |
| `build_consume_request` | Keys + GCRA params; `enforced = mode == Enforce && !policy.shadow`. |
| `decide_rate_limit_verdict` | Largest wait among denying enforced locks; `ShadowLimited` when only shadow locks deny. |
| `list_policy_clamps` | Boot-time list of clamped limits for warnings (RL-05). |

### 3.4 `lib/http_tools`

- `KeyDerivationPurpose::RateLimitSubject`, label `mycelium/rate-limit/subject-hmac/v1`;
  `derive_rate_limit_subject_key(secret) -> Option<[u8; 32]>`.
- `GatewayError::TooManyRequests(RateLimitRejection)` and `ServiceUnavailable(String)`;
  `HttpJsonResponse` gains optional `code` (omitted when `None`, so existing bodies are unchanged).
- Header constants: `ratelimit-policy`, `ratelimit`, `x-mycelium-rate-limit-client-ip`,
  `x-mycelium-rate-limit-proof`.

### 3.5 Stores

| Store | Crate | Mechanism |
|---|---|---|
| `RedisRateLimitStore` | `adapters/kv_db` | `redis::Script` (`gcra_consume.lua`) via `invoke_async`; `TIME` inside the script; keys share a `{tag}` hash tag (cluster-safe); `ConnectionManager` with response timeout = backend timeout. |
| `PostgresRateLimitStore` | `adapters/postgres_kv` | `SELECT * FROM rate_limit_consume($keys, $interval, $tolerance, $enforced)` on a dedicated r2d2 pool (`max_size 8`, `statement_timeout` on acquire) inside `spawn_blocking`; sweeper deletes expired rows in batches. |
| `MemoryRateLimitStore` | `adapters/mem_db` | `moka::sync::Cache<String, u64>` (max 1 000 000, per-entry expiry), 64 lock stripes keyed by subject tag for multi-key atomicity, monotonic µs clock, uses `GcraParameters::evaluate` directly. |
| `LocalDenyCache` | `adapters/mem_db` | `moka::sync::Cache<String, u64>` deny-until, max 100 000. |

### 3.6 `ports/api/src/rate_limit/`

| File | Responsibility |
|---|---|
| `prepare_rate_limiter.rs` | Enabled check (RL-04), key derivation, clamp warnings, store construction, returns `RateLimitGate`. |
| `build_rate_limit_store.rs` | `#[cfg(feature)]` choice of primary store. |
| `resilient_rate_limit_store.rs` | Implements the port: deny cache → breaker → timeout → primary → fallback / 503. |
| `circuit_breaker.rs` | Closed → (5 failures) → Open 5 s → HalfOpen (1 probe). |
| `rate_limiter.rs`, `rate_limit_gate.rs` | Facade used by the router; `RateLimitGate(Option<Arc<RateLimiter>>)`. |
| `resolve_rate_limit_client_ip.rs`, `mask_client_ip.rs` | Trusted IP or MCP-attested IP; IPv6 prefix mask. |
| `mcp_loopback_proof.rs` | 32 random bytes from `OsRng`, hex header value, `subtle` constant-time compare, redacted `Debug`. |
| `resolve_rate_limit_subject.rs` | Security group + `UserInfo` → subject. |
| `format_rate_limit_headers.rs` | Only place that knows the IETF draft. |
| `rate_limit_metrics.rs`, `record_rate_limit_decision.rs`, `rate_limit_log_field.rs` | OTel instruments, span fields, access-log extension. |
| `warn_policy_clamps.rs` | Boot warnings. |

Router files: `router/enforce_client_ip_rate_limit.rs`, `router/enforce_rate_limit.rs`,
`router/attach_rate_limit_headers.rs`. `route_request` gains `web::Data<RateLimitGate>` and
`web::Data<McpLoopbackProof>`.

---

## 4. Data Models

### 4.1 GCRA (integer microseconds)

```
T   = ceil(periodSecs * 1_000_000 / requests)
TAU = T * burst
tat = max(stored_tat, now); new_tat = tat + T; allow_at = new_tat - TAU
deny  if now < allow_at  → retry_after = allow_at - now (state unchanged)
allow otherwise          → store new_tat, TTL = new_tat - now,
                           remaining = (TAU - (new_tat - now)) / T, reset = new_tat - now
```

The same formula exists once in Rust (`core`), once in Lua and once in PL/pgSQL; a parity test
keeps them aligned.

### 4.2 Keys

```
{prefix}:{<tag>}:route:{service}:{route_fp}:v{version}:{policy_fp}
{prefix}:{<tag>}:service:{service}:v{version}:{policy_fp}
{prefix}:{<tag>}:client_ip:v{version}:{policy_fp}
```

`tag` = base64url(HMAC-SHA256(key, kind ‖ 0x00 ‖ canonical value))[..16 bytes];
`policy_fp` = `requests.period.burst`; `prefix` default `myc:rl`.

### 4.3 Postgres schema

```sql
CREATE UNLOGGED TABLE IF NOT EXISTS rate_limit_state (
    key        TEXT        PRIMARY KEY,
    tat_us     BIGINT      NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_rate_limit_state_expires_at ON rate_limit_state (expires_at);
-- rate_limit_consume(TEXT[], BIGINT[], BIGINT[], BOOLEAN[])
--   RETURNS TABLE (lock_key, allowed, retry_after_us, remaining, reset_us, committed)
--   ensure rows → SELECT ... ORDER BY key FOR UPDATE → evaluate → write rule → RETURN
GRANT ALL ON rate_limit_state TO :"db_role";
GRANT EXECUTE ON FUNCTION rate_limit_consume(TEXT[], BIGINT[], BIGINT[], BOOLEAN[]) TO :"db_role";
```

Written twice (migration `20261210_01_rate_limit_state.sql` + folded into `up.sql`), house style
header, "MUST BE APPLIED AS THE TABLE OWNER", idempotent. `diesel::table!` in
`adapters/postgres_kv/src/schema.rs`.

### 4.4 Configuration

```toml
[api.rateLimit]
mode = "enforce"                    # "enforce" | "shadow"
max = { requests = 1000, periodSecs = 60 }
default = { requests = 300, periodSecs = 60 }
perClientIp = { requests = 600, periodSecs = 60 }
keyPrefix = "myc:rl"
ipv6PrefixLength = 64
headers = "draft"                   # "draft" | "none"
failureMode = "open"                # "open" | "closed"
backendTimeoutMs = 100

[[service-01]]
rateLimit = { requests = 300, periodSecs = 60 }

[[service-01.path]]
path = "/export/*"
rateLimit = { requests = 100, periodSecs = 60, burst = 10 }

[[service-01.path]]
path = "/health"
rateLimit = "unlimited"
```

---

## 5. Error Handling Strategy

| Scenario | Handling | Client sees |
|---|---|---|
| Invalid config | `try_from` error with the field name; boot fails | Gateway does not start |
| Enforced lock denies | `GatewayError::TooManyRequests` | 429, `Retry-After`, `RateLimit*`, `code: MYC00046` |
| Backend timeout/error, `open` | breaker records failure; fallback memory store | Normal response, locally limited |
| Backend timeout/error, `closed` | `GatewayError::ServiceUnavailable` | 503, `code: MYC00047` |
| HMAC secret resolution fails at boot | sanitized error (version + step) | Gateway does not start (only when a limit is configured) |
| MCP proof invalid/missing | ignored; trusted-proxy IP used | Counted under the peer IP |

No `unwrap`/`expect` in production code; adapter errors use `MappedErrors` factories without the
key in the message. Nothing in the limiter can panic the gateway.

---

## 6. Observability

| Instrument | Type | Labels |
|---|---|---|
| `rate_limit.decisions` | u64 counter | `scope`, `outcome` (allowed/limited/shadow_limited/unavailable), `source` (backend/deny_cache/fallback), `service`, `route` (config path), `backend` |
| `rate_limit.backend.duration` | f64 histogram (s) | `backend`, `result` (ok/timeout/error) |
| `rate_limit.breaker.transitions` | u64 counter | `backend`, `to` |

Span fields `myc.router.rate_limit.outcome` and `myc.router.rate_limit.scope`; access log field
`rate_limit=<outcome>`; `warn` on clamps and breaker opening. No identity anywhere.

---

## 7. Tech Decisions

| Decision | Choice | Rationale |
|---|---|---|
| Algorithm | GCRA | One value per key, exact retry time, no boundary double burst (Let's Encrypt, redis-cell, governor). |
| Redis atomicity | Lua script with `TIME` | One round trip, server clock, atomic multi-key. |
| Postgres atomicity | PL/pgSQL function, ordered `FOR UPDATE` | One statement for 1–2 locks, deadlock-free across replicas. |
| Standalone storage | moka in memory | Single instance by design; avoids a disk write per request. |
| Multi-key atomicity in memory | 64 subject-keyed lock stripes | All keys of a decision share the subject tag. |
| Breaker thresholds | Constants (5 failures, 5 s) | Keep config surface small; documented. |
| `w` on `RateLimit` | Not emitted until draft-12 §4 is re-read | Only `a` is certain; formatting isolated. |
| New crates | None; `redis` gains `connection-manager`, `moka` becomes a workspace dep | Prefer extending existing dependencies (`security.md`). |
| Live DB tests | Skip when env var is missing (repo convention) | Run in the new CI job. |
