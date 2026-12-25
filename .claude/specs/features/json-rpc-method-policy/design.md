# Per-method JSON-RPC Policy — Design

**Spec:** `./spec.md` (decisions D1–D29, requirements JRPC-01..36)
**Status:** Draft, awaiting maintainer approval
**Created:** 2026-12-23

Guiding invariants: the bytes received are the bytes forwarded; when in doubt, refuse; one function
decides whether a call passes; `core` knows no HTTP; a route without `jsonRpc` runs today's code.

---

## 1. Why a block on the route

Route matching is by path only, and a second route on the same path is an error, so the rule for a
method has to live inside the route. The check is a router step of its own rather than part of
`check_method_permission`, which keeps the HTTP method check as it is.

---

## 2. Architecture Overview

### 2.1 Router pipeline

`★` marks what is new or changes.

```
route_request (ports/api/src/router/mod.rs)
   1. enforce_client_ip_rate_limit        counts 1 per HTTP request
   2. match_downstream_route_from_request
   3. check_source_reliability
   4. check_method_permission             GET on a jsonRpc route → 405, common format
   5. initialize_downstream_request       strips inbound x-mycelium-* headers
 ★ 6. prepare_request_body
        no jsonRpc → prepare_body_idp_context, as today
        jsonRpc    → headers (415) → Content-Length (413) → capped read (413)
                     with a deadline (408) → strict envelope (−32700 / −32600)
      ───── from step 6 on, every error of a jsonRpc route is a JSON-RPC error ─────
   authorize_and_forward_request          today's steps 7–12, moved
 ★ 7.   no jsonRpc → check_security_group, as today
        jsonRpc    → check_json_rpc_access:
                     rule per call → strongest need → identity once
                     → decide each call → record → inject profile/email and group
 ★ 8.   enforce_rate_limit                weight = number of calls
   9.   inject_downstream_secret
  10.   buffer_request_body_for_retry     body already buffered: nothing to do
  11.   stream_request_to_downstream      same bytes, retries included
  12.   build_the_gateway_response        the service's answer is untouched
```

The order gives three properties for free: a policy refusal happens before step 8, so it spends no
quota (JRPC-29); the service secret is only added to an allowed request; and an MCP tool call loops
back through the router, so it goes through step 7 like any other request (JRPC-36).

### 2.2 Layers

```mermaid
graph TD
    subgraph core["core (pure)"]
        DTO["dtos/json_rpc/*<br/>policy, patterns, envelope, need, decision"]
        W["dtos/rate_limit/*<br/>RequestWeight, GcraParameters.cost_us"]
        UC["use_cases/gateway/json_rpc/*<br/>parse, resolve need, decide, validate routes"]
    end
    subgraph adapters
        REDIS["kv_db: gcra_consume.lua (cost)"]
        PG["postgres_kv: rate_limit_consume_weighted"]
        MEM["mem_db: uses GcraParameters::evaluate"]
    end
    HT["lib/http_tools<br/>GatewayError::JsonRpc"]
    subgraph ports_api["ports/api"]
        RT["router/json_rpc/*<br/>headers, body, identity, refusal, telemetry"]
        CFG["models/api_config.rs<br/>boot validation"]
    end
    UC --> DTO
    REDIS --> W
    PG --> W
    MEM --> W
    RT --> UC
    RT --> HT
    CFG --> UC
```

The envelope reader lives in `core`: it is a pure function from bytes to types and uses only `serde`
and `serde_json`, which `core` already has. `ports/api` is a binary only
(`ports/api/Cargo.toml:153`), so a fuzz target could not import the reader from there.

---

## 3. Code Reuse Analysis

