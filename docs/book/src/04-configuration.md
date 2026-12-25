# Configuration

Mycelium reads a single TOML file at startup. Tell it where the file is:

```bash
SETTINGS_PATH=settings/config.toml myc-api
```

---

## Four ways to set a value

Every setting can be defined directly in TOML, via an environment variable, via a file, or via
Vault:

```toml
# Directly in the file (fine for development)
tokenSecret = "my-secret"

# From an environment variable
tokenSecret = { env = "MYC_TOKEN_SECRET" }

# From a file (recommended for production)
tokenSecret = { file = "/run/secrets/token_secret" }

# From HashiCorp Vault
tokenSecret = { vault = { path = "myc/core/accountLifeCycle", key = "tokenSecret" } }
```

File and Vault values are resolved at runtime — you don't need to restart after changing the
file or the secret in Vault.

### Secrets from files

Every platform can hand a secret to a process as a file, so `file` lets the platform protect the
secret and leaves no credential in the gateway:

- the file is read on each use, so a rotated file applies without a restart;
- one trailing line ending (`\n` or `\r\n`) is trimmed; any other whitespace is kept;
- it must be a regular file (symlinks are followed) of at most 64 KiB, in UTF-8, and not empty
  or blank;
- rotate it atomically: write a new file and rename it over the old one (Kubernetes already
  swaps Secret volumes atomically), so the gateway never reads a half-written secret;
- a relative path is resolved against `$CREDENTIALS_DIRECTORY`, set by systemd; without it, a
  relative path is an error;
- errors name the path and the cause, never the content.

Prefer `file` to `env` for production secrets: an environment variable can be read from
`/proc/<pid>/environ`, is inherited by child processes and shows up in configuration dumps.

**Kubernetes.** Mount a Secret as a volume. Do not use `subPath`: a `subPath` mount is not
updated when the Secret changes.

```yaml
volumes:
  - name: mycelium-secrets
    secret:
      secretName: mycelium
      defaultMode: 0400
containers:
  - name: mycelium
    volumeMounts:
      - name: mycelium-secrets
        mountPath: /run/secrets/mycelium
        readOnly: true
```

```toml
tokenSecret = { file = "/run/secrets/mycelium/token_secret" }
```

The Secret can come from the External Secrets Operator or the Secrets Store CSI Driver. Enable
encryption at rest with a KMS provider so it is not stored in plain text in etcd.

**Docker / Swarm / Compose.** Secrets are mounted under `/run/secrets/<name>`:

```toml
tokenSecret = { file = "/run/secrets/token_secret" }
```

**systemd.** `LoadCredential=` (or `LoadCredentialEncrypted=`, sealed with the TPM2 or the host
key by `systemd-creds encrypt`) exposes the credential under `$CREDENTIALS_DIRECTORY`; use a
relative path:

```ini
[Service]
LoadCredentialEncrypted=token_secret:/etc/credstore.encrypted/token_secret
```

```toml
tokenSecret = { file = "token_secret" }
```

---

## What do I actually need to configure?

For a minimal working instance you need:

1. **`[diesel].databaseUrl`** — PostgreSQL connection string.
2. **`[redis]`** — Redis host and optional password.
3. **`[auth].jwtSecret`** — Random string for signing JWT tokens.
4. **`[core.accountLifeCycle].tokenSecret`** — Random string for email verification tokens.
5. **`[smtp]`** — Email server (for the sign-in codes of the hosted login).
6. **`[api].allowedOrigins`** — Allowed CORS origins for your frontend.
7. **`[auth.hostedLogin.define]`** — At least one hosted login client, so users can sign in.

Everything else has sensible defaults. See the [Quick Start](./03-quick-start.md) for a copy-pasteable minimal config.

---

## Section reference

### `[vault.define]` — Secret management

Optional. Required only if you use Vault-sourced values anywhere.

```toml
[vault.define]
url = "http://localhost:8200"
versionWithNamespace = "v1/kv"
token = { env = "MYC_VAULT_TOKEN" }
```

| Field | Description |
|---|---|
| `url` | Vault server URL including port |
| `versionWithNamespace` | API version and KV path prefix (e.g. `v1/kv`) |
| `token` | Vault auth token. Use `file` or `env` in production; it cannot come from Vault itself |

With Vault Agent (or OpenBao Agent) auto-auth, point `token` at the agent's token sink. The file
is read on each request, so the renewed token is picked up without a restart:

```toml
token = { file = "/vault/token" }
```

---

### `[core.accountLifeCycle]` — Identity and email settings

