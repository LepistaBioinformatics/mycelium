# Authentication Flows

This page covers how users authenticate with Mycelium, the TOTP second factor, and how to
create service-to-service tokens.

---

## Hosted login (email code)

The hosted login is the only native login. There are no passwords: the gateway serves the
login pages, the user proves they own their email with a one-time code, and the client gets a
JWT through the OAuth 2.0 authorization code flow with PKCE (S256).

### How it works

```
Client sends the browser to
GET /_adm/hosted-login/authorize?response_type=code&client_id=...&redirect_uri=...
    &state=...&code_challenge=...&code_challenge_method=S256
    ↓
User enters their email → POST /_adm/hosted-login/email
    ↓
Mycelium emails a 6-digit sign-in code
    ↓
User enters the code → POST /_adm/hosted-login/code
    ↓
(only when a second factor is needed)
GET/POST /_adm/hosted-login/totp  — TOTP challenge or forced enrollment
    ↓
Browser goes back to redirect_uri?code=<authorization code>&state=...
    ↓
Client exchanges the code → POST /_adm/hosted-login/token
    (form: grant_type=authorization_code, code, redirect_uri, client_id, code_verifier)
    ↓
Response: { "access_token": "jwt...", "token_type": "Bearer", "expires_in": 86400, "user": {...} }
```

A user who signs in with an email that has no user yet gets one created. Users created
earlier through an external identity provider, or by the former password login, sign in with
the same email and keep their account.

### Enabling it

Internal authentication and at least one hosted login client must be configured:

```toml
[auth.internal.define]
jwtSecret = "your-secret"
jwtExpiresIn = 86400

[auth.hostedLogin.define]
clients = [
  { clientId = "webapp", redirectUris = ["https://app.example.com/callback"] },
]
```

