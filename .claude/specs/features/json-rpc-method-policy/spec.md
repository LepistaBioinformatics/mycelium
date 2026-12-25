# Feature Spec: Per-method policy for downstream JSON-RPC services (#144)

**Issue:** LepistaBioinformatics/mycelium#144
**Scope:** Large: `core`, `lib/http_tools`, `adapters/kv_db`, `adapters/postgres_kv`,
`adapters/diesel_postgres` (SQL), `ports/api`, `test/downstream_service`, `settings/`, `docs/book`,
CI. Ships as one PR into `develop` (see `design.md` §9).
**Status:** Developed, awaiting maintainer approval of this spec and of the code. The direction was approved on the issue thread on
2026-12-23.
**Branch:** `feat/144` (from `develop` at `32475e1e`, 11.1.0)
**Docs:** `design.md`, `tasks.md`

> No commits, pushes or PRs by the implementer. All work stays uncommitted until the user tests it
> manually and approves (`.claude/rules/commit-validation.md`). No code before this spec is
> approved.

---

## Problem Statement

A JSON-RPC service receives every call on one path, as a `POST`, with the action named in the body.
The router decides access from the path and the HTTP method only, so on such a service it can only
allow everything or nothing: `user.get` and `user.delete` get the same rule. Services that expose
JSON-RPC cannot use the access control that REST services get from the gateway.

Verified baseline (`32475e1e`):

- Route matching is by path only, and two routes matching one path are an error
  (`adapters/mem_db/src/repositories/routes_read.rs`). One route per method is not possible.
- `check_security_group` (`ports/api/src/router/check_security_group.rs`) reads only
  `route.security_group`, and injects it as `x-mycelium-security-group`.
- `buffer_payload` (`ports/api/src/router/buffer_request_body.rs`) already holds a body in memory
  for Telegram routes and for retries, with a fixed 512 KB cap and no deadline.
- `GatewayError` (`lib/http_tools/src/responses.rs`) has one JSON body format, which is not
  JSON-RPC.
- The rate limiter counts one unit per HTTP request; nothing expresses a heavier request
  (`core/src/domain/dtos/rate_limit/gcra_parameters.rs`).
- `propagate_declared_roles_to_storage_engine` creates at boot only the roles named in
  `route.security_group`.

## Goals

- [x] Operators can say, method by method, who may call what on a JSON-RPC route.
- [x] The downstream service receives exactly the bytes the client sent.
- [x] The gateway and the service always see the same method: anything ambiguous is refused.
- [x] A batch never gives a call more access than that call has alone.
- [x] Clients get every gateway error on these routes as a JSON-RPC error.
- [x] Routes without the new block see no change at all.

## Out of Scope

| Item | Reason |
|---|---|
| Rate limits per method | Agreed on the issue. Limits stay per route and per service. |
| JSON-RPC over WebSocket | Agreed on the issue. The docs state that the policy does not cover it. |
| "Always HTTP 200" option | Added only if a concrete client needs it. |
| One MCP tool per JSON-RPC method, and protecting MCP tools by name | Later iteration. |
| Forwarding only the allowed calls of a batch | Needs a rewritten payload (D9). |
| Answers of an MCP client to requests of the server (sampling, elicitation, roots) | They name no method, so there is no rule to check. They are refused, and the docs say so. |
| Decompressing request bodies | The gateway does not do it today; compressed bodies are refused (D8). |
| A signed header naming the allowed method | The service receives the same payload the gateway checked. |
| Rules written in an expression language | Not needed for the protection to work. |
| SDK and webapp changes | The `x-mycelium-profile` contract does not change, and no webapp code reads the `Route` schema. |
| Changes to routes without `jsonRpc` | They keep today's behaviour (JRPC-01). |

---

## Decisions

Dates refer to the issue thread. "Spec" marks a decision first written down here.

