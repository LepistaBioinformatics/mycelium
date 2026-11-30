# Staff TOTP Enforcement — Context (user decisions, 2026-11-29)

## Decisions

| ID | Question | Decision |
|---|---|---|
| D1 | Password login | Remove completely (executes hosted-email-login D2). Nothing in the monorepo calls it (webapp, SDKs). |
| D2 | Staff/manager without TOTP enrolled at login | **Forced enrollment inside hosted login** (QR + confirmation page rendered by the gateway). No enrollment, no session. |
| D3 | Magic link (bypasses TOTP) | **Remove magic link.** Hosted login becomes the only native login. Webapp `LoginPage` moves to `useHostedLogin` only. |
| D4 | Who is "staff and general managers" | `AccountType::Staff` and `AccountType::Manager`. `TenantManager` is **not** included. `"manager"` in config also covers Staff. |
| D5 | TOTP recovery | Staff-only RPC resets another user's TOTP (audit + email). Single-staff case: documented SQL. |

## Facts found during mapping (drive the spec)

- `Provider::Internal(PasswordHash)` is also the "local identity" sentinel for magic-link and
  hosted-login users (`ensure_principal_user_by_email` stores a random hash). Removal must keep a
  password-free local-identity variant.
- `PasswordHash` also hashes token secrets (connection strings, email-confirmation tokens) — it is
  renamed, not deleted.
- Users created by `accounts create-seed-account` (CLI) hold real Argon2 hashes;
  `identity_provider` has `UNIQUE(user_id, password_hash)`.
- Staff bootstrap (`rest/instance/bootstrap_complete.rs`) authenticates through
  `verify_magic_link` — removing magic link forces bootstrap onto hosted login.
- The only TOTP enforcement today is in password `/login`, and its "temporary" JWT carries no MFA
  marker (it is a full 5-minute session). Hosted login, magic link and bootstrap never check TOTP.
- `totp-rs` already has the `qr` feature; `get_or_provision_dek(None, ..)` provisions the system DEK,
  so tenant-less staff/manager accounts can store an encrypted secret.
- RPC `beginners.users.totp*` take `params.email` and never compare it with the authenticated
  profile (IDOR: caller can start activation on another user's email and receive the secret).

## Accepted consequences

- Breaking change (REST `/login`, password reset, magic link, 3+ RPC methods removed) → next
  gateway release is a **major** version.
- External OIDC users and Telegram connection strings are not subject to the gateway TOTP policy:
  MFA there belongs to the external IdP / the platform. Documented, not a gap.