| Component | Location | Use |
|---|---|---|
| Validated config DTO | `core/src/domain/dtos/route_retry_policy.rs` | `#[serde(try_from = "...Config")]` pattern for `JsonRpcPolicy`. |
| Applicable limits | `core/src/use_cases/gateway/rate_limit/resolve_applicable_limits.rs` | Boot check of `maxBatchSize` against `burst`, with `default` and `max` already applied. |
| Boot cross-validation | `validate_service_notifications` in `ports/api/src/models/api_config.rs` | `validate_json_rpc_routes` is called right after it. |
| Body buffering | `ports/api/src/router/buffer_request_body.rs` | `buffer_payload` becomes a 512 KB wrapper over a version with a limit parameter; same status and message for current callers. |
| Pre-buffered forwarding | `stream_request_to_downstream` | Already sends a `Bytes` received earlier (Telegram routes). |
| Email and profile injection | `ports/api/src/middleware/` | `fetch_and_inject_email_to_forward` as is; the profile function is split in fetch and inject (§4.7). |
| Effective licenses | `core/src/domain/dtos/profile/effective_licenses.rs` | Respects pending invitations in the per-call check. |
| 429 headers | `RateLimitRejection` in `lib/http_tools` | Copied to the JSON-RPC refusal. |
| Router test harness | `ports/api/src/router/http_test_support.rs` | Gains a `jsonRpc` route and a recording downstream. |

**Not reused:** the `JsonRpcRequest` in `ports/api/src/rpc/types.rs` serves the internal JSON-RPC
API. It is lenient and builds the whole `params` tree, which would reopen the ambiguities D7 closes.

---

## 4. Components

### 4.1 Policy types — `core/src/domain/dtos/json_rpc/`

One concept per file.

| Type | Purpose |
|---|---|
| `JsonRpcMethodName` | Validated name: printable ASCII, 1 to 256 (JRPC-06). |
| `JsonRpcMethodPattern` | `Exact(name)` \| `Prefix("user.")` \| `Any`. |
| `JsonRpcMethodRule` | Pattern plus optional `SecurityGroup`. |
| `JsonRpcMethodRules` | Compiled table: `HashMap` of exact names, `HashMap` of prefixes, `Option` for `*`. |
| `MaxBodyBytes`, `MaxBatchSize` | Validated newtypes (JRPC-07). |
| `JsonRpcPolicy` | `{ max_body_bytes, max_batch_size, methods: Arc<JsonRpcMethodRules> }`, `try_from`/`into` `JsonRpcPolicyConfig`. |
| `JsonRpcPolicyConfig` | The TOML form: camelCase, `deny_unknown_fields`, `ToSchema`. |
| `JsonRpcRequestId`, `JsonRpcCall`, `JsonRpcEnvelope`, `JsonRpcEnvelopeError` | What the reader returns. `params` is validated and dropped. |
| `IdentityNeed`, `CallerIdentity`, `JsonRpcCallDecision` | Input and output of the decision. |

**Lookup.** Exact name; then the prefixes, from the longest length any rule has to the shortest, each
with something after it; then `*`. Only lengths that exist are tried, so a name made of separators
costs the same as any other: one try per separator took 11.8 ms for a batch of 1000 such names,
before any login. `user.*` matches `user.a` and `user.a.b`, not
`user`, `user.` or `userAdmin.delete`.

**`Arc`.** The route lookup clones services and routes on every request
(`adapters/mem_db/src/repositories/routes_read.rs:49-60`); sharing the compiled table keeps that
clone at one counter increment.

`Route` gains `json_rpc: Option<JsonRpcPolicy>`, serde `jsonRpc` with the aliases of JRPC-09,
omitted when `None`. Writing the block twice under two spellings is a duplicate-field error from
serde.

### 4.2 Strict reader — `core/src/use_cases/gateway/json_rpc/parse_json_rpc_envelope.rs`

`parse_json_rpc_envelope(&[u8], MaxBatchSize) -> Result<JsonRpcEnvelope, JsonRpcEnvelopeError>`,
followed by `Deserializer::end()` to refuse trailing data. serde_json's `Category::Data` becomes
`InvalidRequest` (−32600); every other category becomes `NotJson` (−32700).

| Care taken | Why |
|---|---|
| A call is read by a visitor with only `visit_map` | A derived `Deserialize` also accepts an **array** in place of a struct, so `[["2.0","user.delete",[],1]]` would pass as a call. |
| Members go through a struct with `deny_unknown_fields` | Refuses `METHOD`, extra and repeated members, even with escaped keys. Different parsers read these differently (CVE-2026-27896). |
| `id` and `params` use `deserialize_with` + `default` | Tells a missing member (notification) from `null`, and refuses `params: null`. |
| `params` is walked by `SkimJsonValue`, a recursive `deserialize_any` | Keeps serde_json's depth limit and validates strings and numbers. `IgnoredAny` has no such limit. |