| ID | Decision | Source |
|---|---|---|
| D1 | The policy is an optional inline `jsonRpc = {...}` block on the existing route. | 2026-12-11 |
| D2 | A `jsonRpc` route accepts `POST` only. CORS preflight is answered before the router and keeps working. | 2026-12-11 |
| D3 | Each method rule may have its own `group`; without one it inherits the route's. | 2026-12-11 |
| D4 | A rule is an exact name, a prefix ending in a separator plus `*`, or `*`. The most specific wins (exact, longest prefix, `*`) whatever the order. A repeated pattern is a boot error. | 2026-12-11 |
| D5 | Method names and patterns are printable ASCII, 1 to 256 characters. | 2026-12-11 |
| D6 | A method with no rule is denied. Allowing everything takes an explicit `*`. | 2026-12-11 |
| D7 | Strict reading: a body that can be read in more than one way is refused. | 2026-12-11 |
| D8 | Compressed bodies and other content types are refused with 415. | 2026-12-11 |
| D9 | The gateway forwards the received bytes. It never rewrites, reformats or trims them. | 2026-12-11 |
| D10 | `maxBodyBytes` defaults to 512 KiB with a 4 MiB ceiling. | 2026-12-14 |
| D11 | The body must arrive within `gatewayTimeout`, otherwise 408. | Spec |
| D12 | A batch is all or nothing: one denied call rejects it whole and nothing reaches the service. | 2026-12-11 |
| D13 | Batches may mix groups. Identity is resolved once, for the strongest need; each call is then checked in memory against its own rule, never against the merged roles. | 2026-12-23 |
| D14 | `x-mycelium-profile` is resolved for the strongest need, and `x-mycelium-security-group` carries the group used to resolve it. The same holds for a single call and a homogeneous batch. | 2026-12-23 |
| D15 | `maxBatchSize` defaults to 50, up to 1000. | 2026-12-11 |
| D16 | Notifications never get a response object. A refusal with nothing to answer is a status with an empty body. | 2026-12-11 |
| D17 | A connection string scoped to some roles never opens a method that requires another role. | Spec |
| D18 | Refusals are JSON-RPC errors with a meaningful HTTP status. Once the gateway treats a request as JSON-RPC, every error it produces uses that format. | 2026-12-11, 2026-12-14 |
| D19 | An unknown method is revealed (404) only after a valid login, except when every rule on the route is public. | 2026-12-14 |
| D20 | Messages are constant. Patterns, roles and internal details go to the log only. | 2026-12-11 |
| D21 | Rate limit refusals also use the JSON-RPC format, with the same status and headers. | 2026-12-14 |
| D22 | A batch of N calls costs N. The weight ships in this same phase, in the three limiter backends. | 2026-12-14, 2026-12-23 |
| D23 | Boot fails when a full batch cannot fit an applicable `burst`. | 2026-12-14, 2026-12-23 |
| D24 | A call denied by the policy spends no route or service quota. `perClientIp` still counts every HTTP request. | 2026-12-14 |
| D25 | Reading the body before authentication is an **accepted risk**: the group depends on the method. It is bounded by D10 and D11 and by refusing on `Content-Length`; the docs recommend `perClientIp` on these routes. | 2026-12-14 |
| D26 | Any configuration mistake stops the boot and names the service, route and rule. Other spellings of `jsonRpc` are accepted, so a typo never turns the protection off in silence. | 2026-12-11, Spec |
| D27 | `jsonRpc` and `identitySource` on one route is a boot error. | 2026-12-11 |
| D28 | Always compiled, with no new Cargo feature and no new runtime dependency. The rate limit parts follow the existing `rate-limit` feature. | 2026-12-14 |
| D29 | Metrics are labelled by the configured pattern, never by the name the client sent. | 2026-12-11 |

### Changes from the issue thread

Points where this spec completes or corrects what was posted, for the reviewer's attention:

1. **Parse times.** The thread quoted about 126 µs for 512 KB and about 1 ms (estimated) for 4 MiB.
   With the full strict validation the measured times are higher: see `design.md` §8. The ceiling
   stays at 4 MiB, but larger bodies are parsed off the async workers.
2. **D11 and D17 are new.** The thread bounded the size of the body, not the time to send it, and
   did not cover connection strings.
3. **Role check per call.** The thread mentioned `profile.with_roles(...)`. That filter compares the
   role name only, so the check compares role **and** permission, as the database filter does.
4. **Codes for the remaining errors.** 408, 413 and 415 use `-32600`; failures of the gateway or the
   service use `-32603`.
5. **Metric name.** `json_rpc.decisions`, following `rate_limit.decisions`, instead of
   `router.jsonrpc.decisions`.

---

## Requirements

### Configuration

- **JRPC-01** Routes MAY declare `jsonRpc`. WHEN a route does not THEN it SHALL behave
  byte-for-byte as before: no buffering, no parsing, no new header. (D1)
