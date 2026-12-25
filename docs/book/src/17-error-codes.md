# Error Codes

Mycelium has a built-in error code registry. Error codes give structured names to domain-specific
errors so that clients can handle them programmatically rather than parsing error message strings.

---

## What error codes are

A Mycelium error code is a short, opaque identifier (e.g. `MYC00023`) paired with a human-readable
message and optional detail text. When a use-case returns a domain error with a code, Mycelium
includes that code in the HTTP response body:

```json
{
  "message": "Account not found.",
  "code": "MYC00023",
  "details": "No account with this ID exists in the requested tenant."
}
```

Clients that need to distinguish between, say, "account not found" and "account archived" can
`switch` on `code` rather than parsing the `message` string.

---

## Native error codes

The built-in (native) error codes are defined in the gateway itself, so they need no
installation step: every listing and lookup serves them straight from the code, ahead of the
custom codes stored in the database. Their message, details and `isInternal` flag always match
the running version.

The CLI command `myc-cli native-errors init`, which used to copy them into the database, is no
longer needed. Native rows it stored earlier are ignored by listings and lookups, so they can
neither duplicate nor contradict the built-in definitions. See [CLI Reference](./18-cli.md).

Profile signing adds three internal codes (see
[Downstream Profile Signature](./27-downstream-profile-signature.md)):

| Code | Meaning |
|---|---|
| `MYC00041` | A profile signing key could not be derived from `core.accountLifeCycle.hmacSecrets` (secret unresolved or self-test failed); the gateway refuses to start |
| `MYC00042` | The profile signature could not be issued for a request; the request is not forwarded |
| `MYC00043` | Invalid verification setting in a Rust downstream service (`GatewayProfileData`): an invalid `MYCELIUM_JWKS_URL`, tolerance or insecure-HTTP switch, a missing audience while `MYCELIUM_JWKS_URL` is set, or an unsafe published key set; requests fail closed |

