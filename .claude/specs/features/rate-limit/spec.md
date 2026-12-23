# Feature Spec: Rate limit by route and/or service (#146)

**Issue:** LepistaBioinformatics/mycelium#146
**Scope:** Large — `core`, `lib/http_tools`, `adapters/kv_db`, `adapters/postgres_kv`,
`adapters/diesel_postgres` (SQL), `adapters/mem_db`, `ports/api`, `settings/`, `docs/book`, CI.
Ships in one PR into `develop`.
**Status:** Implemented 2026-12-11 — approved by the maintainer on the issue thread
**Branch:** `feat/rate-limit` (from `develop` at `34d30fe4`, 11.1.0-rc.3)
**Docs:** `design.md`, `tasks.md`

> No commits, pushes or PRs by the implementer. All work stays uncommitted on `feat/rate-limit`;
> the user tests manually and commits at the end (`.claude/rules/commit-validation.md`).

---

## Problem Statement

The router forwards any number of requests to downstream services. Nothing stops a misbehaving
client, a looping AI agent or an attacker from exhausting a service or the gateway itself. The
issue asks for limits per route and/or per service, with a global default and a global maximum
that no service or route can exceed, shared by every gateway replica.

Verified baseline (rc.3):

- `route_request` (`ports/api/src/router/mod.rs`) has no throttling step.
- `GatewayError` (`lib/http_tools/src/responses.rs`) cannot answer 429 or 503 and cannot attach
  headers.
- The only 429 in the codebase is the notification quota (`MYC00040`,
  `ports/api/src/rest/notifications/answer_quota_outcome.rs`).
- `KVArtifactRead`/`KVArtifactWrite` are a separate get and set: not atomic across replicas.
- `resolve_trusted_client_ip` (`ports/api/src/client_context/`) already resolves the client IP
  safely from `[api] trustedProxies`; the router's private `resolve_client_ip` does not (out of
  scope).

## Goals

- [ ] Operators can limit callers per route and per service in the TOML config, with a default
      and a hard maximum, and the limit is exact across replicas.
- [ ] Callers get a standard 429 with the exact wait, and well-behaved clients see their remaining
      quota before being blocked.
- [ ] No personal data is readable in storage, logs or metrics.
- [ ] The gateway keeps working (with protection) when the counter storage fails.
- [ ] A deployment that configures nothing sees no change at all.

## Out of Scope

| Item | Reason |
|---|---|
| Limits on `/_adm`, login, magic link, password and Telegram login endpoints | Need failed-attempt lockout rules, not request rate; they are mounted before the router. The new port can be reused later. |
| Hot reload of limits | No gateway config is reloadable today. |
| Several windows on the same level (e.g. 10/s and 10 000/day) | The config format leaves room to add it without breaking changes. |
| Per-device and per-tenant keys | Device id is client-controlled; tenant comes from a client header and needs DB-stored rules (D7). |
| SDK changes | Limiting happens before requests reach services. |
| Webapp UI | There is no services/routes screen; only the generated OpenAPI types are refreshed. |
| Fixing the spoofable XFF forwarded downstream, the per-email metric label, the per-call Redis connection of the KV adapter | Pre-existing problems; untouched. |

---

## Decisions

Approved by the maintainer on the issue thread.