- **JRPC-02** WHEN a `jsonRpc` route declares `methods` other than exactly `["POST"]` (including
  `ALL` and `WRITE`) THEN boot SHALL fail. (D2)
- **JRPC-03** Each rule SHALL have a `method` and MAY have a `group`; without one the route's group
  SHALL apply. (D3)
- **JRPC-04** `method` SHALL be an exact name, a prefix ending in `.`, `/`, `:`, `-` or `_` followed
  by `*`, or `*` alone. (D4)
- **JRPC-05** The exact rule SHALL win over prefixes, the longest prefix over shorter ones, and `*`
  SHALL come last, regardless of writing order. A repeated pattern SHALL fail the boot. (D4)
- **JRPC-06** Names and patterns SHALL be printable ASCII (`0x21` to `0x7E`), 1 to 256 characters.
  (D5)
- **JRPC-07** `maxBodyBytes` SHALL default to 524288 (1 to 4194304) and `maxBatchSize` to 50
  (1 to 1000). A value outside the range SHALL fail the boot. (D10, D15)
- **JRPC-08** Boot SHALL also fail on an empty rule list, an empty `protectedByRoles` (own or
  inherited), an unknown field in the block, `identitySource` on the same route, or a
  `maxBatchSize` above the `burst` of any applicable route or service limit. (D23, D26, D27)
- **JRPC-09** `jsonrpc`, `jsonRPC`, `json_rpc` and `json-rpc` SHALL be accepted as `jsonRpc`. A block
  that would be ignored (another misspelling, the table form, outside a route) SHALL stop the boot.
  (D26)
- **JRPC-10** Roles named in method rules SHALL be created at boot, like the roles of routes. (D3)

### Reading the body

- **JRPC-11** WHEN `Content-Encoding` is present and is not `identity` THEN the answer SHALL be 415.
  (D8)
- **JRPC-12** There SHALL be exactly one `Content-Type`, `application/json` or
  `application/json-rpc`, and a `charset`, when given, SHALL be `utf-8`; otherwise 415. (D8)
- **JRPC-13** WHEN `Content-Length` is above `maxBodyBytes` THEN the answer SHALL be 413 with
  nothing read. Without a `Content-Length`, reading SHALL stop at the limit and answer 413. (D10,
  D25)
- **JRPC-14** WHEN the body has not arrived in full within `gatewayTimeout` seconds THEN the answer
  SHALL be 408. (D11)
- **JRPC-15** The reader SHALL require `jsonrpc` equal to `"2.0"` and SHALL refuse repeated or
  unknown members, `params` that is not an object or array, an `id` that is not a string, integer or
  null, trailing data and a byte order mark. (D7)
- **JRPC-16** A batch SHALL be a non-empty array of objects with at most `maxBatchSize` items;
  reading SHALL stop at the first item above it. (D15)
- **JRPC-17** The bytes sent to the service SHALL be exactly the bytes received, retries included.
  (D9)

### Decision

- **JRPC-18** A method with no matching rule SHALL be denied. (D6)
- **JRPC-19** Identity SHALL be resolved at most once per request, for the strongest need:
  `protected`, then `protectedByRoles` (union of the roles), then `authenticated`, then `public`.
  (D13)
- **JRPC-20** Each call SHALL be checked against its own rule and never against the merged roles,
  for single calls too. Staff and managers SHALL pass role rules as they do today. (D13)
- **JRPC-21** WHEN any call is denied THEN the whole batch SHALL be denied and nothing SHALL reach
  the service. (D12)
- **JRPC-22** WHEN the caller has no valid login THEN an unknown method and a protected method SHALL
  get the same answer. 404 SHALL appear only after a valid login, or on a route whose rules are all
  public. (D19)
- **JRPC-23** A role-scoped connection string SHALL NOT open a method that requires a role outside
  its scope, whatever roles its owner has, staff included. (D17)

### Responses and headers

- **JRPC-24** From the moment the router starts reading the body of a `jsonRpc` route, every error
  the gateway produces SHALL be a JSON-RPC error with the status and codes of the table below. (D18)
- **JRPC-25** Calls without `id` SHALL NOT get a response object. WHEN no call has an `id` THEN the
  refusal SHALL be the status with an empty body. (D16)
- **JRPC-26** Messages SHALL be constant and SHALL NOT name patterns, roles, services or internal
  errors. (D20)
