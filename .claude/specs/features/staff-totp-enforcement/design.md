# Staff TOTP Enforcement Design

**Spec**: `.claude/specs/features/staff-totp-enforcement/spec.md`
**Context**: `context.md` (D1–D4 locked)
**Status**: Draft

---

## Architecture Overview

The second factor becomes a **stage of the hosted-login session**, between "email code verified"
and "authorization code issued". No JWT, auth code or temporary token exists while the stage is
pending, so no middleware/claim change is needed and nothing else can mint a session.

```mermaid
stateDiagram-v2
    [*] --> AwaitingEmail: GET /authorize
    AwaitingEmail --> AwaitingEmailCode: POST /email
    AwaitingEmailCode --> Authorized: POST /code, code ok, TOTP not needed
    AwaitingEmailCode --> SecondFactor: POST /code, code ok, TOTP needed
    SecondFactor --> Authorized: POST /totp, TOTP ok
    SecondFactor --> [*]: attempts exhausted / TTL
    Authorized --> [*]: POST /token (JWT issued, unchanged)
```

`SecondFactor` has two flavors decided at `/code` time:

- **Challenge** — user has TOTP enabled+verified (covered by policy or opted in).
- **Enrollment** — user is covered by `[auth.totp] requiredFor` but has no verified TOTP. The
  page shows QR + secret; the first valid code marks TOTP verified and authorizes.

After the removals, the token-issuing handlers left in the gateway are: hosted-login `/token`
(guarded by the stage above) and Telegram login (connection string, out of scope per context).
Staff bootstrap **stops issuing a session** (see D-3).

---

## Code Reuse Analysis

| Component | Location | How to Use |
|---|---|---|
| Hosted-login session JSON row + `FOR UPDATE` repos | `adapters/diesel_{postgres,sqlite}/src/repositories/hosted_login/` | Add the stage to the serialized `HostedLoginSession`; new repo methods follow `check_code` transaction pattern |
| Attempt counter pattern | `HostedLoginEmailCode::{register_failed_attempt,is_exhausted}`, `MAX_FAILED_HOSTED_LOGIN_ATTEMPTS` | Same constant and semantics for TOTP attempts |
| Page rendering | `rest/hosted_login/render_hosted_login_page.rs`, `templates/web/hosted-login-code.html` | Two new templates reuse layout/CSS/CSRF form |
| TOTP secret generation + encryption | `totp_start_activation.rs`, `Totp::{encrypt_me,decrypt_me,build_auth_url}`, `get_or_provision_dek(None, ..)` | Extract `provision_pending_totp` + `verify_totp_code`, shared by REST/RPC and hosted login |
| QR code | `totp-rs` `qr` feature (`get_qr_base64`) | Already enabled; rendered as `data:image/png;base64` |
| Account type | `AccountFetching::get` + `AccountType::{Staff,Manager}` | User only carries `account_id` (`Parent::Id`) — fetch once at `/code` |
| Config struct pattern | `core/src/models/hosted_login_config.rs`, `service_notifications_config.rs` | New `TotpPolicyConfig` in core, embedded in `AuthConfig` |
| Bootstrap email ownership | `request_magic_link` / `verify_magic_link` token machinery | Kept as an internal, bootstrap-only email code (renamed); public magic-link routes removed |

---

## Components

### 1. `TotpPolicyConfig` (TOTP-01/02)

- **Location**: `core/src/models/totp_policy_config.rs`; field `totp` in `AuthConfig`
  (`lib/http_tools/src/models/auth_config.rs`), `#[serde(default)]`.
- **Shape**:
  ```toml
  [auth.totp]
  requiredFor = ["staff", "manager"]   # default [] — values: "staff" | "manager"
  ```
- `TotpRequiredAccountTypes(Vec<TotpRequiredAccountType>)` (first-class collection),
  `enum TotpRequiredAccountType { Staff, Manager }` with `#[serde(rename_all = "camelCase")]` and
  `deny_unknown_fields` on the struct → unknown values fail at load.
