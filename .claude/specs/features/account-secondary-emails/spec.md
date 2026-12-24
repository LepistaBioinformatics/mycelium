# Account Secondary Emails Specification

Issue: LepistaBioinformatics/mycelium#315

## Problem Statement

A person who owns more than one working email address (or signs in through a second
identity provider that reports another address) ends up with one account per address.
Downstream services key their data on `Profile.acc_id`, so they see unrelated people:
two workspaces, two sets of invitations, two histories. The data model already allows
several users on one account (`user.account_id`, `user.is_principal`, `Profile.owners`),
but nothing puts a second user there, and sign-in promotes any non-principal user to a
second principal.

## Goals

- [ ] A signed-in user adds another address to their own account after proving they own it,
      and then signs in with either address and lands on the same account with the same access.
- [ ] One address belongs to at most one account, enforced by the database.
- [ ] No address added this way weakens the account's second factor.

## Out of Scope

| Feature | Reason |
| --- | --- |
| Merging two existing accounts | Different feature (data migration of tenants, grants, history). |
| Staff/manager operations on another user's addresses | Only the account's own person manages them in v1. |
| Webapp screens | Separate webapp issue once the RPC methods ship. |
| SDK changes | `Owner` already carries `is_principal`; the profile shape does not change. |
| Telegram and federation links | Telegram resolves by account already; federation joins instances, not addresses. |
| Magic links | No magic-link flow exists; the 6-digit code pattern is reused. |

---

## User Stories

### P1: Add an address with proof ⭐ MVP

**User Story**: As a signed-in user, I want to add another email address I own to my account
so that I can sign in with it later.

**Acceptance Criteria** (`MAIL-*`):

1. MAIL-01: WHEN a user with an account requests to add an address THEN the system SHALL send
   an 8-digit code to that address, valid for the same lifetime as the staff bootstrap email
   code and bounded by `MAX_FAILED_EMAIL_OWNERSHIP_ATTEMPTS` failed attempts.
2. MAIL-02: The code SHALL be bound to the purpose "add account email", the caller's account
   id and the address. A hosted-login or bootstrap code SHALL NOT confirm an addition, and an
   addition code SHALL NOT complete any other flow.
3. MAIL-03: WHEN the address already belongs to another account THEN the request SHALL
   answer exactly as in the success case and send no code, so the caller cannot learn that
   the address is registered; the confirmation then fails as an invalid code.
4. MAIL-04: WHEN the address is already on the caller's account, or the account already
   holds the maximum number of addresses (10, principal included) THEN the request SHALL be
   refused with a native error code.
5. MAIL-05: WHEN the user confirms with the right address and code THEN the system SHALL add
   a non-principal, active user with that address to the caller's account.
