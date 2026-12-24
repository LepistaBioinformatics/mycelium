# Account Secondary Emails Design

**Spec**: `.claude/specs/features/account-secondary-emails/spec.md`
**Context**: `.claude/specs/features/account-secondary-emails/context.md`
**Status**: Approved

---

## Architecture Overview

An account keeps one principal user and up to nine non-principal ("secondary") users in
`public.user`. Three new concepts carry the feature:

- **Account email code**: the existing email ownership token, bound to an account. A code
  with `accountId` confirms an addition; one without it stays the staff bootstrap code.
- **Second factor holder**: the user whose TOTP and known devices apply to a login. For a
  secondary address it is the account's principal user; otherwise it is the user itself.
- **Secondary user**: a non-principal user whose account *has* a principal. A
  non-principal user on an account with no principal is a legacy, not-yet-activated
  principal and keeps today's upgrade behaviour.

```mermaid
graph TD
    A[beginners.accounts.emails.add] --> B[request_account_email_addition]
    B -->|free or orphan| C[TokenRegistration: code bound to account]
    C --> D[email/account-email-code]
    E[beginners.accounts.emails.confirm] --> F[confirm_account_email_addition]
    F --> G[TokenInvalidation: consume code for account + email]
    G --> H[UserRegistration::attach_secondary_user]
    H --> I[notice to principal + audit + evict account profiles]
    L[hosted login / external IdP with secondary address] --> M[ensure_principal_user_by_email keeps it secondary]
    M --> N[resolve_second_factor_holder -> principal TOTP and devices]
    P[profile from any address] --> Q[get_from_email: owners = all account users]
    Q --> R[grants + tenant ownership merged over owners' emails]
```

---

## Code Reuse Analysis

| Component | Location | How to use |
| --- | --- | --- |
| `EmailOwnershipTokenMeta` + Postgres/SQLite invalidation | `core/src/domain/dtos/token/token/email_ownership_token.rs`, `adapters/*/repositories/token/token_invalidation.rs` | Add optional `account_id`; bootstrap queries filter `accountId IS NULL` |
| `request_bootstrap_email_code` / `verify_bootstrap_email_code` | `core/src/use_cases/super_users/staff/bootstrap/` | Pattern for code request/confirm |
| `dispatch_notification` | `core/src/use_cases/support/dispatch_notification.rs` | Code mail, added/removed notices |
| `update_own_account_name` + REST/RPC wiring | `core/.../beginner/account/`, `ports/api/src/rest/role_scoped/beginners/account_endpoints.rs`, `ports/api/src/rpc/*` | End-to-end pattern for each operation |
| `AffectedProfiles::of_account` | `ports/api/src/affected_profiles.rs` | Already returns every user email of an account; used for all evictions |
| `emit_resource_audit_event` | `core/src/use_cases/shared/audit/` | `ResourceAuditResourceType::User`, kinds Created/Deleted/Updated; no schema change |
| `UserDeletion::delete` | user ports | Remove a secondary address (hard delete; devices and events cascade) |
| `fetch_profile_from_email` | `core/src/use_cases/service/profile/` | Merge grants/tenants over owners |

---

## Components

### 1. Data layer

**Migration `20261223_01_account_secondary_emails.sql`** (Postgres, folded into `up.sql`)
and SQLite migration `2026-12-23-000000_account_secondary_emails`:

- Account deletion already anonymizes a user as `{user_id}-deleted` (unique per user), so
  anonymizing every user of the account (DATA-01) keeps both unique constraints. No
  secondary users exist before this release, so deleted accounts hold no leftovers.
- Pre-check: if any `email` appears on two rows with non-null `account_id`, `RAISE
  EXCEPTION` naming the count and the query to list them (DATA-02).
- `CREATE UNIQUE INDEX IF NOT EXISTS unique_user_email_with_account ON public.user (email)
  WHERE account_id IS NOT NULL` (SQLite supports partial indexes too).
- `ALTER TABLE login_event ADD COLUMN IF NOT EXISTS email TEXT` (nullable; old rows keep
  NULL) (LOGIN-05).

**Deterministic lookups (PROF-05)**: every query that picks one user by email orders
`account_id IS NULL` last (`get_user_by_email`, `get_not_redacted_user_by_email`,
`get_or_create`, `ProfileFetching::get_from_email` already inner-joins account).

### 2. Ports (core/src/domain/entities/user/)