These four behaviours were confirmed in a throwaway prototype; each one becomes a test.

### 4.3 Decision — `core/src/use_cases/gateway/json_rpc/`

**`resolve_identity_need`** folds the rules of all calls into one need:

| Effective rule of a call | Need |
|---|---|
| `public` | `Nothing` |
| `authenticated` | `Login` |
| `protectedByRoles(p)` | `Profile(Roles(p))`; several become the union, sorted and without repeats |
| `protected` | `Profile(Everything)`; absorbs any `Roles` |
| no rule, and every rule on the route is public | `Nothing` |
| no rule, otherwise | `Login`; with a connection string, `Profile(Everything)` |

The last row makes an unknown method go through a login check first (JRPC-22). The connection string
case exists because the `authenticated` path accepts tokens only: without it, a valid connection
string would get 401 instead of 404. The union is sorted because the profile cache key depends on
the order of the roles (`join_permissioned_roles` in `profile_cache_keys.rs`).

**`decide_json_rpc_calls`** is the only place that says whether a call passes:

| Rule | Anonymous | Email | Token profile | Connection string profile |
|---|---|---|---|---|
| `public` | allowed | allowed | allowed | allowed |
| `authenticated` | no login | allowed | allowed | no login |
| `protected` | no login | no login | allowed | allowed |
| `protectedByRoles(p)` | no login | no login | roles | roles, within the scope |
| none | not found | not found | not found | not found |

- **Roles:** staff and managers pass, as in `require_license_for_roles`. Others need an effective
  license with the same role and a permission equal or higher, which is the comparison of the
  database filter (`licensed_resources_fetching.rs`, both adapters).
- **Within the scope:** the roles of the rule are first intersected with those of the connection
  string. An empty intersection is a denial, for staff too (JRPC-23). A connection string without
  roles does not restrict.
- `authenticated` with a connection string is refused because the same call alone is refused today;
  a batch must not give more.
- The role check is a use-case function, not a public `Profile` method, so SDK parity is not
  affected.

**`validate_json_rpc_routes(services, limits)`** runs the checks that need more than one field
(§5.1). **`collect_declared_roles(services)`** feeds the existing boot role creation with the roles
of routes and of method rules (JRPC-10).

### 4.4 Rate limit weight

`RequestWeight(NonZeroU32)` in `core/src/domain/dtos/rate_limit/`. `GcraParameters` gains `cost_us`:

```
interval = ceil(periodSecs * 1_000_000 / requests)      unchanged
tolerance = interval * burst                            unchanged
cost = interval * weight                                new
new_tat = max(stored_tat, now) + cost                   was + interval
remaining = (tolerance - (new_tat - now)) / interval    unchanged
```

A request of weight N gives the same result as N requests of weight 1 at the same instant, and a
weight above `burst` never passes (checked over 200,000 random cases in the prototype). Keys do not
change, so counters survive the upgrade. Common routes and `perClientIp` use weight 1.

| Backend | Change |
|---|---|
| Memory (primary and fallback) | None: it calls `GcraParameters::evaluate`. |
| Redis | `gcra_consume.lua` takes four values per lock instead of three. Redis identifies scripts by content, so old and new instances coexist. |
| Postgres | New function `rate_limit_consume_weighted(TEXT[], BIGINT[], BIGINT[], BIGINT[], BOOLEAN[])` (keys, interval, cost, tolerance, enforced) in the migration `20261223_02_rate_limit_weight.sql`, folded into `up.sql`. `rate_limit_consume` stays for old instances; both use the same table and share the quota. |

`rate_limit_pool.rs` looks for the new function at boot and names the new migration when it is
missing. CI applies both migrations.

**Deny cache (JRPC-31).** A remembered refusal only predicts requests of the same weight, so the
cache key gains `:w{weight}`. Weight 1 keeps the plain key.

