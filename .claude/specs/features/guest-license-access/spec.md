# Guest License Access Specification

**Issues:** LepistaBioinformatics/mycelium#264 (per-guest permit/deny flags) and #258 (pending
invitations grant access)
**Scope:** Large — `core`, `adapters/diesel_postgres`, `adapters/diesel_sqlite`, `ports/api`,
`docs/book`. Ships in one PR into `develop`, after the `ports/api` Phase 0 refactor
(`../api-port-modularization/proposal.md`).
**Status:** Implemented 2026-12-05 — decisions D1–D6; awaiting review and commit approval

---

## Problem Statement

Both issues are about what a guest's license really grants.

**#264.** Permit and deny flags live on `guest_user_on_account`, one row per invited user per
subscription account, and reach downstream services in `x-mycelium-profile`. They cannot be used:

- In Postgres the columns are `JSONB[]` while the Diesel models bind `text[]`, so every write
  fails (`column "deny_flags" is of type jsonb[] but expression is of type text[]`), and a value
  written by SQL is read back as the binary jsonb form (`\x01"flag"`), which never matches.
- `updateFlagsFromSubscriptionAccount` addresses a role on an account, not a guest, and refuses
  with `MYC00018` as soon as the role has more than one guest on the account.
- Listing guests does not return their flags.
- Nothing stops a flag containing `,`, `&`, `=` or `?`, which breaks the compact license URL
  form (`&pf=a,b`).

**#258.** An invitation creates a license with `verified = false`, and nothing enforces the
acceptance: profiles are loaded with pending licenses, no `Profile` filter reads `verified`, the
router role gate only checks that some license exists, and the same profile goes downstream.
Accepting an invitation is a formality.

## Goals

- [ ] A subscriptions manager can set and read flags for one guest; flags round-trip through
      both databases into the profile.
- [ ] An operator can require accepted invitations, at runtime, in every build mode; when on, a
      pending license grants nothing on REST, JSON-RPC, MCP, downstream routes or federation.

## Out of Scope