```toml
[core.accountLifeCycle]
domainName = "Mycelium"
domainUrl = "https://mycelium.example.com"
tokenExpiration = 3600
noreplyName = "Mycelium No-Reply"
noreplyEmail = "noreply@example.com"
supportName = "Support"
supportEmail = "support@example.com"
locale = "en-US"
tokenSecret = "random-secret"
```

| Field | Description |
|---|---|
| `domainName` | Human-friendly name shown in emails |
| `domainUrl` | Your frontend URL — used in email links |
| `tokenExpiration` | Email verification token lifetime in seconds |
| `noreplyEmail` | From-address for system emails |
| `supportEmail` | Reply-to address for support |
| `locale` | Email language (e.g. `en-US`, `pt-BR`) |
| `tokenSecret` | Secret for signing email verification tokens |
| `staffBootstrapSecret` | Optional. Enables the one-time staff bootstrap page (`/_adm/instance/bootstrap`) that claims the first `Staff` account; while it is unclaimed, nobody can sign in. See [Account Types](./15-account-types.md#first-staff-account) |

---

### `[core.webhook]` — Webhook dispatch

```toml
[core.webhook]
acceptInvalidCertificates = true
consumeIntervalInSecs = 10
consumeBatchSize = 10
maxAttempts = 3
```

| Field | Description |
|---|---|
| `acceptInvalidCertificates` | Allow self-signed TLS certs on webhook targets (use `true` in dev only) |
| `consumeIntervalInSecs` | How often to flush the webhook queue |
| `consumeBatchSize` | Events per flush |
| `maxAttempts` | Retry limit per event |

---

### `[core.loginTracking]` — Login history and new-device alerts

Optional. Every key has a default, so the section can be left out.

```toml
[core.loginTracking]
notifyNewDevice = true
deviceCookieLifetimeDays = 400
eventRetentionDays = 180
newDeviceAlertDedupMinutes = 60

[core.loginTracking.geoIp]          # optional; no GeoIP lookup when absent
databasePath = "/data/GeoLite2-City.mmdb"
alertOnCountryChange = true
```

| Field | Default | Description |
|---|---|---|
| `notifyNewDevice` | `true` | Email the user when a login comes from a new device (never on the first recorded login). Logins are recorded either way |
| `deviceCookieLifetimeDays` | `400` | `Max-Age` of the `myc_device` cookie; devices not seen for longer are purged. Must be greater than 0 |
| `eventRetentionDays` | `180` | Days login events are kept. Must be greater than 0 |
| `newDeviceAlertDedupMinutes` | `60` | An alert already sent for the same browser/OS and IP within this window suppresses another one. `0` disables deduplication |
| `geoIp.databasePath` | — | MaxMind-format `.mmdb` file (GeoLite2-Country or GeoLite2-City) that you download and license. A missing or unreadable file stops the gateway at boot |
| `geoIp.alertOnCountryChange` | `true` | A known device signing in from a different country counts as a new device |

See [Login Tracking and New-Device Alerts](./31-login-tracking.md).

---

### `[diesel]` — Database

```toml
[diesel]
databaseUrl = "postgres://mycelium-user:password@localhost:5432/mycelium-dev"
```

Use Vault for the URL in production:
```toml
databaseUrl = { vault = { path = "myc/database", key = "url" } }
```

---

### `[smtp]` and `[queue]` — Email

```toml
[smtp]
host = "smtp.gmail.com"
username = "user@gmail.com"
password = "your-password"
port = 587
security = "starttls"    # optional: "implicit" or "starttls"

[queue]
emailQueueName = "email-queue"
consumeIntervalInSecs = 5
```

`security` selects the TLS mode: `implicit` (TLS from the first byte, port 465) or `starttls`
(plain connection upgraded with `STARTTLS`, port 587). When omitted it follows `port`: 587 picks
`starttls`, every other port picks `implicit`. Set it explicitly on any other port.

`username` and `password` are optional. Set both to authenticate with `AUTH`, or leave both out
for a relay that accepts mail without authentication, such as a Microsoft 365 inbound connector
that authorizes the sender by IP address or certificate. Setting only one of the two is a
configuration error. Such relays usually listen on port 25, which needs `security = "starttls"`
explicitly:

```toml
[smtp]
host = "example-com.mail.protection.outlook.com"
port = 25
security = "starttls"
```

---

### `[redis]` — Cache

```toml
[redis]
protocol = "redis"       # "rediss" for TLS
hostname = "localhost:6379"
password = ""
```

---

### `[auth]` — Authentication

#### Internal login (hosted email login)

The gateway issues its own JWTs through the hosted login: the user enters an email on a page
served by the gateway, then the one-time code sent to that email, then a TOTP code when one
is required. There is no password login. Both tables below are needed:

```toml
[auth.internal.define]
jwtSecret = "random-secret"
jwtExpiresIn = 86400     # session JWT lifetime (24 hours)

[auth.hostedLogin.define]
clients = [
  { clientId = "webapp", redirectUris = ["https://app.example.com/callback"] },
]
```

| Field | Description |
|---|---|
| `jwtSecret` | Secret that signs the session JWTs |
| `jwtExpiresIn` | Session JWT lifetime in seconds (default 43200) |
| `clients` | Hosted login clients. `redirectUris` are matched exactly (no prefix or wildcard). The client's origin must be in `api.allowedOrigins` to call `POST /_adm/hosted-login/token` |

Note the table shape: `internal = "enabled"` alone does **not** work; it must wrap a table
(`[auth.internal.define]`).

#### TOTP policy

```toml
[auth.totp]
requiredFor = ["staff", "manager"]   # default: []
```

| Value | Covers |
|---|---|
| `"staff"` | `Staff` accounts |
| `"manager"` | `Manager` **and** `Staff` accounts (staff hold manager privileges) |

`TenantManager` accounts are never covered. Unknown values make the gateway refuse to start.
Covered accounts must enroll an authenticator app during the hosted login before a session is
issued, cannot disable TOTP, and cannot sign in through Telegram. Users who enrolled on their
own are always challenged, covered or not. See
[Authentication Flows → TOTP policy](./11-authentication-flows.md#totp-policy).

#### External OAuth2 providers

Add one block per provider:

```toml
# Google
[[auth.external.define]]
issuer = "https://accounts.google.com"
jwksUri = "https://www.googleapis.com/oauth2/v3/certs"
userInfoUrl = "https://www.googleapis.com/oauth2/v3/userinfo"
audience = "your-google-client-id"

# Auth0
[[auth.external.define]]
issuer = "https://your-app.auth0.com/"
jwksUri = "https://your-app.auth0.com/.well-known/jwks.json"
userInfoUrl = "https://your-app.auth0.com/userinfo"
audience = "https://your-app.auth0.com/api/v2/"
```

| Field | Description |
|---|---|
| `issuer` | Provider's identity URL |
| `jwksUri` | URL of the provider's public keys (for JWT verification) |
| `userInfoUrl` | URL to fetch the user's email and claims |
| `audience` | Client ID or API identifier registered with the provider |
| `allowedAlgorithms` | Optional. Signature algorithms accepted on this provider's tokens (JOSE names, e.g. `["RS256", "ML-DSA-65"]`). When omitted, the key the provider publishes decides, so a provider that changes algorithm keeps working. `none` and `HS*` are never valid. See [Post-Quantum Signatures](./33-post-quantum-signatures.md#identity-provider-tokens) |

---

### `[api]` — Server and routing

```toml
[api]
serviceIp = "0.0.0.0"
servicePort = 8080
serviceWorkers = 4
gatewayTimeout = 30
healthCheckInterval = 120
maxRetryCount = 3
allowedOrigins = ["http://localhost:3000", "https://app.example.com"]

[api.cache]
jwksTtl = 3600     # cache OAuth2 public keys for 1 hour
emailTtl = 120     # cache resolved emails for 2 minutes
profileTtl = 120   # cache resolved profiles for at most 2 minutes
```

| Field | Description |
|---|---|
| `serviceIp` | Bind address. `0.0.0.0` listens on all interfaces |
| `servicePort` | HTTP port |
| `serviceWorkers` | Worker threads. Match to CPU count |
| `gatewayTimeout` | Request timeout in seconds |
| `allowedOrigins` | CORS whitelist. Use `["*"]` in dev only |
| `healthCheckInterval` | How often to probe downstream health endpoints (seconds) |
| `trustedProxies` | Reverse proxies whose forwarded header carries the client IP, as CIDRs or bare addresses (default `[]`: the TCP peer address is the client IP). An invalid entry stops the gateway at startup |
| `trustedProxyHeader` | The only header read from a trusted proxy: `"x-forwarded-for"` (default) or `"forwarded"` (RFC 7239) |

Behind a Kubernetes ingress, trust the ingress controller pods only:

```toml
[api]
trustedProxies = ["10.244.8.0/24"]      # ingress controller pods, not the whole pod CIDR
trustedProxyHeader = "x-forwarded-for"
```

The client IP resolved this way is shown in login history and new-device emails. See
[Login Tracking → Client IP behind a proxy](./31-login-tracking.md#client-ip-behind-a-proxy).

#### Profile cache

`profileTtl` (seconds, default `60`) is an upper bound: the longest a user can see an old
profile. A profile-affecting change made through the gateway evicts that user's cached profiles
at once:

- guest invitation (subscription, subscription-manager and children accounts), acceptance and
  revocation;
- guest flag updates and guest role permission changes;
- tenant owner include/exclude, tenant rename and delete;
- account approve/disapprove, activate/deactivate, archive/unarchive, rename and delete;
- upgrade and downgrade of account privileges;
- a login that activates the user as principal (hosted login, staff bootstrap and federation
  link login).

The user's next request, through any gateway instance that shares the KV store (Redis in full
mode, the Postgres KV in postgres-only mode, the in-process cache in standalone mode), carries
the new profile. Eviction bumps a per-user generation counter, so no keys are scanned. The
counter lives `max(24h, 2 × profileTtl)`.

- Changes made directly in the database are not seen by the gateway and still wait for
  `profileTtl`.
- If the KV store fails during an eviction, the change still succeeds, the failure is logged,
  and `profileTtl` is the bound.
- Profile cache keys live under a `v2` namespace. During a rolling upgrade, instances on an
  older version keep using their own keys, which they do not evict and which expire after
  `profileTtl`.

The profile cache exports these counters through the OpenTelemetry pipeline, in every build mode:

| Instrument | Type | Labels |
|---|---|---|
| `profile_cache.lookups` | counter | `outcome` (`hit`, `miss`, `stale`, `error`) |
| `profile_cache.evicted_users` | counter | `reason` (`account`, `guest`, `guest_flags`, `guest_role`, `tenant`, `tenant_owner`, `principal_upgrade`, `account_emails`) |
| `profile_cache.eviction_failures` | counter | `reason` (same values as above) |

The eviction counters add the number of distinct users of each eviction; a failure counts the
users whose cached profiles were left to expire with `profileTtl`. Labels never carry an e-mail,
an account id or a key.

---

### `[api.logging]` — Log output

```toml
[api.logging]
level = "info"
format = "ansi"    # "jsonl" for structured logs
target = "stdout"
```

File target:
```toml
target = { file = { path = "logs/api.log" } }
```

OpenTelemetry collector:
```toml
target = { collector = { name = "mycelium-api", host = "otel-collector", protocol = "grpc", port = 4317 } }
```

---

### `[api.tls.define]` — TLS (optional)

```toml
[api.tls.define]
tlsCert = { vault = { path = "myc/api/tls", key = "tlsCert" } }
tlsKey = { vault = { path = "myc/api/tls", key = "tlsKey" } }
```

To disable TLS:
```toml
tls = "disabled"
```

---

### `[api.services]` — Downstream services

Route configuration lives here. See [Downstream APIs](./06-downstream-apis.md) for the full guide.

---

### `[api.webapp]` — Serve the webapp (optional)

Serves a webapp build under `/_app/`. Needs a gateway built with the `webapp` feature. See [Serving the Webapp](./30-serving-the-webapp.md).

```toml
[api.webapp]
distDir = "/srv/mycelium-webapp/dist"      # the webapp dist/, built with VITE_BASE_PATH=/_app/
hostedLoginClientId = "webapp-01"          # optional -- published by GET /app-config
```

---

### `[api.rateLimit]` — Rate limiting (optional)

Off unless a limit is declared. `max` is the ceiling of every limit,
`default` is the budget of a service without its own `rateLimit`, and
`perClientIp` counts every call before routing and login. Each service and
route may declare `rateLimit = { requests = 300, periodSecs = 60 }`, or
`"unlimited"` on a route. See [Rate Limiting](./34-rate-limiting.md) for the
keys, the headers and the failure modes.

### `jsonRpc` — Per-method access for JSON-RPC routes (optional)

A route of a JSON-RPC service may give each method its own security group:
`jsonRpc = { methods = [...], maxBatchSize = 50, maxBodyBytes = 524288 }`.
`maxBatchSize` takes 1 to 1000 and `maxBodyBytes` 1 to 4194304. See
[JSON-RPC Routes](./36-json-rpc-routes.md).

## Next steps

- [Downstream APIs](./06-downstream-apis.md) — Configure routes and security
- [Deploy Locally](./05-deploy-locally.md) — Full environment with Docker Compose
