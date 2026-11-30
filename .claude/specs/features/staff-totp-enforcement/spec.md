# Staff TOTP Enforcement (and native-login cleanup) Specification

## Problem Statement

TOTP is fully implemented (storage, activation, check, disable) but no login flow that is
actually used enforces it: hosted login, magic link and staff bootstrap mint full JWTs without a
second factor, and the only flow that reads TOTP (password `/login`) issues a "temporary" token
that is a full session. Staff and managers — the most privileged accounts — log in with a single
factor. Meanwhile, password login and magic link survive as unused or redundant native flows that
widen the attack surface and would each need their own TOTP step.

## Goals

- [ ] An operator can require TOTP for `Staff` and/or `Manager` accounts via `config.toml`; when
      required, no session is issued to such an account without a valid TOTP code.
- [ ] Hosted login is the **single** native login flow (password login and magic link removed),
      so the TOTP step and the device tracking (see `new-device-login-alert`) live in one place.
- [ ] Close the TOTP RPC IDOR.

## Out of Scope

| Feature | Reason |
|---|---|
| TOTP for users of external OIDC IdPs | Gateway never sees their login; MFA is the IdP's job |
| TOTP challenge for Telegram connection strings | Platform-bound credential; covered accounts are refused instead (TOTP-21) |
| TOTP policy for `TenantManager` or arbitrary roles | D4; can be added to the same config list later |
| Recovery codes / WebAuthn / SMS | New factor types; separate feature |
| TOTP self-service UI in the webapp | Enrollment happens in hosted-login pages; webapp only shows status |

---

## User Stories

### P1: Configurable TOTP requirement ⭐ MVP

**User Story**: As an operator, I want to declare in `config.toml` which privileged account types
must use TOTP, so that I can harden staff/manager access per deployment.

**Acceptance Criteria**:

1. WHEN `[auth.totp] requiredFor` is absent THEN the gateway SHALL behave as `requiredFor = []`
   (no requirement; default off, backwards-compatible boot).
2. WHEN `requiredFor` contains an unknown value THEN config loading SHALL fail with a clear error.
3. WHEN `requiredFor` contains `"staff"` THEN accounts with `AccountType::Staff` SHALL be subject
   to the requirement; WHEN it contains `"manager"` THEN `AccountType::Manager` **and**
   `AccountType::Staff` SHALL be subject to it (manager implies staff).
4. WHEN all three example configs and the docker dev config are read THEN each SHALL document the
   option (commented example).

**Independent Test**: boot with/without the key and with an invalid value.

---

### P1: TOTP challenge in hosted login ⭐ MVP

**User Story**: As a staff/manager with TOTP enrolled, I want hosted login to ask for my TOTP code
after the email code, so that a stolen inbox alone cannot open my session.

**Acceptance Criteria**:

1. WHEN the email code is verified AND the user's account type is covered by `requiredFor` AND
   TOTP is enabled+verified THEN hosted login SHALL render a TOTP page and SHALL NOT issue the
   authorization code yet.
2. WHEN a valid TOTP code is submitted THEN hosted login SHALL issue the authorization code and
   continue the existing OAuth redirect.
3. WHEN an invalid code is submitted THEN the page SHALL re-render with an error; WHEN failed
   attempts reach the limit (same `MAX_FAILED_*` pattern as the email code) THEN the hosted-login
   session SHALL be invalidated and the user restarts from the email step.
4. WHEN the user is NOT covered by `requiredFor` but has TOTP enabled+verified THEN hosted login
   SHALL also challenge (opt-in users are protected too).
5. WHEN the user is not covered and has no TOTP THEN hosted login SHALL behave exactly as today.
6. WHEN the TOTP step is pending THEN no JWT, auth code or other session artifact SHALL exist.

**Independent Test**: config `requiredFor=["staff"]`, staff with TOTP → login shows TOTP page;
wrong code ×N → session reset; right code → token issued.

---

### P1: Forced TOTP enrollment ⭐ MVP

**User Story**: As a staff/manager without TOTP whose deployment requires it, I want hosted login
to walk me through enrollment, so that I am never locked out and never logged in unprotected.

**Acceptance Criteria**:

1. WHEN the email code is verified AND the account is covered AND TOTP is not enabled+verified
   THEN hosted login SHALL render an enrollment page with a QR code (and the otpauth secret as
   text) and SHALL NOT issue the authorization code.
2. WHEN the user submits a valid code from the authenticator THEN TOTP SHALL be stored as
   enabled+verified (encrypted with the system DEK when the account has no tenant) and hosted
   login SHALL issue the authorization code.
3. WHEN the enrollment page is reloaded within the same hosted-login session THEN the same pending
   secret SHALL be shown (no secret churn); a new session MAY generate a new secret.
4. WHEN failed confirmation attempts reach the limit THEN the session SHALL be invalidated.

**Independent Test**: fresh staff, `requiredFor=["staff"]` → enrollment page → scan → code →
logged in; next login → challenge page.

---

### P1: Staff bootstrap on hosted login ⭐ MVP

**User Story**: As the operator of a fresh instance, I want the staff bootstrap to authenticate
through hosted login, so that it keeps working after magic link is removed and the first staff is
enrolled in TOTP when the policy requires it.

**Acceptance Criteria**:

1. WHEN the bootstrap secret is valid THEN bootstrap SHALL prove the operator's email ownership
   with an internal one-time email code (no public magic-link route) before
   `claim_staff_bootstrap`, and SHALL NOT issue a session (design D-3).
2. WHEN `requiredFor` contains `"staff"` THEN the bootstrapped user's first hosted login SHALL
   pass through forced enrollment before any session is issued.
3. WHEN bootstrap is already claimed or the secret is wrong THEN behavior SHALL match today's
   (401 / error page).

**Independent Test**: empty DB + bootstrap secret → full claim through hosted login, with and
without the TOTP policy.

---

### P1: Remove password login ⭐ MVP

**User Story**: As a maintainer, I want password authentication removed entirely, so that there is
no unused credential path to attack or maintain.

**Acceptance Criteria**:

1. THEN REST `POST /_adm/beginners/users/login`, `/start-password-reset`, `/reset-password`, the
   `password` field of user creation, and RPC `checkEmailPasswordValidity`,
   `startPasswordRedefinition`, `checkTokenAndResetPassword` SHALL no longer exist (OpenAPI,
   OpenRPC, `test/openrpc/schema.json` updated).
2. THEN `check_email_password_validity`, `start_password_redefinition`,
   `check_token_and_reset_password`, `UserUpdating::update_password`, the password-change token
   type and the `password-reset-*` email templates (all locales) SHALL be removed.
3. THEN `Provider::Internal` SHALL carry no password hash; the token-secret hasher currently named
   `PasswordHash` SHALL survive under a name that describes its real use.
4. WHEN the migration runs (Postgres migration + folded into `up.sql`; SQLite migration) THEN
   stored password hashes SHALL be discarded and existing internal users SHALL remain loadable as
   `Provider::Internal`.
5. WHEN a user previously created with a password logs in via hosted login THEN login SHALL
   succeed (same user id, same account).
6. THEN CLI `accounts create-seed-account` SHALL stop prompting for a password (or be removed in
   favor of staff bootstrap — decided in Design).
7. WHEN hosted login is used by a user whose provider is `Provider::External` THEN behavior SHALL
   be defined and tested (Design decides: allow or reject with a coded error).

---

### P1: Remove magic link ⭐ MVP

**User Story**: As a maintainer, I want magic link removed, so that hosted login is the only
native login and no flow bypasses TOTP.

**Acceptance Criteria**:

1. THEN magic-link REST endpoints (request/display/verify), their RPC methods if any, use-cases,
   web/email templates (all locales) and token types SHALL be removed.
2. THEN the webapp `LoginPage` SHALL use hosted login only; `services/auth/magic-link.ts` and
   related i18n keys SHALL be removed; regenerated OpenAPI types SHALL compile (`yarn build`,
   `yarn lint`).

---

### P1: Close TOTP RPC IDOR ⭐ MVP

**Acceptance Criteria**:

1. WHEN any `beginners.users.totp*` RPC method or REST TOTP endpoint is called THEN the target
   user SHALL be the authenticated profile's owner; a different `email` param SHALL be rejected
   (or the param removed).