- **JRPC-27** `x-mycelium-profile` SHALL be resolved for the strongest need, and
  `x-mycelium-security-group` SHALL carry the group used to resolve it, not the route's. (D14)

| Situation | HTTP | JSON-RPC | `error.data.code` |
|---|---|---|---|
| Not valid JSON | 400 | −32700 | `MYC00062` |
| Valid JSON, wrong shape; empty or oversized batch | 400 | −32600 | `MYC00063` |
| Body too slow / too large / wrong type or encoding | 408 / 413 / 415 | −32600 | `MYC00063` |
| Method with no rule | 404 | −32601 | `MYC00064` |
| No valid login | 401 | −32001 | `MYC00065` |
| No permission | 403 | −32003 | `MYC00066` |
| Rejected with another call of the batch | that of the batch | −32005 | `MYC00067` |
| Quota exhausted | 429 | −32029 | `MYC00046` |
| Rate limiter unavailable | 503 | −32030 | `MYC00047` |
| Gateway failure / service unreachable | 500 / 502 | −32603 | `MYC00068` |

The status of a batch is that of its first denied call, in request order, notifications included.

### Rate limit

- **JRPC-28** A batch of N calls SHALL spend N units of each applicable limit, notifications
  included, with the same result in memory, Redis and Postgres. (D22)
- **JRPC-29** A request refused by the method policy SHALL NOT spend route or service quota. (D24)
- **JRPC-30** 429 and 503 SHALL be JSON-RPC errors on these routes and SHALL keep `Retry-After` and
  the `RateLimit*` headers they have today. (D21)
- **JRPC-31** A refused batch SHALL NOT make the local deny cache refuse a lighter request that
  still fits. (D22)

### Operations and engineering

- **JRPC-32** The gateway SHALL emit a span following the OpenTelemetry JSON-RPC conventions, one
  log line per refused request (method, rule, reason) and a decision counter with no
  client-provided label. (D29)
- **JRPC-33** Reading and deciding a 4 KiB request SHOULD add at most 50 µs (median). Routes without
  the block SHALL have no added cost.
- **JRPC-34** There SHALL be no new runtime dependency and no new Cargo feature. (D28)
- **JRPC-35** The book SHALL gain a JSON-RPC routes chapter and updates to the related chapters, in
  English and pt-BR; the three example configs and the error code page SHALL be updated.
- **JRPC-36** Retries, MCP, the SDKs and the webapp SHALL keep working without changes.

---

## User Stories

### P1: Access control per method ⭐ MVP

**User Story:** As an operator, I want each JSON-RPC method to have its own access rule, so that
reading and deleting users are not the same permission.

**Acceptance Criteria:**
1. WHEN `user.get` inherits `protected` and `user.delete` requires `admin` THEN a caller without
   `admin` SHALL get through on the first and 403 / `-32003` on the second.
2. WHEN a method matches no rule THEN a logged-in caller SHALL get 404 / `-32601`.
3. WHEN an anonymous caller probes an existing protected method and a missing one THEN both answers
   SHALL be identical, byte for byte, apart from the `id` each request sent.
4. WHEN a request is allowed THEN the SHA-256 of the body received by the service SHALL equal that
   of the body sent by the client.

**Independent Test:** in-process HTTP tests with a fake downstream that records bytes and headers.

### P1: Batches ⭐ MVP

**User Story:** As a client developer, I want to send calls with different access rules in one
batch, so that I do not have to split requests I am allowed to make.

**Acceptance Criteria:**
1. WHEN an admin+reader batch comes from a caller who holds both roles THEN it SHALL be forwarded.
2. WHEN one call passes only on the merged roles and fails its own rule THEN the batch SHALL be
   denied: `-32003` on that call, `-32005` on the others, and zero requests at the service.
3. WHEN a batch is forwarded THEN the headers SHALL match `design.md` §5.3 for a single call, a
   homogeneous batch and a mixed batch.

**Independent Test:** the same harness, with a caller holding only `reader` and one holding both.

### P1: Batches and quota ⭐ MVP

**User Story:** As an operator, I want a batch to cost what its calls cost, so that batching is not
a way around the rate limit.

**Acceptance Criteria:**
1. WHEN a batch of 5 passes THEN 5 units SHALL be spent, in the three backends.
2. WHEN `maxBatchSize` is above an applicable `burst` THEN the gateway SHALL refuse to boot.
3. WHEN a request is refused with 400, 401, 403 or 404 THEN no route or service unit SHALL be spent.

