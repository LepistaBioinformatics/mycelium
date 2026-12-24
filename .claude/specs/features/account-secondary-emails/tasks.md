# Account Secondary Emails Tasks

**Design**: `.claude/specs/features/account-secondary-emails/design.md`
**Status**: Done (PR1 #316, PR2 #317, PR3 #318, PR4 #319, PR5 API + docs)

Delivery: 5 stacked PRs against `develop` (one branch each, merged in order). Every PR ends
with the full gate set (`.claude/rules/gate-checks.md`): fmt, workspace tests, federation,
postgres-only + rate-limit, standalone + rate-limit. Postgres repository changes also run
their live tests against a disposable Postgres (`MYC_TEST_DATABASE_URL`).

Quick gate per task: `cargo test -p <crate>` for the crates touched.

---

## Execution Plan

```
PR1 data          T1 → T2 → T3
PR2 add/confirm   T4 → T5 → T6 → T7 → T8 → T9
PR3 sign-in       T10 → T11 → T12
PR4 profile       T13 → T14 → T15
PR5 API + docs    T16 → T17 → T18
```

PRs depend on the previous one; tasks inside a PR are sequential (shared crates, one
working tree, one cargo target).

---

## PR1 — data integrity (branch `feat/315-account-emails-data`)

### T1: Migration ✅ for unique address and login event email
**What**: Postgres `sql/migrations/20261223_01_account_secondary_emails.sql` (pre-check
raising on duplicates, partial unique index `unique_user_email_with_account`,
`login_event.email TEXT NULL`), folded into `sql/up.sql`; SQLite migration
`2026-12-23-000000_account_secondary_emails`; diesel `schema.rs` / models for
`login_event.email`.
**Requirement**: DATA-02, LOGIN-05 (column only)
**Done when**: migration idempotent; up.sql and migration agree; live test proves a second
account cannot hold the same email; sqlite migration runs in standalone tests.
**Tests**: live (Postgres), unit (sqlite) **Gate**: quick + live

### T2: Deterministic ✅ lookups by email
**What**: order `account_id IS NULL` last in `get_user_by_email`,
`get_not_redacted_user_by_email`, `get_or_create` (Postgres + SQLite).
**Requirement**: PROF-05
**Done when**: live test with an orphan row and an account row returns the account row.
**Tests**: live **Gate**: quick + live

### T3: Account deletion ✅ anonymizes every user
**What**: `anonymize_user` loops over every user of the account (Postgres + SQLite).
**Requirement**: DATA-01
**Done when**: live test with two users on one account: both anonymized.
**Tests**: live **Gate**: full (PR1 end)

---

## PR2 — add and confirm (branch `feat/315-account-emails-add`)

### T4: Account-bound email ownership code ✅
**What**: `EmailOwnershipTokenMeta.account_id: Option<Uuid>`; bootstrap queries
(Postgres + SQLite) add `accountId IS NULL`.
**Requirement**: MAIL-02
**Done when**: serde round-trip without the field; a bootstrap code lookup ignores an
account-bound record (live test).
**Tests**: unit + live **Gate**: quick

### T5: Token ports for account email codes ✅
**What**: `TokenRegistration::create_account_email_code(meta, expires)` returning
`Created | Throttled` (60 s per account+address, 5 unexpired per account, replaces earlier
codes for the same pair, one transaction); `TokenInvalidation::
get_and_invalidate_account_email_code(account_id, email, code)`; Postgres + SQLite + mocks.
**Requirement**: MAIL-01, MAIL-02, MAIL-09
**Done when**: live tests: throttle, replacement, wrong account refused, attempts exhaust.
**Tests**: live + unit **Gate**: quick + live

### T6: User ports for account users ✅
**What**: `UserFetching::list_account_users`, `get_not_redacted_principal_of_account`;
`UserRegistration::attach_secondary_user` (insert or attach orphan, clears `mfa`, "taken"
result on unique violation); `UserUpdating::transfer_principal` (swap, move `mfa`,
re-point `known_device` and `login_event`). Postgres + SQLite + mocks.
**Requirement**: MAIL-05, MAIL-06, MANAGE-01, MANAGE-04
**Done when**: live tests for each method incl. orphan absorption and taken address.
**Tests**: live **Gate**: quick + live

### T7: Native error codes MYC00053–MYC00059 ✅
**What**: enum + messages/details, HTTP and JSON-RPC mapping with tests, public count
assertions 39 → 46, `17-error-codes.md` + po files.
**Requirement**: MAIL-04, MAIL-09, MANAGE-02
**Tests**: unit **Gate**: quick

### T8: Request and confirm use cases + templates ✅
**What**: `account_email/request_account_email_addition.rs`,
`confirm_account_email_addition.rs`; templates `account-email-code`,
`account-email-added` in en-us, pt-br, es; audit event.
**Requirement**: MAIL-01..07, MAIL-09
**Done when**: unit tests (mocks): taken address answers Ok and sends nothing; duplicate
on own account; limit; throttle; confirm creates/attaches; notice and audit emitted.
**Tests**: unit **Gate**: quick

### T9: List, remove, make principal use cases + template ✅
**What**: `list_account_emails.rs`, `remove_account_email.rs`,
`make_account_email_principal.rs`; template `account-email-removed`.
**Requirement**: MANAGE-01..05
**Done when**: unit tests for each refusal (principal, session address, tenant owner,
other account's user) and success paths.
**Tests**: unit **Gate**: full (PR2 end)

---

## PR3 — sign-in (branch `feat/315-account-emails-sign-in`)

### T10: Second factor holder and no promotion ✅
**What**: `user/resolve_second_factor_holder.rs`; `ensure_principal_user_by_email` keeps a
secondary user (account has a principal) unchanged; legacy path unchanged.
**Requirement**: LOGIN-01, LOGIN-02
**Tests**: unit **Gate**: quick

### T11: TOTP paths use the holder ✅
**What**: `verify_hosted_login_code`, `check_hosted_login_totp_code`,
`verify_hosted_login_totp`, `prepare_hosted_login_totp_enrollment`, `session_pending_totp`,
beginner `totp_*` (via `fetch_registered_user` callers), staff `reset_user_totp`.
**Requirement**: LOGIN-03
**Done when**: unit tests: secondary login challenged with the principal's TOTP; enrollment
from a secondary stores on the principal; staff reset by secondary email resets principal.
**Tests**: unit **Gate**: quick

### T12: Login tracking follows the holder ✅
**What**: `register_login` uses the holder for devices/novelty/event, stores the address
used; `list_own_login_events` lists the holder's events; new-device template gets
`signed_in_email` (3 locales); `LoginEvent.email` in DTO and adapters.
**Requirement**: LOGIN-04, LOGIN-05
**Tests**: unit + live **Gate**: full (PR3 end)

---

## PR4 — profile (branch `feat/315-account-emails-profile`)

### T13: Profile owners and activity ✅
**What**: `get_from_email` (Postgres + SQLite) lists all account users as owners
(signed-in first), `is_active` per design.
**Requirement**: PROF-01, PROF-02, LOGIN-06
**Tests**: live **Gate**: quick + live

### T14: Merge grants and tenant ownership ✅
**What**: `fetch_profile_from_email` fetches and merges for other owners, deduplicated;
single-owner path unchanged.
**Requirement**: PROF-03, PROF-04
Also order the tenant-owner lookup by email in `repositories/tenant/tenant_deletion.rs`
(Postgres + SQLite), still `.first()` without ordering (found in PR1).
**Tests**: unit **Gate**: quick

### T15: Eviction fan-out ✅
**What**: `ProfileSubjectsFetching::emails_sharing_account_with` (Postgres + SQLite) and
expansion inside `ProfileCacheEviction::evict`.
**Requirement**: MAIL-08 (and correctness of PROF-03/04)
**Done when**: test: evicting A also bumps B's generation.
**Tests**: unit + live **Gate**: full (PR4 end)

---

## PR5 — API and docs (branch `feat/315-account-emails-api`)

### T16: REST endpoints ✅
**What**: five handlers under beginners accounts, OpenAPI registration,
`ProfileEvictionReason::AccountEmails`, `AffectedProfiles::of_account` evictions,
classification tables.
**Requirement**: all user-facing
**Tests**: unit (classification) **Gate**: quick

### T17: JSON-RPC methods ✅
**What**: method names, params, dispatcher arms, OpenRPC entries, snapshot regenerated,
classification.
**Tests**: unit + snapshot **Gate**: quick

### T18: Docs ✅
**What**: book chapter on account email addresses (en + pt-BR po), `14-json-rpc.md`,
login tracking chapter; `msgfmt --check`, mdbook build en and pt-BR.
**Tests**: none **Gate**: full (PR5 end)

---

## Validation

| Task | Depends on (definition) | Diagram | ✓ |
| --- | --- | --- | --- |
| T2 | T1 | T1 → T2 | ✅ |
| T3 | T2 | T2 → T3 | ✅ |
| T4..T9 | PR1, previous task | sequential | ✅ |
| T10..T12 | PR2 | sequential | ✅ |
| T13..T15 | PR3 | sequential | ✅ |
| T16..T18 | PR4 | sequential | ✅ |

Every code task carries its tests in the same task; no `[P]` tasks (shared working tree).