### 4.5 JSON-RPC errors

`GatewayError::JsonRpc(JsonRpcRejection { status, headers, body: Option<Bytes> })` in
`lib/http_tools`. Existing variants keep their bodies. It is a new variant of a public enum, so
external code with an exhaustive `match` must handle it. `TooManyRequests` was added the same way in
11.1.0; the maintainer picks the release level, and the `CHANGELOG` notes it.

`convert_gateway_error(envelope, error)` in `ports/api/src/router/json_rpc/` is the single
conversion point, applied to the result of `authorize_and_forward_request`. It lists every variant
with no catch-all arm, copies `Retry-After` and `RateLimit*` for 429, and logs the original text,
which never reaches the client.

### 4.6 Body — `ports/api/src/router/json_rpc/`

| File | Responsibility |
|---|---|
| `check_json_rpc_headers.rs` | JRPC-11, JRPC-12. Reads every occurrence of each header; case-insensitive; quoted `charset` accepted. |
| `read_json_rpc_body.rs` | `Content-Length` check, capped read, deadline of `gatewayTimeout`. A broken connection is `NotJson`. |
| `read_json_rpc_envelope.rs` | Parses up to 64 KiB inline and larger bodies in `web::block`. |

The received `Bytes` is kept as is and handed to `stream_request_to_downstream`. The parsed envelope
is never serialized back.

### 4.7 Identity — `resolve_json_rpc_identity.rs`

| Need | Action |
|---|---|
| `Nothing` | none |
| `Login` | `fetch_and_inject_email_to_forward` |
| `Profile`, token | `fetch_profile_to_forward` |
| `Profile`, connection string | read and validate it once, intersect the roles with its scope, then fetch the profile. An empty intersection is `Forbidden` before any profile is fetched. |

`fetch_and_inject_profile_from_token_to_forward` is split into `fetch_profile_to_forward` and
`inject_profile_to_forward`, so a denied batch signs nothing. Common routes call both in today's
order.

`check_json_rpc_access.rs` orchestrates step 7 and returns the same triple as
`check_security_group`: `(ClientRequest, SecurityGroup, Option<UserInfo>)`. Rate limiting and
callbacks need no other change; callbacks receive the resolved group.

The other files of the folder are `build_json_rpc_refusal.rs`, `json_rpc_error_code.rs`,
`record_json_rpc_decision.rs` and `json_rpc_metrics.rs`.

---

## 5. Contracts

### 5.1 Configuration

```toml
[[service-01.path]]
path = "/rpc"
methods = ["POST"]
group = "protected"
rateLimit = { requests = 300, periodSecs = 60, burst = 100 }
jsonRpc = { maxBatchSize = 50, maxBodyBytes = 524288, methods = [
  { method = "system.ping", group = "public" },
  { method = "user.get" },                       # inherits "protected"
  { method = "user.*", group = { protectedByRoles = [{ slug = "user-manager", permission = "write" }] } },
  { method = "tools/*", group = "authenticated" },
] }
```

The inline form is the documented one: `preprocess_toml_services` reads the file line by line, and a
`[service-01.path.jsonRpc]` table would end the service context. `retry` has the same constraint.

The loader ignores unknown keys, so `refuse_misplaced_json_rpc.rs` looks at the file before it is
loaded and stops the boot when a block would be ignored: a key that resembles `jsonRpc` in a route
(another case or separator, a word after it, up to two wrong letters), the block in the service, or
the table form. Other unknown keys behave as before.

Values are validated while the TOML is parsed. Cross-field problems are reported together:

```
Invalid jsonRpc routes:
- service 'service-01', route '/rpc': `methods` must be exactly ["POST"]
- service 'service-01', route '/rpc', rule 'user.*': `protectedByRoles` needs at least one role
- service 'service-01', route '/rpc': `maxBatchSize` (50) is above the service rate limit burst (10); lower `maxBatchSize` or raise `burst`
```

The `burst` check covers route and service limits after `default` and `max`, shadow limits included.
`perClientIp` is left out because it counts HTTP requests. Since `burst` defaults to `requests`, a
route limited to fewer than 50 requests has to set `maxBatchSize`.