- `fn covers(&self, account_type: &AccountType) -> bool` — `"staff"` covers `Staff`;
  `"manager"` covers `Manager` **and `Staff`** (Staff holds manager privileges; user decision
  2026-11-29); everything else (incl. `TenantManager`) false.
- Commented example added to the 3 `config.*.example.toml` and `config.dev.for-docker.toml`.

### 2. `evaluate_totp_requirement` (TOTP-03/05/06, TOTP-18)

- **Location**: `core/src/use_cases/shared/totp/evaluate_totp_requirement.rs`
- **Interface**:
  `async fn evaluate_totp_requirement(user: &User, policy: &TotpPolicyConfig, account_fetching: Box<&dyn AccountFetching>) -> Result<TotpRequirement, MappedErrors>`
- `enum TotpRequirement { NotRequired, Challenge, Enrollment }` (in `core/src/domain/dtos/`):
  - TOTP enabled+verified → `Challenge` (opt-in users protected too).
  - Else covered by policy → `Enrollment`.
  - Else → `NotRequired`.
- Fetches the account only when needed (verified TOTP short-circuits). Users without account →
  not covered. Also used by TOTP disable to refuse (`covered` ⇒ MYC error).

### 3. Hosted-login second-factor stage (TOTP-03/04/06)

- **DTO**: `core/src/domain/dtos/hosted_login/hosted_login_second_factor.rs`
  ```rust
  pub struct HostedLoginSecondFactor {
      pub email: Email,
      pub stage: HostedLoginSecondFactorStage, // Challenge | Enrollment
      pub failed_attempts: u8,
      /// SHA-256 of the secret this session generated (Enrollment only).
      pub enrollment_secret_digest: Option<String>,
  }
  ```
  `HostedLoginSession.second_factor: Option<HostedLoginSecondFactor>` with `#[serde(default)]`
  (sessions in flight during upgrade deserialize fine).