---

### P2: Prevent disabling required TOTP

**Acceptance Criteria**:

1. WHEN a user covered by `requiredFor` calls TOTP disable (REST or RPC) THEN the gateway SHALL
   refuse with a coded error.
2. WHEN `/totp/check-token` exists only to upgrade the removed temporary password JWT THEN it SHALL
   be removed (no JWT minting outside hosted login).

---

### P2: Staff resets another user's TOTP

**User Story**: As a staff, I want to reset the TOTP of a user who lost their authenticator, so
that they can enroll again without database surgery.

**Acceptance Criteria**:

1. WHEN a staff calls the reset for another user's email THEN that user's TOTP SHALL become
   disabled, an audit event SHALL be recorded and the user SHALL be notified by email.
2. WHEN a non-staff calls it THEN it SHALL be refused.
3. WHEN a staff targets themselves THEN it SHALL be refused.
4. WHEN the reset user is covered by `requiredFor` THEN their next hosted login SHALL force
   enrollment.

---

## Edge Cases

- WHEN an account is promoted to Staff/Manager after its last login THEN the next hosted login
  SHALL apply the policy (policy is evaluated at login, never cached).
- WHEN a user has no account yet (first hosted login creates it) THEN the user is not covered.
- WHEN the TOTP secret cannot be decrypted (KEK rotated before `migrate-dek`) THEN login SHALL fail
  with a coded error, not bypass the challenge.
- WHEN the hosted-login session expires during the TOTP step THEN the user restarts from email.

---

## Requirement Traceability

| ID | Story | Phase | Status |
|---|---|---|---|
| TOTP-01 | Config `[auth.totp] requiredFor`, default `[]`, strict values | Design | Pending |
| TOTP-02 | Config documented in all example tomls | Design | Pending |
| TOTP-03 | Hosted-login TOTP challenge before auth code | Design | Pending |
| TOTP-04 | Challenge attempt limit → session invalidated | Design | Pending |
| TOTP-05 | Opt-in (non-covered) TOTP users also challenged | Design | Pending |
| TOTP-06 | Forced enrollment page (QR + secret), stable within session | Design | Pending |
| TOTP-07 | Enrollment stores verified TOTP (system DEK when tenant-less) | Design | Pending |
| TOTP-08 | Bootstrap via internal email code, no session issued | Design | Pending |
| TOTP-09 | Bootstrapped staff enrolls TOTP at first hosted login when covered | Design | Pending |
| TOTP-10 | Remove password REST/RPC/use-cases/templates | Design | Pending |
| TOTP-11 | `Provider::Internal` without hash; rename token-secret hasher | Design | Pending |
| TOTP-12 | Migration PG + up.sql + SQLite; former password users log in via hosted login | Design | Pending |
| TOTP-13 | CLI seed account without password | Design | Pending |
| TOTP-14 | Hosted login behavior for `Provider::External` users | Design | Pending |
| TOTP-15 | Remove magic link (gateway) | Design | Pending |
| TOTP-16 | Webapp LoginPage hosted-only, regenerated types | Design | Pending |
| TOTP-17 | TOTP endpoints bound to authenticated user (IDOR) | Design | Pending |
| TOTP-18 | Refuse TOTP disable when required | Design | Pending |
| TOTP-19 | Remove `/totp/check-token` JWT minting | Design | Pending |
| TOTP-20 | Docs book + redoc intro updated; major version noted | Design | Pending |
| TOTP-21 | Telegram login refuses accounts covered by `requiredFor` | Design | Pending |
| TOTP-22 | Staff-only RPC to reset another user's TOTP (audit + email) | Design | Pending |

**Coverage:** 22 total, 0 mapped to tasks.

---

## Success Criteria

- [ ] With `requiredFor = ["staff", "manager"]`, there is no code path that issues a session to a
      Staff/Manager account without a verified TOTP code (verified by tests on every token-issuing
      handler).
- [ ] `grep -ri "password" core/src ports/api/src` returns only token-secret hashing and unrelated
      secret fields.
- [ ] Gate checks green on gateway and webapp.