| Port | New method | Notes |
| --- | --- | --- |
| `UserFetching` | `list_account_users(account_id) -> Vec<User>` | Redacted, principal first, then `created` |
| `UserFetching` | `get_not_redacted_principal_of_account(account_id) -> FetchResponseKind<User>` | For the second factor holder |
| `UserRegistration` | `attach_secondary_user(account_id, email) -> User` | Inserts a non-principal active user with `Provider::Internal`, or attaches an orphan (`account_id IS NULL`) row and clears its `mfa`; unique violation -> `FetchResponseKind`-style "taken" result |
| `UserUpdating` | `transfer_principal(account_id, new_principal_id)` | One transaction: swap `is_principal`, move `mfa`, re-point `known_device` (dropping duplicates by digest) and `login_event` rows to the new principal |
| `TokenRegistration` | `create_account_email_code(meta, expires)` | Marks earlier codes for the same account + email superseded (kept, never accepted, until they expire) in the same transaction as the throttle check and insert; account codes are 8 digits |
| `TokenInvalidation` | `get_and_invalidate_account_email_code(account_id, email, code)` | Same consume/penalize logic, filtered by `accountId` |
| `AccountDeletion` (adapter only) | anonymize every user of the account | DATA-01 |

`EmailOwnershipTokenMeta` gains `account_id: Option<Uuid>` (`#[serde(default,
skip_serializing_if = "Option::is_none")]`); existing bootstrap reads add
`meta->>'accountId' IS NULL`.

### 3. Core use cases — `core/src/use_cases/role_scoped/beginner/account_email/`

One file each (screaming architecture):