6. MAIL-06: WHEN the address exists as a user with no account THEN confirming SHALL attach
   that user to the caller's account as non-principal and discard its own TOTP and known
   devices (the account's apply, see LOGIN-03).
7. MAIL-07: WHEN an address is added THEN the system SHALL email the principal address a
   notice naming the added address, and record an audit event.
8. MAIL-08: WHEN an address is added THEN the profile cache entries of every address of the
   account SHALL be invalidated.
9. MAIL-09: WHEN a code for the same account and address was issued less than 60 seconds
   ago, OR 5 wrong codes were already entered against the unexpired codes of that account
   and address, OR the account already has 5 unexpired codes, OR the address already has,
   over every account, 20 unexpired codes or 20 wrong codes entered against its unexpired
   codes THEN the request SHALL be refused with a native error code and no mail sent. A
   code replaced by a newer one for the same account and address SHALL never be accepted
   again and SHALL keep counting toward these limits until it expires (requesting a new
   code does not restore spent attempts). The address-wide ceilings sit above what one
   account can reach (its own wrong codes stop at 5 per address), so one account spending
   its budget SHALL block only itself, never another account adding the same address.
   These are issuance conditions: codes already issued keep their own 5 attempts, so one
   address takes at most 100 wrong codes (20 codes x 5 attempts) within one code lifetime.

**Independent Test**: Sign in as user A, add address B, read the code from the mail sink,
confirm; the list operation shows A (principal) and B.

### P1: Sign in with any address ⭐ MVP

**User Story**: As a person with two addresses on one account, I want to sign in with either
one and land on the same account.

**Acceptance Criteria** (`LOGIN-*`):

1. LOGIN-01: WHEN a hosted login completes for an address that is a non-principal user with
   an account THEN the system SHALL keep it non-principal and SHALL NOT create a new account
   or user for it.
2. LOGIN-02: WHEN a hosted login completes for an unknown address, or for a user with no
   account THEN the current behaviour SHALL be kept (create or activate a principal user).
3. LOGIN-03: WHEN a non-principal address signs in THEN TOTP verification and enrollment
   SHALL use the account's TOTP, stored on the principal user; an account under the TOTP
   policy SHALL require it whichever address signs in.
4. LOGIN-04: Known devices and new-device detection SHALL be the account's (principal
   user's); the new-device alert SHALL go to the principal address and name the address
   that signed in.
5. LOGIN-05: Every login event SHALL record which address was used.
6. LOGIN-06: WHEN an external identity provider reports a secondary address THEN the
   request SHALL resolve to the account's profile.

**Independent Test**: With B added to A's account, a hosted login with B returns a token
whose profile has A's `acc_id`; A's TOTP is asked if enabled; B stays non-principal.

### P1: The profile is the account's ⭐ MVP

**User Story**: As a downstream service, I want the profile resolved from any address of an
account to be the same account with the same access.

**Acceptance Criteria** (`PROF-*`):

1. PROF-01: WHEN a profile is resolved from a secondary address THEN it SHALL be active
   (given an active account) and carry the account's `acc_id`.
2. PROF-02: `owners` SHALL list every user of the account, the address that signed in
   first; `is_principal` marks the principal.
3. PROF-03: Licensed resources SHALL include the grants sent to any address of the account,
   without duplicates.
4. PROF-04: `tenants_ownership` SHALL include the tenants owned by any user of the account.
5. PROF-05: Lookups of a user or profile by email SHALL be deterministic: one address maps
   to at most one account, and a user with an account wins over one without.

**Independent Test**: Invite B as guest on a tenant; sign in with A; the profile carries
that grant. Make B a tenant owner; the profile resolved from A lists that tenant.

### P1: List and remove addresses ⭐ MVP

**Acceptance Criteria** (`MANAGE-*`):

1. MANAGE-01: The list operation SHALL return the account's addresses with `is_principal`
   and creation date.
2. MANAGE-02: WHEN removing the principal, the address of the current session, or an
   address that owns a tenant THEN the system SHALL refuse with a native error code.
3. MANAGE-03: WHEN a secondary address is removed THEN its user SHALL be deleted, the
   profile cache of every address of the account (including the removed one) invalidated,
   the principal notified, and an audit event recorded.

### P2: Make another address the principal

**Acceptance Criteria**:

1. MANAGE-04: WHEN a user makes a secondary address of their account the principal THEN in
   one transaction the old principal SHALL become secondary, the new one principal, and the
   account's TOTP and known devices SHALL move to the new principal.
2. MANAGE-05: The change SHALL invalidate the profile cache of every address of the account
   and record an audit event.

### P1: Integrity fixes the feature depends on

1. DATA-01: Account deletion SHALL anonymize every user of the account, not one.
2. DATA-02: A database constraint SHALL guarantee one address belongs to at most one
   account (users with no account excluded); the migration SHALL stop with a clear message
   if existing rows violate it.
3. DATA-03: Postgres (full, postgres-only) and SQLite (standalone) SHALL behave the same.

---

## Edge Cases

- WHEN two accounts confirm the same address at the same time THEN exactly one SHALL succeed
  (constraint), the other fails as an invalid code.
- WHEN a new code is requested for the same address and account THEN the previous one SHALL
  stop working.
- WHEN the caller has no account (user without account) THEN add SHALL be refused.
- WHEN a removed address signs in again THEN it is an unknown address (LOGIN-02).
- WHEN the address is the caller's own principal THEN MAIL-04 applies.
- WHEN guest grants exist on a removed address THEN they stay with that address and leave
  the account's profile.

---

## Requirement Traceability

| Requirement ID | Story | Phase | Status |
| --- | --- | --- | --- |
| MAIL-01..09 | P1: Add an address | Design | Pending |
| LOGIN-01..06 | P1: Sign in with any address | Design | Pending |
| PROF-01..05 | P1: Profile is the account's | Design | Pending |
| MANAGE-01..03 | P1: List and remove | Design | Pending |
| MANAGE-04..05 | P2: Make principal | Design | Pending |
| DATA-01..03 | P1: Integrity | Design | Pending |

**Coverage:** 31 total, 0 mapped to tasks.

---

## Success Criteria

- [ ] End-to-end test: add, confirm, sign in with the secondary address, same `acc_id`,
      grants and tenants of both addresses in the profile.
- [ ] All gate checks pass in full, postgres-only and standalone modes.