**Independent Test:** a parity test running one weighted sequence against memory, Redis and
Postgres.

### P2: Safe operation

**User Story:** As an operator, I want mistakes to show up at boot and refusals to be explained, so
that I never run with less protection than I configured.

**Acceptance Criteria:**
1. WHEN a config has several mistakes THEN one message SHALL list them all, each with its service,
   route and rule.
2. WHEN a request is refused THEN one log line SHALL give the method, the rule and the reason.

---

## Edge Cases

- WHEN `METHOD` or a repeated `method` is sent, even with escapes in the key, THEN 400 / `-32600`.
- WHEN a method name is written with JSON escapes (`"\u0061dmin"`) THEN the rule for `admin` SHALL
  apply.
- WHEN a batch item is itself an array THEN 400 / `-32600`.
- WHEN members repeat **inside** `params` THEN the request SHALL pass: they cannot change the
  method.
- WHEN nesting goes above the depth limit of `serde_json` (128) THEN 400 / `-32700`, with no stack
  overflow.
- WHEN `id` is `null` THEN the call SHALL get a response; only a missing `id` is a notification.
- WHEN `id` is fractional THEN the request SHALL be refused.
- WHEN resolving the identity fails THEN every call SHALL get the same refusal, public calls
  included, so the answer does not reveal which methods have rules.
- WHEN a caller uses a connection string on an `authenticated` method THEN it SHALL be refused, as
  on such a route today.
- WHEN the body cannot be read as an envelope THEN the answer SHALL be one object with `id: null`,
  even if the client meant a batch.
- WHEN the request is a `GET` THEN it SHALL get 405 in the common format: it is refused before the
  body is read.
- WHEN the client sends its own `x-mycelium-*` headers THEN they SHALL NOT reach the service, as
  today.
- WHEN the limit applying to the route is in shadow mode THEN the boot check on `burst` SHALL still
  run, because the limit may be enforced later.

---

## Requirement Traceability

| Requirement | Story | Design | Stage | Status |
|---|---|---|---|---|
| JRPC-01 | P1 access | §2.1, §4.6 | 3 | Done |
| JRPC-02..09 | P2 | §4.1, §5.1 | 2, 3 | Done |
| JRPC-10 | P1 access | §4.3 | 3 | Done |
| JRPC-11..14 | P1 access | §4.6 | 3 | Done |
| JRPC-15, JRPC-16 | P1 access | §4.2 | 2 | Done |
| JRPC-17 | P1 access | §2.1, §4.6 | 3 | Done |
| JRPC-18..23 | P1 access, P1 batches | §4.3, §4.7 | 2, 3 | Done |
| JRPC-24..26 | P1 access | §4.5, §5.2 | 3 | Done |
| JRPC-27 | P1 batches | §5.3 | 3 | Done |
| JRPC-28, JRPC-31 | P1 quota | §4.4 | 1, 3 | Done |
| JRPC-29, JRPC-30 | P1 quota | §2.1, §4.5 | 3 | Done |
| JRPC-32 | P2 | §7 | 3 | Done |
| JRPC-33 | — | §8 | 2, 3 | Done |
| JRPC-34 | — | §8 | all | Done |
| JRPC-35 | — | §9 | 1, 3 | Done |
| JRPC-36 | P1 access | §2.1, §10 | 3 | Done |

**Coverage:** 36 requirements, all mapped to the design and developed. What is left is in `tasks.md`.

---

## Success Criteria

- [x] An admin+reader batch passes when every call passes; a batch where one call passes only on the
      merged roles is denied; header contents are asserted for each case.
- [x] The three limiter backends give the same result for the same weighted sequence.
- [x] Boot refuses a `maxBatchSize` that does not fit an applicable `burst`.
- [x] SHA-256 of the body is equal on both sides, for odd spacing, escapes and chunked bodies.
- [x] Without a valid login, existing and missing methods are indistinguishable.
- [x] Property tests hold: an allowed batch means every call has a rule and would pass alone.
- [x] No config with `jsonRpc` ⇒ identical behaviour (existing golden file unchanged).
- [x] Gate checks pass in the three build modes and with `federation`, with no live test skipped;
      docs in English and pt-BR.
