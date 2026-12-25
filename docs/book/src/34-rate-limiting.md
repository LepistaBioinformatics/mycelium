# Rate Limiting

The gateway can limit how often a caller reaches a route, a service, or the
gateway as a whole. Limits are declared in the TOML configuration, enforced
before the request reaches the downstream service, and reported to the caller
through standard `RateLimit*` headers.

Nothing is enforced unless a limit is declared. A gateway without
`[api.rateLimit]` or a `rateLimit` entry opens no connection, pool or sweeper
for it, and behaves exactly as before.

## Concepts

- **Policy**: `requests` per `periodSecs`, with an optional `burst` (default:
  `requests`). The rate is `requests / periodSecs`; `burst` is how many calls
  may go through at once before the rate applies.
- **Route limit**: a `rateLimit` on a `[[service.path]]` entry.
- **Service limit**: a `rateLimit` on a `[service]` entry. It is the budget of
  the whole service, shared by its routes.
- **Default**: `api.rateLimit.default`, the budget of a service that declares
  no `rateLimit` of its own.
- **Ceiling**: `api.rateLimit.max`, applied to every limit. A policy above the
  ceiling is lowered to it and the gateway logs a warning at boot.
- **Per-client-IP barrier**: `api.rateLimit.perClientIp`, counted for every
  call that reaches the router, before routing and before login.
- **Shadow mode**: a limit that is measured but never rejects. Set
  `shadow = true` on a policy, or `mode = "shadow"` for the whole gateway.

A request is checked against every limit that applies to it. The route limit
and the service limit are checked together and either one can refuse the
request. When several limits refuse, the reported wait is the longest one.
A refused request consumes nothing from any of them.

## Build

Rate limiting is the Cargo feature `rate-limit`. It is part of the default
features, so `cargo build -p mycelium-api` includes it. When a mode is selected
explicitly, add the feature to the list:

```bash
cargo build --release --no-default-features --features postgres-only,rate-limit -p mycelium-api
cargo build --release --no-default-features --features standalone,rate-limit -p mycelium-api
```

A build without the feature refuses to start when `[api.rateLimit]` or a
`rateLimit` entry is declared, instead of running with the limits silently off.

## Declaring limits

```toml
[api.rateLimit]
max = { requests = 1000, periodSecs = 60 }
default = { requests = 300, periodSecs = 60 }
perClientIp = { requests = 600, periodSecs = 60 }

[api.services]

[[service-01]]
host = "localhost:8083"
healthCheckPath = "/health"
rateLimit = { requests = 300, periodSecs = 60 }

[[service-01.path]]
group = "protected"
path = "/export/*"
methods = ["GET"]
rateLimit = { requests = 100, periodSecs = 60, burst = 10 }

[[service-01.path]]
group = "public"
path = "/health"
methods = ["GET"]
rateLimit = "unlimited"
```

In this example `/export/*` is limited by its own policy and by the service
budget. `/health` stays out of the service budget, and only the `max` ceiling
applies to it.

Every key is validated when the gateway starts. A typo such as `period = 60`
or an out-of-range value stops the boot and names the field.

### Reference