### 5.2 Error body

```json
{"jsonrpc":"2.0","id":7,"error":{"code":-32003,"message":"Permission denied","data":{"code":"MYC00066"}}}
```

| Code | Message |
|---|---|
| −32700 | `Parse error` |
| −32600 | `Invalid Request`, `Request body took too long` (408), `Request body too large` (413), `Unsupported content type or encoding` (415) |
| −32601 | `Method not found` |
| −32001 | `Authentication required` |
| −32003 | `Permission denied` |
| −32005 | `Rejected with the batch` |
| −32029 | `Rate limit exceeded` |
| −32030 | `Rate limit unavailable` |
| −32603 | `Internal error` |

1. A single call is answered with an object, and a batch with an array in request order, holding
   only the calls that have an `id`.
2. A failure before the envelope exists is one object with `id: null`.
3. The status of a batch is that of its first denied call, notifications included.
4. Identity failures and everything after step 7 (429, 503, 500, 502) apply equally to every call.
5. With no `id` at all: status, rate limit headers if any, empty body, no `Content-Type`.

`MYC00062` to `MYC00068` are new in `NativeErrorCodes`; only `MYC00068` is internal. The next free
number is checked again before merging.

### 5.3 Headers sent to the service

| Request | Identity sent | `x-mycelium-security-group` |
|---|---|---|
| only `public` calls | none | `"public"` |
| strongest is `authenticated` | `x-mycelium-email` | `"authenticated"` |
| strongest is `protectedByRoles` | `x-mycelium-profile`, filtered by the union | `{"protectedByRoles":[union]}` |
| any `protected` call | `x-mycelium-profile`, unfiltered | `"protected"` |

A mixed batch that carries a profile does not carry `x-mycelium-email`, even with an `authenticated`
call in it: the signed-in address is the first entry of `profile.owners`, which #315 keeps when an
account has several addresses. **On a mixed batch the profile is broader than what
one call needs.** Services that authorize by profile should apply the SDK filters per method
(`with_roles`, `on_tenant`, ...) instead of trusting the profile as a whole. The book says so.

---

## 6. Error Handling Strategy

| Scenario | Handling | Client sees |
|---|---|---|
| Invalid config | Error naming service, route and rule; boot fails | Gateway does not start |
| Unreadable or malformed body | `JsonRpcEnvelopeError` → refusal, before any identity work | 400, −32700 / −32600 |
| Identity cannot be resolved | Same refusal for every call | 401 / 403, −32001 / −32003 |
| One call denied | Whole batch refused | −32003, −32601 or −32001 on it, −32005 on the others |
| Quota exhausted | `TooManyRequests` converted | 429, −32029, `Retry-After`, `RateLimit*` |
| Limiter down, `failureMode = "closed"` | `ServiceUnavailable` converted | 503, −32030 |
| Limiter down, `failureMode = "open"` | In-memory fallback, which also applies the weight | Normal response |
| Service unreachable | `BadGateway` converted | 502, −32603 |
| Service answers with an error | Passed through untouched | The service's own answer |

---

## 7. Observability

**Span** `enforce_json_rpc_policy`, following the OpenTelemetry semantic conventions 1.46.0:
`rpc.system.name = "jsonrpc"`, `jsonrpc.protocol.version`, `rpc.status_code` and `error.type` on
refusals, plus `myc.json_rpc.calls`, `myc.json_rpc.rule` and `myc.json_rpc.outcome`. For single
calls only, `jsonrpc.request.id` (cut at 64 characters) and `rpc.method`. The conventions ask that
unknown names stay out of `rpc.method`, so a name matched by a prefix or `*` is recorded as
`_OTHER`, with the original in `rpc.method_original`.

**Log.** One `warn` line per refused **request**, never per call, with service, route, method, rule,
reason, position in the batch, number of calls and the cut, escaped `id`. Allowed requests log at
`debug`.

**Metric** `json_rpc.decisions` (u64 counter, meter `mycelium.json_rpc`), counting calls:

| Label | Values |
|---|---|
| `service`, `route` | from the config |
| `rule` | configured pattern, or `none` |
| `outcome` | `allowed`, `denied` |
| `reason` | `ok`, `method_not_found`, `authentication_required`, `permission_denied`, `rejected_with_batch`, `invalid_request`, `internal_error` (the identity could not be resolved for a gateway failure) |

429 and 503 stay in `rate_limit.decisions`.

---

## 8. Performance and Dependencies

Measured on a development machine with the full strict validation. **These replace the figures
quoted on the issue** (about 126 µs for 512 KB, about 1 ms estimated for 4 MiB):

| Body | Parse time |
|---|---|
| 4 KiB | 11 µs |
| 64 KiB | 0.17 ms |
| 512 KiB | 1.4 ms |
| 4 MiB | 11 ms |

11 ms on an async worker would delay every other request on it, hence `web::block` above 64 KiB.

Measured end to end on 2026-12-24 (release build, `standalone,rate-limit`, one worker, 12 cores,
load generator on the same machine; median of 5 rounds of 10 s, so the figures compare runs and are
not capacity numbers):

| Case | Median | p99 | Requests/s |
|---|---|---|---|
| Route without the block, previous version (T-PERF-03) | 7.79 ms | 10.10 ms | 6175 |
| Route without the block, this version | 7.82 ms | 10.19 ms | 6166 |
| 4 KiB, 50 connections, without the block (T-PERF-04) | 7.81 ms | 10.20 ms | 6170 |
| 4 KiB, 50 connections, with the block | 8.40 ms | 11.01 ms | 5699 |

**T-PERF-05 does not meet its target.** With 20 clients sending 4 MiB bodies, the p99 of another
route rises far more than 2x. The same load on a route **without** the block does the same or worse,
so the cost is moving those bodies, not reading them. It is a known limit, stated in the book chapter
with what to do about it, and it needs the maintainer's agreement:

| p99 of the other route | 1 worker | 8 workers |
|---|---|---|
| No large bodies | 2.2 ms | 1.3 ms |
| 4 MiB on a route without the block | 47 ms | 19 ms |
| 4 MiB on a `jsonRpc` route | 30 ms | 20 ms |

No new runtime dependency. `proptest` 1.12.0 enters as a dev-dependency of `core`. The fuzz target
(`cargo-fuzz`) lives in `fuzz/`, outside the workspace, because it needs nightly.

---

## 9. Delivery

One PR into `develop`, with this spec and design, built in three stages. Each stage is its own set
of commits and passes the gate checks, so the PR can be reviewed stage by stage.

| Stage | Content | Effect on its own |
|---|---|---|
| 1 | Rate limit weight: `core`, Redis, Postgres, migration, deny cache, CI, docs | None: every request still weighs 1 |
| 2 | JSON-RPC in `core`: types, reader, decision, property tests, fuzz target | None: nothing calls it |
| 3 | `Route.json_rpc`, router wiring, boot validation, errors, telemetry, docs, end-to-end | The feature |

`jsonRpc` does not exist as a field until stage 3, and everything merges together, so no release has
half of the protection. In stage 3, moving steps 7 to 12 into `authorize_and_forward_request.rs` is a
separate commit with no logic change.

**Docs.** New chapter `36-json-rpc-routes.md`; updates to `04-configuration`, `06-downstream-apis`,
`13-mcp`, `14-json-rpc`, `17-error-codes`, `26-postgres-only-mode` and `34-rate-limiting`;
`SUMMARY.md`; `po/pt-BR.po`; commented blocks in the three example configs. The new chapter warns
that:

- a mixed batch gets a broader profile (§5.3);
- `perClientIp` should be enabled on gateways with `jsonRpc` routes (D25);
- WebSocket is not covered;
- another route to the same service without `jsonRpc` is not covered either;
- `*` also allows reserved methods such as `rpc.discover`;
- a connection string does not satisfy `authenticated`, and its roles and permissions must equal
  those of the rule;
- answers of an MCP client to requests of the server have no method and are refused;
- refusals made before the body is read keep the common format.

### Rollout