- `request_account_email_addition(profile, email, life_cycle, ...)`: refuses a caller
  without account; address equal to one of the account's users -> MYC00053; 10 users ->
  MYC00054. If the address belongs to another account (lookup by email with account),
  returns `Ok(())` without sending (MAIL-03). Throttle (MAIL-09), all
  counted over unexpired account codes, superseded and exhausted ones included: a code for
  the same account + address issued less than 60 s ago; 5 wrong codes summed over the codes
  of the same account + address; 5 codes on the account; 20 codes on the address over every
  account; or 20 wrong codes summed over the address's codes -> MYC00059. One account alone
  cannot block an address for other accounts: its own wrong codes stop at 5 per address,
  below the address-wide ceiling. The check runs in the same adapter call and transaction that creates the code,
  serialized per account and per address (Postgres: advisory locks on the account, then the
  address; SQLite: an IMMEDIATE transaction). A new code marks the earlier codes of the same
  account + address `superseded`: they are never accepted nor penalized again but stay until
  they expire, so reissuing never restores spent attempts. Otherwise creates the 8-digit
  code (lifetime from the bootstrap code's setting) and sends `email/account-email-code`.
- `confirm_account_email_addition(profile, email, code, ...)`: consumes the code (invalid
  or exhausted -> MYC00055, same answer when the address is taken); `attach_secondary_user`
  ("taken" -> MYC00055); notice `email/account-email-added` to the principal; audit `User`
  Created `{"action":"add_account_email"}`. Returns the new user.
- `list_account_emails(profile, ...)`: `list_account_users`.
- `remove_account_email(profile, session_email, user_id, ...)`: target must be a user of the
  caller's account; principal -> MYC00056; `session_email` -> MYC00057; owns a tenant
  (`list_tenants_ownership(email)` non-empty) -> MYC00058; delete; notice
  `email/account-email-removed` to the principal; audit Deleted.
- `make_account_email_principal(profile, user_id, ...)` (P2): `transfer_principal`; audit
  Updated.

Errors are new native codes MYC00053–MYC00059 (details below).

### 4. Sign-in — core

- `core/src/use_cases/role_scoped/beginner/user/resolve_second_factor_holder.rs`:
  `resolve_second_factor_holder(user, user_fetching) -> User`: if the user is non-principal
  and its account has a principal, returns that principal (not redacted); else the user.
- `ensure_principal_user_by_email`: a found non-principal user whose account has a
  principal is returned unchanged (`upgraded = false`) (LOGIN-01); other branches unchanged
  (LOGIN-02).
- TOTP paths use the holder (LOGIN-03): `verify_hosted_login_code` (decides whether a
  challenge/enrollment is due), `check_hosted_login_totp_code`, `verify_hosted_login_totp`,
  `prepare_hosted_login_totp_enrollment`, `session_pending_totp`, and the beginner
  `totp_*` operations through `fetch_registered_user`'s callers.
- Staff `reset_user_totp` (by email) resets the holder's TOTP, so a staff reset given a
  secondary address resets the account's second factor.
- The beginner `totp_*` operations act on the holder: a secondary session that disables
  TOTP disables the account's TOTP (the account has one second factor, per context.md).
- `list_own_login_events(email)` lists the holder's events, so every address sees the
  account's history.
- `register_login(user, ...)`: known devices, novelty and the login event use the holder's
  id; the event stores `user.email` as the address used; the new-device alert goes to the
  holder's address and the template receives `signed_in_email` (LOGIN-04/05).

### 5. Profile — adapters + core

- `ProfileFetching::get_from_email` (Postgres and SQLite): resolve the user and account as
  today, then load every user of the account; `owners` = signed-in user first, then the
  rest (principal first); `is_active = owner.is_principal || account has a principal`
  (PROF-01/02).
- `fetch_profile_from_email`: keeps today's parallel calls for the signed-in email; when the
  profile has more than one owner, fetches grants and tenant ownership for the other
  owners' emails in parallel and merges them, dropping duplicates by
  (tenant, account, role) for grants and tenant id for ownership (PROF-03/04). Single-email
  accounts make exactly today's calls.

### 6. Ports/api

- REST under the beginners account scope:
  `POST /accounts/emails` (add), `POST /accounts/emails/confirm`, `GET /accounts/emails`,
  `DELETE /accounts/emails/{user_id}`, `PATCH /accounts/emails/{user_id}/principal`.
- Every address operation requires an interactive sign-in
  (`require_interactive_account_owner`): a connection-string header is refused, the
  bearer email is resolved and must be one of the profile's owners (403 / -32401).
  A principal change notifies the previous and the new principal.
- JSON-RPC: `beginners.accounts.emails.add|confirm|list|remove|makePrincipal`, params
  structs, dispatcher arms, OpenRPC entries, snapshot regenerated.
- Eviction classification: confirm, remove, makePrincipal = `Evicts` (via
  `AffectedProfiles::of_account`, computed before the call so the removed address is
  included); add, list = `DoesNotEvict`.
- `ProfileEvictionReason::AccountEmails` (new variant).
- **Eviction fan-out (blocking for PROF-03/04)**: since a profile now carries grants and
  tenant ownership of every address of the account, evicting one address must evict all
  of them. `ProfileSubjectsFetching` gains `emails_sharing_account_with(&[email]) ->
  Vec<String>` (the given emails plus every user email on their accounts), and
  `ProfileCacheEviction::evict` expands its subjects through it before bumping
  generations. One place covers every existing site (`of_guest`, `of_guest_flags`,
  `of_guest_role`, `of_tenant_owner`, `of_principal_upgrade`, ...). Test: revoking a grant
  sent to A evicts B's cached profile. This ships in the same PR as the profile merge.
- The session email for remove comes from the authenticated request
  (`authenticated_email(req)` / profile `owners[0]`).

### 7. Templates and docs

- `templates/{en-us,pt-br,es}/email/account-email-code.{jinja,subject}`,
  `account-email-added.*`, `account-email-removed.*`; `new-device-login.jinja` mentions the
  address used when it differs from the recipient.
- Docs: new book section on account email addresses (en + pt-BR), `14-json-rpc.md`
  method table, `17-error-codes.md` (+ po files), login tracking chapter.

---

## Data Models

```rust
pub struct EmailOwnershipTokenMeta {
    pub email: Email,
    pub code: String,
    #[serde(default)]
    pub failed_attempts: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<Uuid>,   // new: Some => account email addition
}
```

`login_event.email TEXT NULL` + `LoginEvent.email: Option<Email>`.

---

## Error Handling Strategy

| Code | Scenario | HTTP / JSON-RPC |
| --- | --- | --- |
| MYC00053 | Address already on this account | 409 / 409 |
| MYC00054 | Account already has the maximum number of addresses (10) | 409 / 409 |
| MYC00055 | Account email code invalid, expired, exhausted, or address unavailable | 400 / -32602 |
| MYC00056 | The principal address cannot be removed | 409 / 409 |
| MYC00057 | The address of the current session cannot be removed | 409 / 409 |
| MYC00058 | The address owns a tenant; transfer ownership first | 409 / 409 |
| MYC00059 | Too many address verification codes requested; retry later | 429 / 429 |

Caller without account: existing "account not found" path (no new code). Public error code
count assertions (`list_public_error_codes.rs`, `match_native_error_codes.rs`) go from 39 to
46.

---

## Tech Decisions

| Decision | Choice | Rationale |
| --- | --- | --- |
| Code storage | Extend `EmailOwnershipTokenMeta` with `account_id` | Reuses consume/penalize logic and the token table; no new table |
| Second factor | Resolve the holder at read time | No data duplication; swap of principal moves one row's `mfa` |
| Grants and tenants of other addresses | Core merges per-owner calls | No port signature change for the other callers (notifications, federation, managers) that are per-address by design |
| Legacy non-principal users | Secondary only when the account has a principal | Old accounts whose only user is non-principal keep being upgraded at login |
| Uniqueness | Partial unique index on `email` where `account_id IS NOT NULL` | Closes the race of two accounts confirming one address |