| ID | Decision |
|---|---|
| D1 | Limits live in the gateway TOML (`[api.rateLimit]` + inline `rateLimit = {...}` on services and routes), same style as `retry` (#137), not in the database. |
| D2 | A limit is `{ requests, periodSecs (1–86400), burst? (default = requests), shadow? }`; a route may set `rateLimit = "unlimited"`. |
| D3 | **Layered model.** The service limit is one budget per caller for the whole service; a route limit is a second lock that applies together with it. A request passes only if every applicable lock allows it. `default` fills in for a service without a limit; if there is no `default`, `max` does. `max` clamps every lock (rate and burst). `"unlimited"` takes the route out of the service budget but keeps it under `max`. |
| D4 | All locks of one decision are checked and written in one atomic step; a request blocked by one lock consumes none; the reported wait is the longest among blocking locks. |
| D5 | Disabled unless at least one limit is configured anywhere — no storage connection, no headers, no metrics. |
| D6 | Caller key by security group: public → client IP from the trusted-proxies resolver (IPv6 grouped by `/64`, configurable); authenticated → HMAC of the email; protected / role-protected / body IdP → HMAC of `accId`. HMAC key derived (HKDF) from `core.accountLifeCycle.hmacSecrets`. |
| D7 | No device key, no tenant key. |
| D8 | Optional `perClientIp` lock at the start of the router, before route matching and authentication; off by default. |
| D9 | Main check runs after identity resolution and before secret injection and retries; gateway retries never count. |
| D10 | Algorithm: GCRA (one theoretical arrival time per key, integer microseconds). |
| D11 | Key = prefix + HMAC subject tag + scope + service name + route fingerprint + secret version + policy fingerprint. Never the random service UUID. |
| D12 | Full mode: Redis Lua script, Redis `TIME`, one round trip, reused `ConnectionManager`. |
| D13 | Postgres-only mode: `UNLOGGED` table, one statement per decision (`SELECT * FROM rate_limit_consume(...)`), `clock_timestamp()`, dedicated small pool on `spawn_blocking`, periodic sweeper. |
| D14 | Standalone mode: in-process memory (moka) with a max capacity, not SQLite. |
| D15 | Local deny cache: a replica that receives "denied until T" denies locally until T. |
| D16 | Backend timeout + circuit breaker. `failureMode = "open"` (default) falls back to a local in-memory limiter; `"closed"` answers 503 `MYC00047`. |
| D17 | MCP tool calls loop back with the real client IP in an internal `x-mycelium-*` header authenticated by a boot-random secret (constant-time compare); stripped before downstream. |
| D18 | 429 with `Retry-After` (seconds, rounded up, never 0) and `MYC00046`. |
| D19 | `RateLimit-Policy` / `RateLimit` headers per `draft-ietf-httpapi-ratelimit-headers-12`, gateway policy names, appended next to downstream ones, never `pk`, formatting in one file, `headers = "none"` to disable, none in shadow mode, none on 3xx. |
| D20 | Shadow mode globally (`mode = "shadow"`) or per limit (`shadow = true`). |
| D21 | OTel decision counter and backend latency histogram without identity labels; span and access-log fields. |

---

## Requirements

### Configuration

- **RL-01** `[api.rateLimit]` MUST accept `mode`, `max`, `default`, `perClientIp`, `keyPrefix`,
  `ipv6PrefixLength`, `headers`, `failureMode`, `backendTimeoutMs`; services MUST accept
  `rateLimit = {...}`; routes MUST accept `rateLimit = {...}` or `rateLimit = "unlimited"`. (D1, D2)
- **RL-02** WHEN `burst` is omitted THEN it SHALL equal `requests`; `shadow` SHALL default to
  `false`. (D2)
- **RL-03** WHEN a value is invalid (`requests = 0`, `periodSecs` outside 1–86400, `burst` 0 or
  greater than `requests`, unknown field, `"unlimited"` outside a route, `shadow` on `max`,
  `ipv6PrefixLength` outside 32–128, `backendTimeoutMs` outside 1–5000, invalid enum or prefix)
  THEN boot SHALL fail with a message naming the field.
- **RL-04** WHEN no limit is configured anywhere THEN the gateway SHALL behave byte-for-byte as
  before: no storage connection, no headers, no metrics, no extra work per request. (D5)
- **RL-05** WHEN `max` lowers a configured limit THEN boot SHALL log one warning per clamped
  limit naming the service, route and scope. (D3)

### Limit resolution

- **RL-06** Every request on a limited route SHALL be checked against the service lock (service
  limit, else `default`, else `max`) and, when the route has its own limit, also the route lock.
  (D3)
- **RL-07** Each lock SHALL be clamped by `max`: the slower rate and the smaller burst win. (D3)
- **RL-08** A route with `"unlimited"` SHALL NOT consume the service budget and SHALL still be
  limited by `max` when `max` exists. (D3)
- **RL-09** WHEN any enforced lock denies THEN no lock SHALL be consumed and the request SHALL be
  rejected with the largest wait among the denying locks. (D4)

### Caller identity

- **RL-10** The subject SHALL be: client IP (public, or no identity), email (authenticated),
  `accId` (protected, role-protected, body IdP). (D6)
- **RL-11** The client IP SHALL come from `resolve_trusted_client_ip`; IPv6 SHALL be masked to
  `ipv6PrefixLength` (default 64). A forwarded header from an untrusted peer SHALL be ignored. (D6)
- **RL-12** Storage keys, logs and metric labels SHALL NOT contain an email, IP or account id in
  clear; subjects SHALL be HMAC-SHA256 tags with a key derived from the primary HMAC secret and
  versioned by it. (D6, D11)
- **RL-13** WHEN `perClientIp` is set THEN every router request SHALL be counted by client IP
  before route matching and authentication, including requests that later fail authentication.
  (D8)
- **RL-14** MCP tool-call loopbacks SHALL be counted under the original client IP; the internal
  header SHALL be accepted only with a valid boot proof from a loopback peer, and SHALL never
  reach the downstream service or the client. (D17)

### Counting

- **RL-15** The check SHALL run after `check_security_group` and before
  `inject_downstream_secret`; retries SHALL NOT consume budget; requests rejected earlier
  (source, method, auth) SHALL NOT consume the main budget. (D9)
- **RL-16** Counting SHALL use GCRA in integer microseconds and SHALL NOT allow more than the
  configured burst at once nor a double burst at a window boundary. (D10)
- **RL-17** Counts SHALL be exact across replicas in full and postgres-only modes. (D12, D13)
- **RL-18** Full mode SHALL use one Lua script call per decision with Redis server time and a
  reused, auto-reconnecting connection. (D12)
- **RL-19** Postgres-only mode SHALL use one SQL statement per decision against an `UNLOGGED`
  table, server time, a dedicated pool off the async runtime, and a sweeper for expired rows.
  (D13)
- **RL-20** Standalone mode SHALL count in bounded process memory. (D14)
- **RL-21** A denial SHALL be cached locally until its retry time and SHALL never deny a request
  that the backend would allow. (D15)

### Resilience

- **RL-22** Each backend call SHALL have a timeout; repeated failures SHALL open a circuit
  breaker. (D16)
- **RL-23** WHEN the backend is unavailable and `failureMode = "open"` THEN requests SHALL be
  limited by a local in-memory limiter; WHEN `"closed"` THEN the gateway SHALL answer 503 with
  `MYC00047`. The gateway SHALL never crash because of the limiter. (D16)

### Responses

- **RL-24** A rejected request SHALL get 429, `Retry-After` = `max(1, ceil(wait))` seconds, a JSON
  body with `code: "MYC00046"`, and the quota headers. (D18)
- **RL-25** Responses on limited routes SHALL carry `RateLimit-Policy` and `RateLimit` per
  draft-12 with policy names `myc-client-ip`, `myc-route`, `myc-service`; appended (never
  replacing downstream values); without `pk`; omitted on 3xx, in shadow mode and with
  `headers = "none"`. (D19)

### Operations

- **RL-26** Shadow mode SHALL compute and report decisions without blocking, without quota
  headers and without the local deny cache. (D20)
- **RL-27** The gateway SHALL export `rate_limit.decisions`, `rate_limit.backend.duration` and
  `rate_limit.breaker.transitions` with labels for scope, outcome, source, service, route path and
  backend only; the `route_request` span and the access log SHALL carry the outcome. (D21)

### Engineering

- **RL-28** Code SHALL follow the hexagonal architecture, screaming architecture and object
  calisthenics rules in `.claude/rules/`.
- **RL-29** The three example configs SHALL document the block (commented) and parse with it
  uncommented in their build mode.
- **RL-30** The book SHALL gain a rate limiting chapter and updates to the configuration,
  downstream APIs, MCP, error codes and mode chapters, in English and pt-BR; OpenAPI/OpenRPC SHALL
  be regenerated.

---

## User Stories

### P1: Protect services per caller ⭐ MVP

**User Story:** As an operator, I want to cap how often each caller hits a service and its routes,
so one client cannot exhaust a service for everybody.

**Acceptance Criteria:**
1. WHEN a service has 300/min and five routes have 100/min each THEN one caller SHALL get at most
   100/min on each route and at most 300/min on the service in total; the 301st request SHALL get
   429.
2. WHEN the caller is blocked THEN the response SHALL carry `Retry-After` and `MYC00046`.
3. WHEN two replicas serve the same caller THEN the total allowed SHALL equal the configured limit.
4. WHEN the downstream returns 503 and the route retries 3 times THEN one unit SHALL be spent.

**Independent Test:** actix integration test with the memory store and a fake downstream; live
Redis/Postgres concurrency tests with two stores.

### P2: Safe rollout and failure handling

**User Story:** As an operator, I want to test limits without blocking anyone and to choose what
happens when the counter storage is down.

**Acceptance Criteria:**
1. WHEN `mode = "shadow"` THEN no request SHALL be blocked and the decision counter SHALL record
   `shadow_limited`.
2. WHEN Redis/Postgres is down and `failureMode = "open"` THEN traffic SHALL keep flowing under a
   local limit; with `"closed"` THEN 503 `MYC00047`.

### P3: Client visibility and AI agents

**User Story:** As a client or AI agent developer, I want to see my remaining quota and be counted
as myself when calling through MCP.

**Acceptance Criteria:**
1. WHEN a response comes from a limited route THEN it SHALL carry `RateLimit-Policy` and
   `RateLimit`.
2. WHEN an MCP tool call reaches a public limited route THEN it SHALL be counted under the
   original caller IP, not the gateway's.

### P4: Pre-auth barrier

**User Story:** As an operator, I want an optional per-IP limit before authentication so
credential stuffing and route scanning are throttled cheaply.

**Acceptance Criteria:**
1. WHEN `perClientIp` is set THEN 401 responses SHALL also spend the IP budget, and excess
   requests SHALL be rejected before identity resolution.

---

## Edge Cases

- WHEN a forwarded header comes from an untrusted peer THEN the peer address SHALL be used.
- WHEN an IPv6 caller rotates addresses inside one `/64` THEN all SHALL share one budget.
- WHEN two route entries share a path with different methods THEN each SHALL have its own route
  budget (route fingerprint includes methods).
- WHEN the primary HMAC secret rotates THEN counters SHALL restart once (version in the key).
- WHEN a limit changes in the config THEN its counter SHALL restart (policy fingerprint in the
  key).
- WHEN the Lua script is flushed from Redis THEN the next call SHALL reload it (`NOSCRIPT`).
- WHEN the Redis connection drops THEN `ConnectionManager` SHALL reconnect; meanwhile D16 applies.
- WHEN a Postgres call is slow THEN `statement_timeout` and the backend timeout SHALL bound it.
- WHEN one lock is in shadow and another enforced THEN only the enforced lock SHALL block, and a
  failing shadow lock SHALL not be written.
- WHEN the downstream already sends `RateLimit` headers THEN both values SHALL reach the client.
- WHEN neither identity nor IP is resolvable THEN the subject SHALL fall back to an "unknown"
  shared budget and be counted in metrics.
- WHEN the standalone gateway restarts THEN counters SHALL restart (documented).

---

## Requirement Traceability

| Requirement | Story | Task (tasks.md) | Status |
|---|---|---|---|
| RL-01..03 | P1 | T1 | Pending |
| RL-04 | P1 | T7, T8 | Pending |
| RL-05 | P1 | T2, T7 | Pending |
| RL-06..09 | P1 | T2 | Pending |
| RL-10..12 | P1 | T2, T3, T7 | Pending |
| RL-13 | P4 | T7, T8 | Pending |
| RL-14 | P3 | T7, T8 | Pending |
| RL-15 | P1 | T8 | Pending |
| RL-16 | P1 | T2 | Pending |
| RL-17 | P1 | T5, T6, T10 | Pending |
| RL-18 | P1 | T5 | Pending |
| RL-19 | P1 | T6 | Pending |
| RL-20, RL-21 | P1 | T4 | Pending |
| RL-22, RL-23 | P2 | T7 | Pending |
| RL-24 | P1 | T3, T8 | Pending |
| RL-25 | P3 | T7, T8 | Pending |
| RL-26 | P2 | T2, T7 | Pending |
| RL-27 | P2 | T7, T8 | Pending |
| RL-28 | — | all | Pending |
| RL-29 | — | T9 | Pending |
| RL-30 | — | T11 | Pending |

**Coverage:** 30 requirements, all mapped to tasks.

---

## Success Criteria

15 criteria; each one is proven by a test (see the traceability table).

- [ ] Route and service locks apply together; nothing exceeds `max`.
- [ ] Invalid config stops boot with the field name.
- [ ] No config ⇒ identical behaviour (regression test).
- [ ] Counts are shared across replicas and survive restarts (except standalone, documented).
- [ ] Fake forwarded headers and IPv6 rotation do not escape the limit.
- [ ] No readable email, IP or account id in storage, logs or metrics.
- [ ] Failed logins spend the per-IP budget when `perClientIp` is on.
- [ ] Exact under concurrency, no double burst at window boundaries.
- [ ] 429 with exact wait and remaining quota.
- [ ] Retries do not count.
- [ ] p99 decision cost < 1 ms with Redis on the same network (target; measured by the ignored `rate_limit_decision_latency` test).
- [ ] Storage outage keeps the gateway up with some protection.
- [ ] Decisions visible per service and route without identities.
- [ ] Shadow mode measures without blocking.
- [ ] Gate checks pass in all three build modes; docs in English and pt-BR.