| Item | Reason |
|---|---|
| Webapp flag editor (#264 item 4) | Separate webapp work; the API here is what it needs |
| SDK changes (py / js / go) | D3: the gateway strips pending licenses from the header, so the SDK contract is unchanged |
| Validating flags already stored | Validation is on write; stored values are left as they are |
| TOML key for the verification policy | D2: the policy lives in `instance_settings`; no config file entry |
| Crate split of `ports/api` | Measured not worth it (`../api-port-modularization/proposal.md` §8) |

---

## Decisions

| # | Decision | Source |
|---|---|---|
| D1 | Verification enforcement defaults to **off**; when off, the gateway logs a deprecation warning at boot saying the next major turns it on. Release stays minor. | user, 2026-12-05 |
| D2 | The policy is stored in `instance_settings` (key `account.requireVerifiedLicenses`), switched by a staff-only JSON-RPC method, read through a short in-process cache. Works in full, postgres-only and standalone (SQLite gains settings writes). | user, 2026-12-05 |
| D3 | When enforcing, the gateway removes pending licenses from `x-mycelium-profile`; SDKs and the signature fixtures do not change (the fixtures contain no pending license — checked). | user, 2026-12-05 |
| D4 | Flag alphabet `^[a-z0-9][a-z0-9._:-]{0,63}$`, checked on write only. | issue #264, default |
| D5 | Federation peers receive only accepted grants when enforcing. | default |
| D6 | Postgres flag columns become `TEXT[]` (migration with a temporary conversion function; `USING` refuses subqueries — verified on Postgres 16). | issue #264 addendum, verified |

---

## User Stories

### P1: Flags work in Postgres ⭐ MVP

**User story:** As a subscriptions manager, I want flags I set to be stored and read back intact,
so that downstream services can filter on them.

**Acceptance criteria:**

1. WHEN flags are written through the use case on Postgres THEN the write SHALL succeed and the
   `licensed_resources` view SHALL return them as plain strings.
2. WHEN the migration runs on a database built from the previous `up.sql` with jsonb flag values
   THEN each element SHALL become the string it encoded (`'"a-b"'::jsonb` → `a-b`), NULL SHALL
   stay NULL and empty SHALL stay empty.
3. WHEN the migration runs twice THEN the second run SHALL succeed without changes.
4. WHEN a fresh install uses `up.sql` THEN the schema SHALL match the migrated one.

**Independent test:** live Postgres test (`MYC_TEST_DATABASE_URL`) writing flags through the
repository and reading them through `licensed_resources`; migration test on a container loaded
with the previous `up.sql`.

### P1: Flags per guest ⭐ MVP

**User story:** As a subscriptions manager, I want to set flags for one guest of a role, so that
two members with the same role can get different features.

**Acceptance criteria:**

1. WHEN `email` is given THEN the system SHALL update only the row of that guest
   (`guest_user.email` + `guest_role_id` + `account_id`, unique by constraints) and leave the
   other guests of the role untouched.
2. WHEN `email` is given and no such guest exists on the account THEN the system SHALL answer
   `MYC00018` (not found variant).
3. WHEN `email` is omitted and the role has exactly one guest THEN behaviour SHALL match today.
4. WHEN `email` is omitted and the role has several guests THEN the system SHALL answer
   `MYC00018` with a message telling the caller to pass `email`.
5. WHEN a flag does not match D4 THEN the system SHALL refuse the whole call with a new public
   error code naming the invalid flag, and store nothing.
6. WHEN flags are updated THEN the REST and JSON-RPC ports SHALL accept `email`, and the REST
   OpenAPI response type SHALL be `GuestUserOnAccount` (today it wrongly says `GuestUser`).

### P1: Read flags back ⭐ MVP

**User story:** As a UI, I want each listed guest to carry its flags on that account, so that I
can show them before replacing them.

**Acceptance criteria:**

1. WHEN `listGuestOnSubscriptionAccount` (RPC) or its REST twin returns guests THEN each SHALL
   carry `permitFlags` and `denyFlags` for the listed account (empty lists when none).
2. WHEN the guest has no flags THEN the fields SHALL be empty lists, never absent, in both
   databases.

### P1: Pending licenses grant nothing when enforced ⭐ MVP

**User story:** As an operator, I want invitations to grant access only after they are accepted.

**Acceptance criteria:**

1. WHEN enforcement is on THEN every `Profile` access filter and terminal check SHALL ignore
   licenses with `verified == false`.
2. WHEN enforcement is on and a user's only licenses are pending THEN the router role gates
   (token and body-IdP paths) SHALL answer 403 as for a user with no license.
3. WHEN enforcement is on THEN `x-mycelium-profile` SHALL carry no pending license.
4. WHEN enforcement is on THEN core use cases that read licenses directly
   (`list_notification_issuance_options`, `guest_to_children_account`,
   `fetch_resource_audit_trail`) SHALL ignore pending licenses.
5. WHEN enforcement is on THEN a federation peer resolving grants SHALL receive only accepted
   ones.
6. WHEN enforcement is on THEN `beginners.guests.acceptInvitation` SHALL still find the pending
   license and `beginners.profile.get` SHALL still list pending invitations.
7. WHEN enforcement is off THEN behaviour SHALL match today, byte for byte in the downstream
   header.
8. WHEN a profile comes from the profile cache THEN enforcement SHALL apply to it as well (the
   cache keeps the raw profile; enforcement is applied after reading it).

### P1: Switch enforcement at runtime ⭐ MVP

**User story:** As staff, I want to turn enforcement on and off without a restart.

**Acceptance criteria:**

1. WHEN staff calls the set method THEN the value SHALL be stored in `instance_settings` with
   `updatedBy`, in all three build modes.
2. WHEN a non-staff caller uses the get or set method THEN the system SHALL refuse it.
3. WHEN the value changes THEN every gateway instance SHALL apply it within the documented cache
   bound (in-process cache TTL), without a restart.
4. WHEN no value is stored THEN enforcement SHALL be off (D1) and the boot log SHALL carry the
   deprecation warning.
5. WHEN the stored value cannot be read (database error) THEN the request path SHALL keep the
   last known value and log the error; with no last known value it SHALL use the default.

---

## Edge Cases

- A guest invited to the same account twice with the same role is impossible (constraints
  `unique_guest_user (email, guest_role_id)` + PK `(guest_user_id, account_id)`).
- Email case: the lookup uses the same normalisation as `guestUserToSubscriptionAccount`.
- `permit_flags`/`deny_flags` omitted in the call keep today's meaning (empty list).
- A staff or manager profile short-circuits the filters today; enforcement does not change that.
- Federated grants are translated as `verified: true` and are not affected.

---

## Requirement Traceability

| ID | Story | Status |
|---|---|---|
| GLA-01 | Postgres flag columns `TEXT[]`, migration + `up.sql` + `schema.rs` | Implemented |
| GLA-02 | Migration converts existing jsonb values, idempotent, view re-created and re-granted | Implemented |
| GLA-03 | Live Postgres round-trip test for flags | Implemented |
| GLA-04 | Use case: optional `email` addresses one guest | Implemented |
| GLA-05 | Multi-guest refusal message points to `email` | Implemented |
| GLA-06 | Flag alphabet validation + new public error code | Implemented |
| GLA-07 | REST + RPC + OpenRPC accept `email`; REST response type fixed | Implemented |
| GLA-08 | Guest listing returns flags per account (both databases) | Implemented |
| GLA-09 | Profile filters and terminal checks ignore pending licenses when enforcing | Implemented |
| GLA-10 | Router role gates treat pending-only profiles as unlicensed when enforcing | Implemented |
| GLA-11 | Downstream header strips pending licenses when enforcing | Implemented |
| GLA-12 | Direct readers in core use cases ignore pending licenses when enforcing | Implemented |
| GLA-13 | Federation peers receive only accepted grants when enforcing | Implemented |
| GLA-14 | Invitation flows keep seeing pending licenses | Implemented |
| GLA-15 | `instance_settings` key, SQLite settings writes, cached policy reader | Implemented |
| GLA-16 | Staff-only RPC get/set methods + OpenRPC | Implemented |
| GLA-17 | Boot deprecation warning when enforcement is off | Implemented |
| GLA-18 | Docs (`14-json-rpc.md`, error codes, guests/flags, verification policy) + `pt-BR.po` | Implemented |

## Success Criteria

- [ ] Project gate passes, plus the standalone and postgres-only test lines from CI, with
      `MYC_TEST_DATABASE_URL` set so live Postgres tests run.
- [ ] Migration verified on a database built from the previous `up.sql`.
- [ ] Signature fixtures unchanged (`git diff --stat lib/http_tools/test/mock` empty).