- **`HostedLoginSession::check_code(code, authorization_code, second_factor: Option<HostedLoginSecondFactorStage>)`**:
  on match, `None` → authorization (today's behavior); `Some(stage)` → set `second_factor`, clear
  `email_code`, **no** authorization. New outcome `HostedLoginCodeOutcome::SecondFactorRequired`
  / `HostedLoginCodeCheck::SecondFactorRequired(session)`.
- **Repo `HostedLoginSessionInvalidation`**:
  - `check_code_and_issue_authorization_code(.., second_factor)` — gains the param; on
    `SecondFactorRequired` the row expiration moves to `now + HOSTED_LOGIN_SECOND_FACTOR_TTL_SECONDS`
    (600 s; enrollment needs time).
  - `reserve_second_factor_attempt(session_id) -> FetchResponseKind<HostedLoginSession>` — under
    `FOR UPDATE`: increments `failed_attempts` **before** the TOTP is checked; NotFound when absent
    or exhausted. Pre-charging bounds parallel guesses to `MAX_FAILED_HOSTED_LOGIN_ATTEMPTS` even
    though TOTP verification (async decrypt) runs outside the DB transaction.
  - `complete_second_factor(session_id, authorization_code, expires)` — sets `authorization`,
    clears `second_factor`, moves expiration to the auth-code TTL.
  - Implemented in both diesel adapters (JSON column → no migration).
- **Use-cases** (`core/src/use_cases/role_scoped/beginner/hosted_login/`):
  - `verify_hosted_login_code` — before the atomic check, reads the session's pending email,
    loads the user (if any) and calls `evaluate_totp_requirement`; passes the stage in. The lookup
    result never changes the response for a wrong code (no enumeration).
  - `prepare_hosted_login_totp_enrollment(session_id)` — for the enrollment page: ensure user
    exists (`ensure_principal_user_by_email`); if `second_factor.enrollment_secret_digest` is
    `None`, **always generate a fresh secret** (`provision_pending_totp`, overwriting any
    pre-existing unverified secret, which may have been planted via the old RPC IDOR) and store
    its SHA-256 digest on the session; if the digest is set and matches the user's unverified
    secret, reuse it (stable across reloads within this session, TOTP-06 AC3). Returns otpauth
    URL + QR base64.
  - `verify_hosted_login_totp(session_id, csrf, code)` — CSRF check → `reserve_second_factor_attempt`
    → `verify_totp_code` → on success: if Enrollment, mark TOTP verified (`update_mfa`); then
    `complete_second_factor`. Returns `Verified(session) | Rejected(session) | NotFound`.
- **Handlers** (`ports/api/src/rest/hosted_login/`) — post/redirect/get, so F5 and wrong codes
  never re-POST the consumed email code:
  - `submit_code_url.rs` — new arm: `303 → GET /_adm/hosted-login/totp`, **keeping** the session
    cookie (unlike `redirect_to_client`, which removes it).
  - `second_factor_page_url.rs` (new, `GET /_adm/hosted-login/totp`) — reads the session by
    cookie and renders `web/hosted-login-totp.html` (Challenge) or calls the enrollment use-case
    and renders `web/hosted-login-totp-enroll.html`; error page when no pending stage.
  - `submit_totp_url.rs` (new, `POST /_adm/hosted-login/totp`, form `csrf_token`, `code`) →
    redirect to client (reuse `redirect_to_client`, extracted to its own file
    `redirect_to_client.rs` since two handlers use it), or re-render the same page with an error
    (`render_second_factor_page.rs`, shared by GET and POST), or error page.
- Templates: `templates/web/hosted-login-totp.html`, `hosted-login-totp-enroll.html` (same style
  and language handling as `hosted-login-code.html`).

### 4. TOTP primitives extraction (TOTP-06/07/17/19)

- `core/src/use_cases/shared/totp/provision_pending_totp.rs` — body of `totp_start_activation`
  minus email lookup/notification; reuses unverified secret if present.
- `core/src/use_cases/shared/totp/verify_totp_code.rs` — decrypt + match the code against the
  skew window (clock read once), shared by finish-activation, disable and hosted login. Returns
  the matched time step; steps `<=` `Totp::Enabled.last_verified_step` are refused (replay
  protection, T21b) and every accepted code persists its step through a conditional write
  (`compare_and_update_mfa`; `false` ⇒ rejected).
- Existing REST/RPC `totp_start_activation`, `totp_finish_activation`, `totp_disable` become thin
  wrappers. **IDOR fix**: REST + RPC take the email from the authenticated profile
  (`profile.owners` primary email); `params.email` removed from RPC params/OpenRPC.
- **Tenant DEK/AAD**: verified — every REST/RPC TOTP path already passes `tenant_id = None`
  (system DEK + `build_aad(None, ..)`); hosted login does the same, so secrets decrypt
  consistently. The `tenant_id` parameter is removed from the shared primitives to make that
  invariant structural.
- `totp_disable` refuses when `evaluate_totp_requirement` says covered (new native error code).
- `totp_check_token` use-case, REST `/totp/check-token` and RPC `totpCheckToken` **removed** (they
  only existed to upgrade the password temporary JWT).

### 5. Password removal (TOTP-10..14)

- **Domain**: `enum Provider { External(String), Internal }` (unit variant). `PasswordHash`
  renamed **`SecretHash`** (still Argon2) — remains the hasher of token secrets in
  `UserRelatedMeta` and `AccountRelatedMeta`. `hash_user_password` → `hash_secret`.
- **Removed**: use-cases `check_email_password_validity`, `start_password_redefinition`,
  `check_token_and_reset_password`; `UserUpdating::update_password`; password-change token
  (`PasswordChangeTokenMeta`, `MultiTypeMeta::PasswordChange`, `create_password_change_token`,
  invalidation); REST `/login`, `/start-password-reset`, `/reset-password`; RPC
  `checkEmailPasswordValidity`, `startPasswordRedefinition`, `checkTokenAndResetPassword`;
  `MyceliumLoginResponse` (no remaining user); `password` field of `create_default_user` body;
  `email/password-reset-*` templates (3 locales); now-unused native error codes are kept reserved
  (never reuse codes) but marked deprecated.
- **`create_default_user`** (unauthenticated endpoint): provider name becomes **mandatory**
  (external IdP issuer only). Without the password branch, allowing `Internal` here would let
  anyone pre-create local users for any email without proving ownership; local users are created
  only by hosted login.
- **`ensure_principal_user_by_email`**: creates `Provider::Internal` (sentinel hash gone).
  Existing `Provider::External` users logging in via hosted login are **allowed** (D-4).
- **CLI**: `accounts create-seed-account` **removed** (D-2); `rpassword` dependency dropped.
- **Migration**:
  - Postgres `sql/migrations/2026MMDD_01_drop_password_hash.sql` (idempotent): drop constraint
    `unique_user_password_hash`, drop column `identity_provider.password_hash`; folded into
    `up.sql`. Mapping: `name IS NULL` ⇒ `Internal`, `Some(name)` ⇒ `External(name)`.
  - SQLite `migrations/2026-MM-DD-000000_drop_password_hash/` — table rebuild (SQLite cannot drop
    a column that participates in a UNIQUE constraint): create new table, copy `user_id, name`,
    drop old, rename.
  - Former password users keep their `user_id`/account → hosted login finds them by email.

### 6. Magic-link removal and bootstrap (TOTP-08/09/15)

- **Removed**: REST `magic-link/{request,display,verify}`, `web/magic-link-display*.html`,
  `email/magic-link-request.*` (3 locales).
- **Kept, renamed, internal**: the email one-time code becomes
  `core/src/use_cases/super_users/staff/bootstrap/{request_bootstrap_email_code,verify_bootstrap_email_code}.rs`
  (token type `MagicLinkToken` → `EmailOwnershipToken`; adapters' token repos renamed
  accordingly), with a code-only email `email/bootstrap-email-code.*` (3 locales; no display URL).
- **`bootstrap_complete`**: verify secret → verify bootstrap code → `claim_staff_bootstrap` →
  **`200 {}`, no JWT** (the page calls `response.json()`; a bodyless 204 would make it report
  failure). `bootstrap_request_code` stops building the magic-link display URL.
  `templates/web/instance-bootstrap-claim.html` copy updated ("check your email for the code"). The page already discards the token and tells the operator to log
  in normally; the first normal hosted login then hits Enrollment when `"staff"` is covered —
  which satisfies "no session before TOTP" (TOTP-09).

### 6b. Telegram login refuses covered accounts (TOTP-21)

- `login_via_telegram` resolves an **account** by Telegram id and returns a connection string with
  that account's scope; a linked Staff/Manager account would bypass TOTP. When the account type is
  covered by `requiredFor`, the use-case refuses with a coded error (`exp_true`). Uncovered
  accounts are unaffected.

### 6c. Staff resets another user's TOTP (TOTP-22)

- **Use-case**: `core/src/use_cases/super_users/staff/user/reset_user_totp.rs` —
  `reset_user_totp(profile, target_email, ...)`: requires `profile.is_staff`; refuses
  `target == profile owner` (self-reset would defeat the factor); sets `Totp::Disabled` via
  `update_mfa`; emits a resource audit event (`emit_resource_audit_event`, event
  `user.totp_reset`, performed_by = staff) and notifies the target by email
  (`email/mfa-reset-by-staff.*`, 3 locales).
- **RPC**: `staff.users.resetTotp { email }` in the staff dispatcher + OpenRPC entry;
  REST counterpart only if the staff scope already mirrors RPC methods in REST (follow existing
  staff endpoints).
- **As built (T23)**: the staff scope does mirror RPC in REST, so `POST
  /_adm/staffs/users/reset-totp { email }` (204) was added. Audit event follows the existing
  convention — `ResourceAuditResourceType::User`, `ResourceAuditEventKind::Updated`, metadata
  `{"action": "reset_user_totp"}` — rather than a new `user.totp_reset` event name. Errors:
  non-staff `MYC00019`, own email or own user id `MYC00018`, unknown target `MYC00009`, failed
  email `MYC00010` (reported after the reset is applied, like the other TOTP notices; retry is
  safe).
- Covered target's next hosted login goes through forced enrollment again.
- Last-staff case is not solved (documented): with a single staff who lost the device, recovery
  is a documented SQL procedure in the book.

### 7. Webapp (TOTP-16)

- `LoginPage` → hosted login only (`useHostedLogin`); delete `services/auth/magic-link.ts`, its
  i18n keys (en/pt-br/es) and tests referencing it.
- Regenerate `src/services/openapi/mycelium-schema.d.ts`; `yarn build` + `yarn lint`.
- Webapp PR merges **before** the gateway release (hosted login already exists in the gateway,
  so the webapp change is backwards-compatible).

### 8. Docs / release (TOTP-20)

- Book chapters 03, 04, 10, 11, 18, 23 (+ pt-BR where translated), `redoc-intro.md`,
  `test/openrpc/schema.json`, CHANGELOG "BREAKING". Next gateway release: **10.0.0**.

---

## Error Handling Strategy

| Error Scenario | Handling | User Impact |
|---|---|---|
| Wrong TOTP code | Attempt pre-charged; page re-rendered with error | "Code not right", retry |
| Attempts exhausted / session expired | Session NotFound → `render_hosted_login_error` | Restart login from email |
| TOTP secret undecryptable (KEK rotated) | Use-case error logged; error page; **never** authorizes | Cannot log in; operator runs `migrate-dek` |
| Account fetch fails at `/code` | Error page (fail closed) | Retry |
| Disable TOTP while covered | New native error code, `exp_true` | Clear message in API |
| RPC caller passes another email | Param no longer exists | — |
| Config `requiredFor` unknown value | Boot fails (serde) | Operator fixes config |

---

## Tech Decisions

| ID | Decision | Choice | Rationale |
|---|---|---|---|
| D-1 | Where TOTP is enforced | Session stage before auth code | No pre-MFA token exists → no middleware/claims; one choke point |
| D-2 | CLI `create-seed-account` | Remove | Staff bootstrap supersedes it; password prompt has no meaning anymore |
| D-3 | Bootstrap | Keep own page; internal email code; no JWT | Page discards the token today; avoids needing an OAuth client/PKCE for bootstrap; TOTP enrollment happens at first normal login |
| D-4 | `Provider::External` user in hosted login | Allow | Email ownership is the native factor; blocking would lock out users created via IdP |
| D-5 | TOTP brute force | Pre-charged attempt counter, max 5, 600 s stage TTL | Bounds parallel guesses despite async verify outside the row lock |
| D-6 | Opt-in TOTP users | Challenged even if not covered | Users who enrolled expect it to be enforced |
| D-7 | Token-secret hasher | Rename `PasswordHash` → `SecretHash` | Keeps Argon2 hashing of tokens; name tells the truth |
| D-8 | SQLite column drop | Table rebuild migration | SQLite limitation on UNIQUE columns |

### Known limitations (documented, not addressed)

- ~~TOTP code replay within its 30 s window across two sessions~~ — now prevented (T21b): the
  last accepted time step is stored in `Totp::Enabled.last_verified_step` and codes of that step
  or older are refused. Every success write is a compare-and-set on the `mfa` column
  (`UserUpdating::compare_and_update_mfa`), so of two parallel requests with the same code only
  one wins, and a write-back can never restore an old secret over a concurrent staff reset or
  disable; the loser fails closed.
- Single staff who lost the authenticator: no peer to reset it → documented SQL procedure only.