SMTP must also be configured so Mycelium can send the code. See [Configuration](./04-configuration.md#smtp-and-queue--email).

Every login completed through the hosted login is recorded, and the user is emailed when it
comes from a new device. See [Login Tracking and New-Device Alerts](./31-login-tracking.md).

### Using the JWT

After login, include the JWT in every request:

```http
Authorization: Bearer <your-jwt-token>
```

The JWT is valid for `jwtExpiresIn` seconds.

---

## Two-factor authentication (2FA / TOTP)

Users can add a second factor using any TOTP authenticator app (Google Authenticator,
Authy, 1Password, etc.). Once TOTP is enabled, every hosted login asks for a TOTP code after
the email code, before the authorization code is issued. No session exists before the second
factor is verified.

The endpoints below always act on the authenticated user (the email comes from the JWT; it
cannot be passed as a parameter).

### Enabling 2FA (user journey)

**Step 1 — Start activation:**

```http
POST /_adm/beginners/users/totp/enable
Authorization: Bearer <jwt>
```

Response:
```json
{
  "totpUrl": "otpauth://totp/MyApp:user@example.com?secret=BASE32SECRET&issuer=MyApp"
}
```

The user scans the `totpUrl` in their authenticator app (or adds the secret manually). Add
`?qrCode=true` to get the QR code image instead.

**Step 2 — Confirm activation:**

```http
POST /_adm/beginners/users/totp/validate-app
Authorization: Bearer <jwt>
Content-Type: application/json

{ "token": "123456" }
```

The `token` is the 6-digit code shown in the authenticator app. This confirms that the app
is correctly configured and activates 2FA on the account.

The JSON-RPC equivalents are `beginners.users.totpStartActivation` and
`beginners.users.totpFinishActivation` (see [JSON-RPC](./14-json-rpc.md)).

### Logging in with 2FA

The TOTP step is part of the hosted login (`/_adm/hosted-login/totp`). The user types the
current code from their app on the gateway page. A code is accepted only once: a code of the
same 30-second step, or an older one, is refused even if it is still valid (replay
protection). After 5 wrong codes the login session ends and the user starts again from the
email step. The TOTP stage expires after 600 seconds.

### Disabling 2FA

```http
POST /_adm/beginners/users/totp/disable
Authorization: Bearer <jwt>
Content-Type: application/json

{ "token": "123456" }
```

Requires a valid TOTP token to confirm the user's intent. Returns `204`. Accounts covered by
the TOTP policy cannot disable it: the call returns `403` with code `MYC00044`.

---

## TOTP policy

The operator can make TOTP mandatory for administrative account types:

```toml
[auth.totp]
requiredFor = ["staff", "manager"]   # default: [] (nobody is forced)
```

| Value | Covers |
|---|---|
| `"staff"` | `Staff` accounts |
| `"manager"` | `Manager` **and** `Staff` accounts (staff hold manager privileges) |

`TenantManager` accounts are never covered. Unknown values make the gateway refuse to start.

### Behavior at login

After the email code, the gateway decides the second-factor stage:

| User | Stage |
|---|---|
| TOTP enabled and verified (covered or not) | **Challenge** — enter the current TOTP code |
| Covered by `requiredFor`, no verified TOTP | **Enrollment** — the page shows a QR code and the secret; the first valid code activates TOTP and completes the login |
| Not covered, no TOTP | No second factor — the login completes after the email code |

The enrollment secret stays the same when the page is reloaded within the same login. Without
a successful enrollment, no session is issued.

### Other effects

- Covered users cannot disable TOTP (`MYC00044`, HTTP `403`).
- Covered accounts cannot sign in through Telegram, which has no TOTP step (`MYC00044`,
  HTTP `403`). See [Alternative Identity Providers](./10-alternative-idps.md).
- External OIDC providers are not subject to the policy: MFA there belongs to the provider.

### Recovery (lost authenticator)

**A staff member resets the user's TOTP.** The user's TOTP is disabled, the action is audited
and the user is notified by email. A covered user goes through enrollment again at the next
login.

```http
POST /_adm/staffs/users/reset-totp
Authorization: Bearer <staff-jwt>
Content-Type: application/json

{ "email": "user@example.com" }
```

Returns `204`. JSON-RPC: `staff.users.resetTotp` with `{ "email": "user@example.com" }`.
Staff cannot reset their own TOTP this way (`MYC00018`); an unknown email returns `MYC00009`.

**Single staff who lost the device.** With no other staff to reset it, disable the TOTP
directly in the database. Use the email in lower case, as the gateway stores it:

PostgreSQL:

```sql
UPDATE public."user"
SET mfa = '{"totp":"disabled"}'::jsonb
WHERE email = 'staff@example.com';
```

SQLite (standalone mode):

```sql
UPDATE "user"
SET mfa = '{"totp":"disabled"}'
WHERE email = 'staff@example.com';
```

The statement updates every user row with that email (one per account). If the account is
covered by `requiredFor`, the next hosted login goes through enrollment again. Restrict and
audit database access: this procedure bypasses the gateway.

---

## Removed in 10.0.0

These flows no longer exist; clients must use the hosted login:

- Password login (`POST /_adm/beginners/users/login`), password reset
  (`/start-password-reset`, `/reset-password`) and the RPC methods
  `beginners.users.checkEmailPasswordValidity`, `beginners.users.startPasswordRedefinition`,
  `beginners.users.checkTokenAndResetPassword`.
- Magic link (`/_adm/beginners/users/magic-link/request`, `/display`, `/verify`).
- Email-confirmation activation: REST `POST /_adm/beginners/users/validate-activation-token`
  and RPC `beginners.users.checkTokenAndActivateUser`. Users are created active by the hosted
  login or with an external identity provider.
- TOTP check of the old temporary password token: REST `/totp/check-token` and RPC
  `beginners.users.totpCheckToken`.
- The `email` parameter of the RPC `beginners.users.totp*` methods.
- The `password` field of `beginners.users.create`, which now requires a Bearer token from an
  external identity provider.
- The CLI command `myc-cli accounts create-seed-account` (replaced by the
  [staff bootstrap](./15-account-types.md#first-staff-account)).
- The staff bootstrap no longer returns a session token (`200 {}`); sign in through the hosted
  login afterwards.
- Temporary JWTs and the `tmpExpiresIn` key of `[auth.internal.define]`. Config files that still
  set it keep loading: the key is ignored. Remove it from your config.

---

## Connection strings (service tokens)

A connection string is a long-lived API token tied to a specific account, tenant, and role.
Use them for:

- **Machine-to-machine calls** — scripts, cron jobs, or services that don't have a user session.
- **Telegram Mini Apps** — the gateway issues a connection string when a user logs in via Telegram
  (see [Alternative Identity Providers](./10-alternative-idps.md)).
- **Long-running sessions** — when the standard JWT expiry is too short.

### Creating a connection string

```http
POST /_adm/beginners/tokens
Authorization: Bearer <jwt>
Content-Type: application/json

{
  "tenantId": "a3f1e2d0-1234-4abc-8def-000000000001",
  "accountId": "b5e2f3a1-5678-4def-9abc-000000000002",
  "role": "manager",
  "expiresAt": "2027-01-01T00:00:00Z"
}
```

Response:
```json
{
  "connectionString": "acc=<uuid>;tid=<uuid>;r=manager;edt=2027-01-01T00:00:00Z;sig=<hmac>",
  "expiresAt": "2027-01-01T00:00:00Z"
}
```

### Listing your connection strings

```http
GET /_adm/beginners/tokens
Authorization: Bearer <jwt>
```

### Using a connection string

Instead of `Authorization: Bearer`, send the connection string in its own header:

```http
x-mycelium-connection-string: acc=<uuid>;tid=<uuid>;r=manager;edt=...;sig=...
```

The gateway checks `x-mycelium-connection-string` first. If absent, it falls back to
`Authorization: Bearer`. Do not mix them — a connection string sent as `Authorization: Bearer`
will fail JWT validation.

---

## OAuth2 / external providers

If you configure external OAuth2 providers (Google, Microsoft, Auth0), users authenticate
directly with the provider and present the provider's JWT to Mycelium. Mycelium validates
the token's signature using the provider's JWKS endpoint.

See [Configuration → External Authentication](./04-configuration.md#external-oauth2-providers)
for setup instructions.

---

## Fetching your own profile

Any authenticated user can fetch their full profile:

```http
GET /_adm/beginners/profile
Authorization: Bearer <jwt>
```

This is the same profile that Mycelium injects as `x-mycelium-profile` into downstream
requests. Useful for debugging or displaying account/tenant information in a frontend.