| Moment | What to do |
|---|---|
| Upgrade in postgres-only mode | Apply `20261223_02_rate_limit_weight.sql` **before** the new binary. With a limit configured and no migration, the gateway refuses to boot and names the file. |
| Upgrade with Redis or standalone | Nothing. |
| Old and new instances together | Same keys, same quota. Declare `jsonRpc` only after **every** instance is new: an old one ignores the field and applies only the route's group. |
| Rollback | Before going back to an old binary, set the route's `group` to the strictest among its rules, for the same reason. The SQL function can stay. |

---

## 10. Tests

Every refusal test asserts the status, the exact body, **zero** requests at the fake service and the
recorded reason.

| Layer | Tests |
|---|---|
| `core`, unit | Patterns and precedence in every writing order; the reader against each known trick; every cell of the tables in §4.3; a call that passes only on the merged roles; scoped connection strings; boot validation |
| `core`, property | The reader never panics; an accepted envelope has the same methods and ids as `serde_json::Value`; an allowed batch means every call would pass alone; weight N equals N requests of weight 1 |
| `core`, fuzz | 10 minutes on the reader before asking for review; findings become fixed cases |
| Limiter backends | One weighted sequence with the same result in memory, Redis and Postgres; old and new SQL functions sharing a quota; deny cache by weight |
| Router, in process | SHA-256 on both sides; 408, 413, 415; anonymous probing compared byte for byte; the headers of §5.3 for single, homogeneous and mixed; notifications; retries; MCP loopback; quota spent and not spent; 429 and 503 |
| Unchanged behaviour | `responses_without_limits_match_the_golden_file` with its file untouched |
| End to end | Real gateway plus `test/downstream_service` with a `POST /rpc`, in the three build modes; two instances sharing one quota; a scoped connection string |

Before review, the main protections are broken on purpose (merged-roles check, no
`deny_unknown_fields`, body serialized again, weight fixed at 1, quota before policy) to confirm
that a test fails for each. Live tests run with `MYC_TEST_REQUIRE_LIVE=1`, so none is skipped in
silence.

---

## 11. Tech Decisions

| Decision | Choice | Rationale |
|---|---|---|
| Parser | `serde_json` with a strict visitor | Fast enough (§8) and already a dependency. |
| Where the reader lives | `core` | Pure, and reachable by property tests and fuzzing. |
| Mixed batches | One identity, one decision per call | Allows users with several roles without letting a call ride on another. |
| `x-mycelium-security-group` | Group used to resolve the identity | Describes the profile actually sent. No SDK reads it. |
| Identity failure | Same answer for every call | Different answers would show which methods have rules. |
| Weighted SQL | New function name, not an overload | Unambiguous boot check; old instances keep working during a rollout. |
| Internal `ports/api` RPC types | Not reused | Lenient by design (§3). |

---

## 12. Risks and Assumptions

| ID | Risk or assumption | Containment, or sign that it is wrong |
|---|---|---|
| R1 | Reading before authentication costs memory and CPU (D25) | 4 MiB ceiling, deadline, refusal on `Content-Length`, `web::block`, `perClientIp` recommended |
| R2 | The service reads the JSON differently from the gateway | Only envelopes with a single reading pass, and the bytes are the same |
| R3 | Broader profile on mixed batches | Documented; the security group header says how the profile was resolved |
| R4 | Another PR takes `MYC00062` or the migration number | Checked right before each merge. On 2026-12-23, `develop` uses codes up to `MYC00059` |
| R5 | Connection strings scoped to an account (#282) change how the profile is narrowed | The JSON-RPC path resolves connection strings through the same function as common routes (§4.7), so a filter added there applies to both |
| R6 | The live Redis tests share one database and one of them flushes the script cache (#314) | The flush test runs alone in `rate_limit_redis_script_flush.rs`; `cargo test` runs one binary at a time |
| A1 | 64 KiB is the right threshold for `web::block` | Latency of other routes rises under 32–64 KiB bodies: lower it |
| A2 | Real clients do not send fractional ids | A client report: accept numbers and echo the original text |
| A3 | `gatewayTimeout` (60 s by default) is enough to receive 4 MiB | Legitimate 408s in the log: add a field of its own |
| A4 | `jsonrpc.*` attribute names are stable | They are still marked as in development; the names live in one file |
