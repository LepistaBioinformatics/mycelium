# JSON-RPC Routes

A route normally sees one HTTP request and applies one security group to it.
A JSON-RPC service puts every operation behind one URL and names it in the
body, so one group would have to fit them all. With a `jsonRpc` block the
gateway reads the method name and decides for each call.

Use it for services that speak JSON-RPC 2.0 over HTTP `POST`, MCP servers
included. It is not the gateway's own [JSON-RPC Interface](./14-json-rpc.md).

## Example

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

Write the block inline, as above. A `[service-01.path.jsonRpc]` table, a block
outside a route or a misspelled `jsonRpc` stops the gateway, because the block
would be ignored.

| Field | Default | Meaning |
|---|---|---|
| `methods` | required | The rules, at least one |
| `methods[].method` | required | A method name or a pattern |
| `methods[].group` | the route's `group` | The [security group](./06-downstream-apis.md#choosing-a-security-group) of the method |
| `maxBatchSize` | `50` | Calls in one request (1 to 1000) |
| `maxBodyBytes` | `524288` | Body size in bytes (1 to 4194304) |

The route must have `methods = ["POST"]` and cannot set `identitySource`. A
`protectedByRoles` rule, own or inherited, needs at least one role. Roles named
only in rules are created at start, like the ones named by routes. Any mistake
in the block stops the gateway with a message naming the service, the route and
the rule.

Keep the route's `group` at the strongest level the calls inherit.

## How names are matched

- `user.get` matches that name only.
- `user.*` matches every name that starts with `user.`. The `*` goes alone or
  at the end, right after one of `.` `/` `:` `-` `_`.
- `*` matches every name, reserved ones such as `rpc.discover` included.

The most specific rule wins (exact name, then the longest prefix, then `*`),
whatever the order they were written in. Names are case sensitive. A call
without a rule is refused.

A method name has 1 to 256 printable ASCII characters.

## What the gateway accepts

The request needs `Content-Type: application/json` or `application/json-rpc`,
with UTF-8 as the only charset, and no compression. The body is a call object
or a batch. It is refused when it can be read in more than one way: repeated
or unknown members, a fractional `id`, `params` that is not an object or an
array, or text after the JSON.

An accepted body reaches your service byte for byte.

## Batches

A batch passes whole or not at all. Each call is checked against its own rule,
so two roles required by two calls must both be held. When one call is refused,
none is forwarded: the refused one carries its own error and the others
`-32005`. The HTTP status is the one of the first refused call.

Each call, notifications included, spends one unit of the
[rate limit](./34-rate-limiting.md). `maxBatchSize` cannot be larger than the
`burst` of any limit of the route, and `burst` defaults to `requests`: a route
limited to fewer than 50 requests has to set `maxBatchSize`.

## Errors

Refusals are JSON-RPC errors, except the ones made before the body is read: a
method other than `POST` (`405`), a source that is not allowed and the
[`perClientIp`](./34-rate-limiting.md#per-client-ip-barrier) barrier (`429`)
keep the common gateway format. The JSON-RPC ones look like this:

```json
{"jsonrpc":"2.0","id":7,"error":{"code":-32003,"message":"Permission denied","data":{"code":"MYC00066"}}}
```

| Situation | HTTP | Code | Native code |
|---|---|---|---|
| Not JSON | 400 | -32700 | `MYC00062` |
| Not a valid call or batch, or batch over the limit | 400 | -32600 | `MYC00063` |
| Body took too long | 408 | -32600 | `MYC00063` |
| Body too large | 413 | -32600 | `MYC00063` |
| Wrong content type, or compressed | 415 | -32600 | `MYC00063` |
| Method without a rule | 404 | -32601 | `MYC00064` |
| No valid sign-in | 401 | -32001 | `MYC00065` |
| Not allowed | 403 | -32003 | `MYC00066` |
| Refused with another call of the batch | that call's | -32005 | `MYC00067` |
| Rate limit exceeded | 429 | -32029 | `MYC00046` |
| Rate limit unavailable | 503 | -32030 | `MYC00047` |
| Gateway failure or unreachable service | 500 / 502 | -32603 | `MYC00068` |

A batch is answered with a list in request order, holding the calls that have
an `id`. A request made only of notifications gets the status and an empty
body. Failures before the body is read as JSON-RPC get one object with
`id: null`. A failure to identify the caller, a `429`, a `503` or a gateway
failure is the same for every call, public ones included.

An anonymous caller gets the same answer for a protected method and for one
that does not exist.

## Headers your service receives

The identity is resolved once, for the strongest level among the calls.

| Calls | Identity sent | `x-mycelium-security-group` |
|---|---|---|
| Only `public` | none | `"public"` |
| Strongest is `authenticated` | `x-mycelium-email` | `"authenticated"` |
| Strongest is `protectedByRoles` | `x-mycelium-profile`, filtered to all the roles asked | `{"protectedByRoles":[...]}` |
| Any `protected` | `x-mycelium-profile`, not filtered by role | `"protected"` |

> **Filter the profile per method.** In a mixed batch your service receives a
> profile wider than one of the calls needs. If you authorize from the profile,
> apply the SDK filters for each method (`with_roles`, `on_tenant`, ...) instead
> of trusting the whole profile. `x-mycelium-email` is not sent along with a
> profile; the signed-in address is the first of the profile's `owners`.

A connection string satisfies `protected` and `protectedByRoles`, not
`authenticated`, as on other routes. When the string is limited to roles, one of
them must be the role the rule asks for, with the same permission: a `write`
string does not open a rule that asks for `read`.

## Before you deploy

- The body is read before the caller signs in. Set
  [`perClientIp`](./34-rate-limiting.md#per-client-ip-barrier) on gateways with
  `jsonRpc` routes.
- `maxBodyBytes` far above the default delays the other routes while large
  bodies arrive. Raise it only with `perClientIp` set and more than one
  `serviceWorkers`.
- JSON-RPC over WebSocket is not covered.
- MCP servers that ask the client something (sampling, elicitation, roots) do
  not work behind a `jsonRpc` route: the answer of the client names no method,
  so there is no rule to check and it gets `400`.
- A service also registered on another route without `jsonRpc` stays reachable
  through it with no per-method check.
- Add `jsonRpc` only after **every** gateway instance runs a version that knows
  it. An older one ignores the block and applies the route's group alone. The
  same happens after a rollback.
- On PostgreSQL, apply `20261223_02_rate_limit_weight.sql` before upgrading a
  gateway that declares rate limits.

## Observing decisions

Each request has a span `enforce_json_rpc_policy` with the OpenTelemetry RPC
attributes (`rpc.method` only for names matched exactly, `_OTHER` otherwise)
and `myc.json_rpc.calls`, `myc.json_rpc.rule` and `myc.json_rpc.outcome`.

A refused request writes one `warn` line, whatever the size of the batch.

The counter `json_rpc.decisions` (meter `mycelium.json_rpc`) counts calls, with
the labels `service`, `route`, `rule` (the pattern, or `none`), `outcome`
(`allowed`, `denied`) and `reason` (`ok`, `method_not_found`,
`authentication_required`, `permission_denied`, `rejected_with_batch`,
`invalid_request`, `internal_error`).