| Key | Default | Meaning |
|---|---|---|
| `mode` | `"enforce"` | `"enforce"` or `"shadow"` (measure only) |
| `max` | none | Ceiling of every limit. Cannot be shadow |
| `default` | none | Budget of a service without `rateLimit` |
| `perClientIp` | none | Barrier counted before routing and login |
| `keyPrefix` | `"myc:rl"` | Prefix of the stored keys (`[a-z0-9:_-]`, up to 32 characters) |
| `ipv6PrefixLength` | `64` | IPv6 bits kept from a client address (32 to 128) |
| `headers` | `"draft"` | `"draft"` for `RateLimit*` headers, `"none"` for none |
| `failureMode` | `"open"` | `"open"` or `"closed"`, see [Failures](#failures) |
| `backendTimeoutMs` | `100` | Time allowed to the store per decision (1 to 5000) |

A route may also set `rateLimit = "unlimited"`, which keeps it out of its
service's budget. `"unlimited"` is not accepted on a service or on `max`.

## Who is counted

Each limit counts one subject, chosen from the caller's identity:

| Caller | Counted by |
|---|---|
| Known account (profile) | its account id |
| Known e-mail (token without profile) | its e-mail, lowercased |
| Anything else | its client IP |

The client IP is taken from the trusted-proxy rules (`[api] trustedProxies`
and `trustedProxyHeader`). A forwarded header from an untrusted peer is
ignored, so a client cannot choose the address it is counted under. IPv6
addresses are grouped by their first `ipv6PrefixLength` bits (default `/64`),
because one customer usually owns a whole subnet.

Subjects are never stored in clear. The stored key carries an HMAC of the
subject, keyed from the connection-string secret of the primary version
(`core.accountLifeCycle.hmacPrimaryVersion`). Rotating that version resets the
counters once, since the tags change.

## Keys and where the counts live

Each limit is stored under a key that has the service name, the route
fingerprint (for route limits), the subject tag, the key version and the
policy. No UUID, e-mail or IP appears in the key.

| Mode | Backend | Shared by replicas | Survives a restart |
|---|---|---|---|
| full | Redis | yes | yes |
| postgres-only | `rate_limit_state` table (Postgres) | yes | yes |
| standalone | process memory | no | no |

Standalone is a single process, so each process is its own budget there.

## How a decision is made

The gateway uses GCRA (generic cell rate algorithm). It keeps one timestamp
per subject and limit and never resets a counter at a window edge, so a
caller cannot send twice the limit by timing calls around a boundary.

Every lock of one request is evaluated in a single atomic step. The step
writes only when no enforced limit refuses, so a request refused by the route
limit does not use up the service budget.

## Responses

A request that passes gets the draft headers, one item per enforced limit:

```text
RateLimit-Policy: "myc-route";q=100;w=60, "myc-service";q=300;w=60
RateLimit:        "myc-route";a=37, "myc-service";a=212
```

- `q` is the policy's `requests`, `w` is its `periodSecs`, `a` is the quota
  left in the current window.
- Shadow limits never appear, so a caller cannot tell a shadow run apart.
- 3xx responses carry no `RateLimit*` headers.
- Headers the downstream service sends are kept.

A refused request gets `429 Too Many Requests`:

```json
{
  "msg": "TooManyRequests",
  "status": 429,
  "message": "Rate limit exceeded.",
  "code": "MYC00046"
}
```

with a `Retry-After` header in whole seconds (rounded up, never `0`) and the
`RateLimit*` headers. See [Error Codes](./17-error-codes.md).

Retries made by the gateway ([Downstream APIs](./06-downstream-apis.md)) are
not counted again: one incoming call uses one unit of each limit.

## Failures

The store can be slow or unreachable. The gateway protects itself in layers:

1. **Deny cache**: a refusal is remembered for its wait, so callers that keep
   hitting a limit do not each cost a store round trip.
2. **Timeout**: each call to the store is bounded by `backendTimeoutMs`.
3. **Circuit breaker**: after five consecutive failures the store is not
   called for five seconds, then a single probe decides whether to resume.
4. **Fallback**: the process's own in-memory limiter answers instead.

What happens when the store cannot answer is set by `failureMode`:

- `"open"` (default): the request goes through and is limited by the local
  in-memory limiter. Each replica counts alone during the outage, so the real
  limit can be up to the number of replicas times the configured one.
- `"closed"`: the request is refused with `503 Service Unavailable` and
  `MYC00047`, and nothing reaches the downstream service.

Nothing in this path can crash the gateway: errors become logs, metrics and
the fallback.

## Shadow mode

Shadow mode runs every check, updates the counters, and records what would
have been refused, but never refuses and never sends the `RateLimit*` headers.
Use it to calibrate a limit against real traffic before enforcing it:

```toml
[api.rateLimit]
mode = "shadow"
```

or per policy, `rateLimit = { requests = 60, periodSecs = 60, shadow = true }`.
A shadow limit never blocks an enforced one: in a mixed setup the enforced
limits decide and the shadow ones only record.

## Per-client-IP barrier

`perClientIp` is counted for every call that reaches the router, before the
route is matched and before any login. It catches floods that never log in.
Calls to the gateway's own administration API, to `/mcp`, to `/auth/*` and to
the public endpoints are not routed through it and are not counted by it.

A call that fails at login (401 or 403) still spends the `perClientIp` budget,
but not the route or service budgets, so a wrong password cannot exhaust a
service for its user.

## JSON-RPC batches

On a [JSON-RPC route](./36-json-rpc-routes.md) each call of a batch,
notifications included, spends one unit of the route and service budgets.
A batch of 5 costs the same as 5 single calls, and is refused whole when the
budget left is smaller. The `burst` of every limit of the route has to be at
least its `maxBatchSize`, shadow limits included, or the gateway refuses to
start.

`perClientIp` counts HTTP requests: a batch counts as 1. Requests refused by
the method rules spend only that barrier.

## MCP tool calls

Tool calls made through [AI Agent Integration (MCP)](./13-mcp.md) go through
the router again. They are counted against the real client IP and the real
route. The gateway passes the caller's address to its own MCP handler over a
loopback call, protected by a secret that exists only in that process, so a
client cannot forge it.

## Metrics

| Instrument | Type | Labels |
|---|---|---|
| `rate_limit.decisions` | counter | `scope` (`client_ip`, `route`, `service`), `outcome` (`allowed`, `limited`, `shadow_limited`), `source` (`backend`, `deny_cache`, `fallback`), `service`, `route`, `backend` |
| `rate_limit.backend.duration` | histogram (s) | `backend`, `result` (`ok`, `timeout`, `error`) |
| `rate_limit.breaker.transitions` | counter | `backend`, `to` (`open`, `closed`) |

Labels never carry an e-mail, an IP, an account id, a tag or a key. The
access log line of each request gets `rate_limit=<outcome>`.

## Calibration

1. Start in shadow mode and watch `rate_limit.decisions` with
   `outcome="shadow_limited"` for a day of real traffic.
2. Pick the policy so that legitimate peaks stay under it.
3. Set `max` for the most any single policy should ever allow.
4. Switch to enforce mode, and watch `rate_limit.backend.duration` and
   `rate_limit.breaker.transitions` to be sure the store keeps up.

For high traffic prefer full mode: Redis answers in a single round trip
per decision, while postgres-only spends a database transaction on each.