The TOTP policy (see [Authentication Flows → TOTP policy](./11-authentication-flows.md#totp-policy))
adds one public code:

| Code | Meaning |
|---|---|
| `MYC00044` | TOTP is required for this account: a user whose account type is listed in `[auth.totp] requiredFor` tried to disable TOTP, or to sign in through Telegram. Returned with HTTP `403`. A staff member can reset the TOTP instead |

Per-guest flags (see [Per-guest flags](./15-account-types.md#per-guest-flags)) add two public
codes:

| Code | Meaning |
|---|---|
| `MYC00045` | Invalid guest flag: a permit or deny flag does not match `^[a-z0-9][a-z0-9._:-]{0,63}$`. The message names the first invalid flag and nothing is stored. Returned with HTTP `400` (JSON-RPC `-32602`) |
| `MYC00046` | Rate limit exceeded: the caller went over a route, service, default, `max` or `perClientIp` limit. Returned with HTTP `429`, a `Retry-After` header in whole seconds and the `RateLimit*` headers |
| `MYC00047` | Rate limit backend unavailable: `api.rateLimit.failureMode` is `"closed"` and the store could not answer in time. The request is not forwarded. Returned with HTTP `503` |
| `MYC00048` | Invalid guest flags change: the call mixes `permitFlags` / `denyFlags` with `addPermitFlags`, `removePermitFlags`, `addDenyFlags` or `removeDenyFlags`, names the same flag in the add and the remove list of one kind, sends more than 256 items in one partial list, or sends a flag to remove that is empty or longer than 256 characters. Nothing is read or stored. Returned with HTTP `400` (JSON-RPC `-32602`) |
| `MYC00049` | Guest flags changed since they were read: a guest flag update sent `ifMatch` (or, on REST, an `If-Match` header) that differs from the `flagsEtag` of the guest's current lists. Nothing is written; read the guest again and retry. Returned with HTTP `412` (JSON-RPC `409`) |

Telegram identity linking (see [Alternative IdPs](./10-alternative-idps.md)) adds two public
codes:

| Code | Meaning |
|---|---|
| `MYC00050` | Telegram identity already linked: the account already has a Telegram identity, or the Telegram id is linked to another account. Nothing is written. Returned with HTTP `409` (JSON-RPC `409`) |
| `MYC00051` | Telegram identity not linked: an unlink was requested for an account that has no Telegram identity. Returned with HTTP `404` (JSON-RPC `-32602`) |

Webhook secrets stored through the API take a literal token only:

| Code | Meaning |
|---|---|
| `MYC00052` | Secret token must be a literal value: a webhook secret sent on create or update has an `env` or `vault` reference as its token. Nothing is stored. A webhook stored earlier with such a token is not called; its propagation is recorded with status `400` and this code. Returned with HTTP `400` (JSON-RPC `-32602`) |

Account email addresses (several addresses on one account) add seven public codes:

| Code | Meaning |
|---|---|
| `MYC00053` | Address already on this account: the address to add is already one of the addresses of the caller's account. No code is sent. Returned with HTTP `409` (JSON-RPC `409`) |
| `MYC00054` | Account address limit reached: the account already has 10 addresses, the principal included. No code is sent. Returned with HTTP `409` (JSON-RPC `409`) |
| `MYC00055` | Invalid account email code: the confirmation code is wrong, expired, already used or out of attempts, or the address is not available. Nothing is added. Returned with HTTP `400` (JSON-RPC `-32602`) |
| `MYC00056` | The principal address cannot be removed: make another address the principal first. Returned with HTTP `409` (JSON-RPC `409`) |
| `MYC00057` | The address of the current session cannot be removed: sign in with another address of the account first. Returned with HTTP `409` (JSON-RPC `409`) |
| `MYC00058` | The address owns a tenant: transfer the tenant ownership before removing the address. Returned with HTTP `409` (JSON-RPC `409`) |
| `MYC00059` | Too many address verification codes requested: a code for the same account and address was requested less than 60 seconds ago, 5 wrong codes were already entered against the unexpired codes of that account and address, the account already has 5 unexpired codes, or the address already has, over every account, 20 unexpired codes or 20 wrong codes entered against its unexpired codes. Replaced codes count until they expire. No code is sent; retry later. Returned with HTTP `429` (JSON-RPC `429`) |

[JSON-RPC routes](./36-json-rpc-routes.md) add six public codes and one
internal one (`MYC00068`), sent in `error.data.code`:

| Code | Meaning |
|---|---|
| `MYC00062` | JSON-RPC parse error: the body is not JSON. Returned with HTTP `400` (JSON-RPC `-32700`) |
| `MYC00063` | Invalid JSON-RPC request: the body is not a valid call or batch, is too large or too slow, or has an unsupported content type or encoding. Returned with HTTP `400`, `408`, `413` or `415` (JSON-RPC `-32600`) |
| `MYC00064` | Method not found: no rule of the route matches it. Returned with HTTP `404` (JSON-RPC `-32601`) |
| `MYC00065` | Authentication required. Returned with HTTP `401` (JSON-RPC `-32001`) |
| `MYC00066` | Permission denied. Returned with HTTP `403` (JSON-RPC `-32003`) |
| `MYC00067` | Refused with its batch: another call of the same batch was refused (JSON-RPC `-32005`) |
| `MYC00068` | Gateway failure, or the service could not be reached. Returned with HTTP `500` or `502` (JSON-RPC `-32603`) |

Native codes are never reused or renumbered. Codes that are no longer emitted stay reserved
and are marked deprecated:

| Code | Former meaning | Deprecated since |
|---|---|---|
| `MYC00011` | New password is the same as the old one | 10.0.0 (password login and reset removed) |
| `MYC00012` | Unable to validate password | 10.0.0 (password login and reset removed) |

---

## Custom error codes

You can define additional error codes for your own downstream services. This lets you publish
a shared error vocabulary between the gateway and the services behind it.

Custom codes are managed through the `systemManager.errorCodes.*` JSON-RPC methods or the
equivalent REST routes. Requires the **system-manager** role.

### Create a custom error code

```json
{
  "jsonrpc": "2.0",
  "method": "systemManager.errorCodes.create",
  "params": {
    "code": "SVC00001",
    "message": "User has exceeded their rate limit.",
    "details": "The account has made more requests than allowed in the current window."
  },
  "id": 1
}
```

### List all error codes

```json
{
  "jsonrpc": "2.0",
  "method": "systemManager.errorCodes.list",
  "params": {},
  "id": 1
}
```

---

## Public error code lookup

People who receive an error code (e.g. `MYC00023`) can look it up without signing in. The
public endpoint returns only the codes registered with `isInternal = false`; internal codes are
never listed.

```bash
curl "https://gateway.example.com/error-codes?prefix=MYC&code=23"
```

| Query parameter | Description |
|---|---|
| `prefix` | Filter by prefix (e.g. `MYC`) |
| `code` | Filter by error number (e.g. `23` for `MYC00023`) |
| `pageSize` | Page size; capped at 100 |
| `skip` | Number of records to skip |

The response is `200` with a paginated body (`count`, `skip`, `size`, `records`), `204` when no
code matches, and `500` on a repository failure.

---

## Error code API reference

| JSON-RPC method | Description |
|---|---|
| `systemManager.errorCodes.create` | Register a new error code |
| `systemManager.errorCodes.list` | List all error codes (native + custom) |
| `systemManager.errorCodes.get` | Get a single error code by code string |
| `systemManager.errorCodes.updateMessageAndDetails` | Update an existing code's message and details |
| `systemManager.errorCodes.delete` | Remove a custom error code |

Native error codes (prefixed `MYC`) are read-only: updating or deleting them is refused
(`MYC00018`), and custom codes cannot be registered under the `MYC` prefix.
