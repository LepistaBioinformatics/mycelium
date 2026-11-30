# Staff TOTP Enforcement Tasks

**Design**: `.claude/specs/features/staff-totp-enforcement/design.md`
**Status**: In Progress

**Branch**: gateway `feat/staff-totp-enforcement` from `develop`; webapp `feat/hosted-login-only`
from `develop`. **User instruction (2026-11-29): implement all phases sequentially and make one
independent local commit per task** (gate green before each commit; no push). This supersedes the
per-phase commit plan at the bottom and the commit-validation wait for this feature; pushing/PRs
still wait for the user's UAT.

**Gates** (from `.claude/rules/gate-checks.md`):

- **quick**: `cargo test -p <crate> <filter>` for the touched crate.
- **full**: `cargo fmt --all -- --check && cargo build --workspace && cargo test --workspace --all`
  (also `cargo build -p myc-api --no-default-features --features standalone` and
  `--features postgres-only` when adapters change).
- **webapp**: `yarn build && yarn lint` (in `modules/mycelium-webapp`).

**Test convention** (TESTING.md has no mandatory matrix; observed convention adopted):

| Layer | Tests |
|---|---|
| core dtos / use-cases / models | unit (`#[cfg(test)]`, mockall) |
| diesel_sqlite repositories | unit (in-memory SQLite, like `hosted_login/tests.rs`) |
| diesel_postgres repositories | none in-crate (no test DB) → full gate build |
| ports/api handlers, templates | none → full gate + UAT |
| webapp screens | build + lint (existing vitest tests updated if they reference removed code) |

**Parallelism**: one shared working tree and one cargo target dir → Rust tasks run
**sequentially**. Only the webapp task (T24) is `[P]` (different module, no cargo).
Sub-agents: never `git stash` / `checkout` / `reset`.

---

## Execution Plan

### Phase A — Password removal (sequential)

```
T1 → T2 → T3 → T4 → T5 → T6
```

### Phase B — Magic link removal and bootstrap (sequential)

```
T2 → T7 → T8 → T9
```

### Phase C — TOTP policy and hosted-login second factor (sequential)

```
T10 → T11
T9 → T12 → T13
T11, T12 → T14
T15 → T16 → T17
T11, T16 → T18
T12, T16 → T19 → T20
T18, T20 → T21
T20 → T21b
T10 → T22
T12 → T23
```

### Phase D — Webapp, docs, verification

```
T24 [P]  (any time; no gateway dependency)
T6, T21, T22, T23 → T25 → T26
T24 → T26
```

Run order used in Execute: T1 T2 T3 T4 T5 T6 T7 T8 T9 T10 T11 T12 T13 T14 T15 T16 T17 T18 T19
T20 T21 T21b T22 T23 T25 T26, with T24 in parallel.

---

## Task Breakdown

### T1: Rename `PasswordHash` → `SecretHash`

**Status**: Done (1c581c73)

**What**: Rename the Argon2 hasher and `hash_user_password` → `hash_secret` across the workspace;
no behavior change.
**Where**: `core/src/domain/dtos/user.rs` (type), all users (`token/meta/*`, adapters, use-cases).
**Depends on**: None
**Requirement**: TOTP-11
**Done when**:
- [ ] `grep -rn "PasswordHash\|hash_user_password" --include=*.rs` returns nothing
- [ ] Existing tests in `user.rs`, `user_related_meta.rs`, `account_related_meta.rs` pass unchanged
- [ ] Gate: full
**Tests**: unit (existing, renamed)
**Gate**: full

### T2: Remove password login and password reset

**Status**: Done (90c4e0d6)

**What**: Delete REST `/login`, `/start-password-reset`, `/reset-password`; RPC
`checkEmailPasswordValidity`, `startPasswordRedefinition`, `checkTokenAndResetPassword` (method
names, params, dispatcher arms, OpenRPC); use-cases `check_email_password_validity`,
`start_password_redefinition`, `check_token_and_reset_password`; `UserUpdating::update_password`
(trait + 2 adapters); password-change token (`PasswordChangeTokenMeta`,
`MultiTypeMeta::PasswordChange`, `create_password_change_token`, its invalidation in 2
adapters); `email/password-reset-*` templates (3 locales); OpenAPI registrations. Native error
codes kept, doc-commented as deprecated.
**Where**: `core/src/use_cases/role_scoped/beginner/user/`, `core/src/domain/{entities,dtos/token}`,
`adapters/diesel_{postgres,sqlite}/src/repositories/{user,token}/`,
`ports/api/src/rest/role_scoped/beginners/user_endpoints.rs`, `ports/api/src/rpc/**`,
`ports/api/src/openapi/mod.rs`, `templates/*/email/password-reset-*`.
**Depends on**: T1
**Requirement**: TOTP-10
**Done when**:
- [ ] None of the listed symbols/routes/methods exist (grep)
- [ ] `/login` path still referenced only by `MyceliumLoginResponse` users that T9 removes
- [ ] Gate: full (test count may drop only by deleted password tests — list them in the report)
**Tests**: none new (pure deletion)
**Gate**: full

### T3: `Provider::Internal` without hash

**Status**: Done (b6f3c0b5)

**What**: `enum Provider { External(String), Internal }`; `ensure_principal_user_by_email`
creates `Internal`; `create_default_user` drops `password` and requires a provider name (error
otherwise); REST body drops `password`; adapters map `name IS NULL ⇒ Internal` and stop writing
`password_hash`.
**Where**: `core/src/domain/dtos/user.rs`, `ensure_principal_user_by_email.rs`,
`create_default_user/mod.rs`, `user_endpoints.rs`, `adapters/*/repositories/user/*`.
**Depends on**: T2
**Requirement**: TOTP-11, TOTP-14
**Done when**:
- [x] Unit test: `create_default_user` without provider → error
- [x] Unit test: `ensure_principal_user_by_email` creates `Provider::Internal`
- [x] SQLite user repo tests updated (registration/fetch round-trip of `Internal` and `External`)
- [x] Gate: full
**Tests**: unit
**Gate**: full

### T4: Postgres migration — drop `password_hash`

**Status**: Done (2d820a0c)

**What**: `adapters/diesel_postgres/sql/migrations/2026MMDD_01_drop_identity_provider_password_hash.sql`
(idempotent: `DROP CONSTRAINT IF EXISTS unique_user_password_hash`, `DROP COLUMN IF EXISTS
password_hash`), folded into `up.sql`; `schema.rs` and `IdentityProviderModel` updated.
**Depends on**: T3
**Requirement**: TOTP-12
**Done when**:
- [x] Migration applied twice on a dev Postgres without error
- [x] Fresh `up.sql` install has no `password_hash`
- [x] Gate: full + `--features postgres-only` build
**Tests**: none (no in-crate PG tests) — verified by applying the migration
**Gate**: full

### T5: SQLite migration — rebuild `identity_provider`

**Status**: Done (d9a42e22)

**What**: `adapters/diesel_sqlite/migrations/2026-MM-DD-000000_drop_identity_provider_password_hash/{up,down}.sql`
(create new table, copy `user_id, name`, drop, rename; recreate constraints); `schema.rs`, model.
**Depends on**: T4
**Requirement**: TOTP-12
**Done when**:
- [x] Unit test: DB migrated from the previous schema with a user holding a hash → user loads as
      `Provider::Internal`
- [x] Gate: full + `--features standalone` build
**Tests**: unit
**Gate**: full

### T6: Remove CLI `create-seed-account`

**Status**: Done (6ca1375a)

**What**: Delete the CLI subcommand, `create_seed_staff_account` use-case (and its tests) and the
`rpassword` dependency.
**Where**: `ports/cli/src/{main.rs,cmds/accounts.rs}`, `ports/cli/Cargo.toml`,
`core/src/use_cases/super_users/staff/account/create_seed_staff_account.rs`.
**Depends on**: T3
**Requirement**: TOTP-13
**Done when**:
- [x] `grep -rn "create-seed-account\|create_seed_staff_account\|rpassword"` → only CHANGELOG/specs
      (deviation: `rpassword` kept — still hides the `Database URL:` prompt of every CLI
      command in `functions/try_to_resolve_database_url.rs`; docs left for T25)
- [x] Gate: full
**Tests**: none (deletion)
**Gate**: full

### T7: Bootstrap email code (rename magic-link token)

**Status**: Done (2af2c758)

**What**: Rename `MagicLinkToken` → `EmailOwnershipToken` (dto, `TokenRegistration`/
`TokenInvalidation` methods, 2 adapters); move `request_magic_link`/`verify_magic_link` to
`core/src/use_cases/super_users/staff/bootstrap/{request_bootstrap_email_code,verify_bootstrap_email_code}.rs`
without the display URL; new templates `email/bootstrap-email-code.{jinja,subject}` (3 locales).
**Depends on**: T2
**Requirement**: TOTP-08
**Done when**:
- [x] Unit tests: request creates token + dispatches `email/bootstrap-email-code`; verify accepts
      right code once, rejects wrong/expired/reused
- [x] Gate: full
**Tests**: unit
**Gate**: full

### T8: Bootstrap handlers without session

**Status**: Done (4bc5a0e9)

**What**: `bootstrap_request_code` uses T7 (no display URL); `bootstrap_complete` → secret check →
verify code → `claim_staff_bootstrap` → `200 {}` (no `encode_jwt`); update
`templates/web/instance-bootstrap-claim.html` copy ("enter the code from your email").
**Where**: `ports/api/src/rest/instance/{bootstrap_request_code,bootstrap_complete}.rs`, template.
**Depends on**: T7
**Requirement**: TOTP-08, TOTP-09
**Done when**:
- [x] `bootstrap_complete.rs` no longer imports `encode_jwt` / `MyceliumLoginResponse`
- [x] OpenAPI response for complete is `200` empty object (deviation: utoipa annotation
      updated to `BootstrapCompleteResponse {}`, but the `/instance/bootstrap/*` paths were never
      registered in `ApiDoc`, so they do not appear in the generated OpenAPI)
- [x] Gate: full
**Tests**: none (handler) → UAT step U1
**Gate**: full

### T9: Remove magic link and legacy JWT-minting endpoints

**Status**: Done (e9fcb711)

**What**: Delete REST `magic-link/{request,display,verify}`, `web/magic-link-display*.html`,
`email/magic-link-request.*` (3 locales); REST `/totp/check-token`, RPC `totpCheckToken`,
use-case `totp_check_token`; `MyceliumLoginResponse`; OpenAPI/OpenRPC entries.
**Depends on**: T8
**Requirement**: TOTP-15, TOTP-19
**Done when**:
- [x] `grep -rni "magic.link\|magic_link\|totp_check_token\|MyceliumLoginResponse" core ports adapters templates`
      → nothing (except CHANGELOGs)
- [x] `encode_jwt` callers: only `rest/hosted_login/exchange_token_url.rs`
- [x] Gate: full
**Tests**: none (deletion)
**Gate**: full

### T10: `TotpPolicyConfig`

**Status**: Done (95564019)

**What**: `core/src/models/totp_policy_config.rs` (`TotpRequiredAccountTypes`,
`TotpRequiredAccountType { Staff, Manager }`, `covers(&AccountType)` with manager ⇒ staff);
`AuthConfig.totp` with `#[serde(default)]`; commented `[auth.totp]` block in the 3 example tomls +
`config.dev.for-docker.toml`.
**Depends on**: None
**Requirement**: TOTP-01, TOTP-02
**Done when**:
- [x] Unit tests: absent ⇒ empty; `["staff"]` covers Staff only; `["manager"]` covers Manager and
      Staff; TenantManager never covered; unknown value ⇒ deserialization error
- [x] Gate: quick `cargo test -p myc-core totp_policy` + `cargo test -p myc-http-tools auth_config`
**Tests**: unit
**Gate**: quick

### T11: `evaluate_totp_requirement`

**Status**: Done (bd896ed2)

**What**: `TotpRequirement { NotRequired, Challenge, Enrollment }` in
`core/src/domain/dtos/totp_requirement.rs`; use-case
`core/src/use_cases/shared/totp/evaluate_totp_requirement.rs`.
**Depends on**: T10
**Requirement**: TOTP-03, TOTP-05, TOTP-06
**Done when**:
- [x] Unit tests (mock `AccountFetching`): verified TOTP ⇒ Challenge without fetching account;
      covered without TOTP ⇒ Enrollment; uncovered without TOTP ⇒ NotRequired; no account ⇒
      NotRequired; fetch error ⇒ Err
- [x] Gate: quick `cargo test -p myc-core evaluate_totp_requirement`
**Tests**: unit
**Gate**: quick

### T12: Extract TOTP primitives

**Status**: Done (268255d5)

**What**: `core/src/use_cases/shared/totp/{provision_pending_totp,verify_totp_code}.rs` (system
DEK, no `tenant_id` param); `totp_start_activation`, `totp_finish_activation`, `totp_disable`
become thin wrappers.
**Depends on**: T9
**Requirement**: TOTP-06, TOTP-07
**Done when**:
- [x] Unit tests: provisioned secret round-trips through `verify_totp_code` with a code generated
      from it; wrong code ⇒ false; undecryptable secret ⇒ Err (never `true`)
- [x] Gate: quick `cargo test -p myc-core totp`
**Tests**: unit
**Gate**: quick

### T13: Bind TOTP endpoints to the authenticated user (IDOR)

**Status**: Done (4231b97a)

**What**: RPC `totpStartActivation`, `totpFinishActivation`, `totpDisable` take the email from the
authenticated profile; `email` removed from their params + OpenRPC; REST already uses the
credential email — verify and keep.
**Where**: `ports/api/src/rpc/{params,dispatchers,openrpc/methods}/beginners.rs`
**Depends on**: T12
**Requirement**: TOTP-17
**Done when**:
- [x] No `p.email` used in the TOTP dispatcher arms
- [x] Gate: full
**Tests**: none (dispatcher) → UAT step U6
**Gate**: full

### T14: Refuse disabling required TOTP

**Status**: Done (9e082ba0)

**What**: `totp_disable` calls `evaluate_totp_requirement`-style coverage check and refuses with a
new native error code when covered (policy passed from the handler/dispatcher).
**Depends on**: T11, T12
**Requirement**: TOTP-18
**Done when**:
- [x] Unit tests: covered ⇒ coded error, `update_mfa` never called; uncovered ⇒ disabled
- [x] New `NativeErrorCodes` entry documented in `native_error_codes.rs`
- [x] Gate: quick `cargo test -p myc-core totp_disable`
**Tests**: unit
**Gate**: quick

### T15: Hosted-login second-factor stage (DTO)

**Status**: Done (d4f50a30)

**What**: `HostedLoginSecondFactor` + `HostedLoginSecondFactorStage` DTO;
`HostedLoginSession.second_factor` (`#[serde(default)]`); `check_code(.., second_factor)`;
outcome `SecondFactorRequired`; `HostedLoginCodeCheck::SecondFactorRequired`; helpers
`reserve_attempt()` / `complete(authorization_code)`.
**Where**: `core/src/domain/dtos/hosted_login/`
**Depends on**: None
**Requirement**: TOTP-03, TOTP-04, TOTP-06
**Done when**:
- [x] Unit tests: right email code + stage ⇒ no authorization, stage set, email code cleared;
      right code + None ⇒ today's behavior; reserve_attempt exhausts at
      `MAX_FAILED_HOSTED_LOGIN_ATTEMPTS`; old JSON without `secondFactor` deserializes
- [x] Gate: quick `cargo test -p myc-core hosted_login`
**Tests**: unit
**Gate**: quick

### T16: Session repo trait + Postgres implementation

**Status**: Done (98aa7820)

**What**: `HostedLoginSessionInvalidation::check_code_and_issue_authorization_code(.., second_factor, second_factor_expires)`,
`reserve_second_factor_attempt`, `complete_second_factor`, plus
`HostedLoginSessionUpdating::set_enrollment_secret_digest`; Postgres impl with `FOR UPDATE`.
**Where**: `core/src/domain/entities/hosted_login/`, `adapters/diesel_postgres/src/repositories/hosted_login/`
**Depends on**: T15
**Requirement**: TOTP-03, TOTP-04
**Done when**:
- [x] Mock-based callers compile (existing `verify_hosted_login_code` tests updated)
- [x] Gate: full + `--features postgres-only` build
**Tests**: unit (updated mocks)
**Gate**: full

### T17: Session repo SQLite implementation

**Status**: Done (27b8f2ce)

**What**: Same methods in `adapters/diesel_sqlite/src/repositories/hosted_login/`.
**Depends on**: T16
**Requirement**: TOTP-03, TOTP-04
**Done when**:
- [x] `tests.rs`: second-factor stage persists; reserve counts and exhausts; complete issues
      authorization and clears stage; expiration moved to 600 s then to auth TTL
- [x] Gate: full + `--features standalone` build
**Tests**: unit
**Gate**: full

### T18: `verify_hosted_login_code` decides the stage

**Status**: Done (44ae48d3)

**What**: Before the atomic check, load the pending user (not redacted) and call
`evaluate_totp_requirement`; pass stage to repo; return `SecondFactorRequired`.
**Depends on**: T11, T16
**Requirement**: TOTP-03, TOTP-05
**Done when**:
- [x] Unit tests: covered user ⇒ repo called with stage; unknown user ⇒ stage None; wrong CSRF ⇒
      no lookup side effects; lookup error ⇒ Err (fail closed)
- [x] Gate: quick `cargo test -p myc-core verify_hosted_login_code`
**Tests**: unit
**Gate**: quick

### T19: `prepare_hosted_login_totp_enrollment`

**Status**: Done (5e58f2b1)

**What**: New use-case: ensure user; fresh secret when session has no digest (overwrites any
pre-existing unverified secret), store SHA-256 digest on session; reuse when digest matches;
returns otpauth URL + QR base64.
**Depends on**: T12, T16
**Requirement**: TOTP-06, TOTP-07
**Done when**:
- [x] Unit tests: pre-existing unverified secret is NOT reused on first render; second render in
      same session returns same secret; session without Enrollment stage ⇒ NotFound
- [x] Gate: quick
**Tests**: unit
**Gate**: quick

### T20: `verify_hosted_login_totp`

**Status**: Done (b7bfab29)

**What**: New use-case: CSRF → `reserve_second_factor_attempt` → `verify_totp_code` → on success
(Enrollment ⇒ `update_mfa` verified) `complete_second_factor`.
**Depends on**: T19
**Requirement**: TOTP-03, TOTP-04, TOTP-07
**Done when**:
- [x] Unit tests: right code (Challenge) ⇒ Verified + auth code; right code (Enrollment) ⇒ mfa
      marked verified before completing; wrong ⇒ Rejected; exhausted ⇒ NotFound; decrypt error ⇒
      Err and no completion
- [x] Gate: quick
**Tests**: unit
**Gate**: quick

### T21: Hosted-login TOTP pages and routes

**Status**: Done (4df5b6c3)

**What**: `submit_code_url` 303 → `GET /totp` keeping cookie; `second_factor_page_url.rs`
(GET), `submit_totp_url.rs` (POST), `render_second_factor_page.rs`, `redirect_to_client.rs`
(extracted); templates `web/hosted-login-totp.html`, `web/hosted-login-totp-enroll.html`; routes
registered in `hosted_login/mod.rs`; `AuthConfig.totp` passed as `web::Data`.
**Depends on**: T18, T20
**Requirement**: TOTP-03, TOTP-06
**Done when**:
- [x] Gate: full (all three feature sets build)
**Tests**: none (handlers) → UAT steps U2–U5
**Gate**: full

### T21b: TOTP replay protection

**Status**: Done (1ff3230a; review follow-ups 4493d55f and the Postgres row-lock commit after it)

**What**: `Totp::Enabled` gains `last_verified_step: Option<u64>` (inside the `mfa` JSON column,
serde default → no migration; kept by `encrypt_me`/`decrypt_me`/`redact_secrets`).
`verify_totp_code` returns the matched time step (`Option<u64>`) of the skew window, computed once
from the clock, and refuses steps `<=` the stored one. Every accepted code persists its step:
hosted-login challenge and enrollment, REST/RPC finish activation (`mark_totp_verified(user,
step, ..)`); disable writes `Disabled` anyway.
**Follow-up (review)**: every TOTP success write is conditional —
`UserUpdating::compare_and_update_mfa(user_id, expected, new) -> bool` (Postgres: transaction with
`SELECT mfa … FOR UPDATE`; SQLite: IMMEDIATE transaction; both parse the stored value and compare it
structurally with `expected` before writing). `false` fails closed (hosted login `Rejected`, REST/RPC finish `MYC00023`).
This prevents a stale write-back restoring an old secret over a concurrent reset/disable, and only
one of two parallel requests with the same code wins.
**Where**: `core/src/domain/entities/user/user_updating.rs`, `adapters/diesel_{postgres,sqlite}/
src/repositories/user/user_updating.rs`, `core/src/domain/dtos/user.rs`,
`core/src/use_cases/shared/totp/{verify_totp_code,
mark_totp_verified,provision_pending_totp}.rs`, `hosted_login/check_hosted_login_totp_code.rs`,
`user/{refuse_invalid_totp_code,totp_finish_activation}.rs`
**Depends on**: T20
**Requirement**: TOTP-03, TOTP-07
**Done when**:
- [x] Unit tests: same code twice ⇒ second rejected; older step ⇒ rejected; newer step ⇒
      accepted; old JSON (no `lastVerifiedStep`) deserializes; challenge persists the step
- [x] Follow-up: conditional write; unit tests for the `false` path (hosted challenge, hosted
      enrollment, finish activation) and SQLite compare-and-set
- [x] Gate: full
**Tests**: unit
**Gate**: full

### T22: Telegram refuses covered accounts

**Status**: Done (ac728d93)

**What**: `login_via_telegram` receives the policy and refuses covered `account_type` with a coded
error.
**Where**: `core/src/use_cases/gateway/telegram/login.rs`, `ports/api/src/rest/telegram/mod.rs`
**Depends on**: T10
**Requirement**: TOTP-21
**Done when**:
- [x] Unit tests: Staff account + `["manager"]` ⇒ refused; uncovered ⇒ connection string issued
- [x] Gate: quick `cargo test -p myc-core telegram`
**Tests**: unit
**Gate**: quick

### T23: Staff resets another user's TOTP

**Status**: Done (468a9adb)

**What**: `core/src/use_cases/super_users/staff/user/reset_user_totp.rs` (staff only, not self,
`Totp::Disabled`, audit event `user.totp_reset`, email `email/mfa-reset-by-staff.*` 3 locales);
RPC `staff.users.resetTotp` + OpenRPC. As built: REST mirror `POST /_adm/staffs/users/reset-totp`;
audit metadata `{"action": "reset_user_totp"}` (existing convention; see design §6c).
**Depends on**: T12
**Requirement**: TOTP-22
**Done when**:
- [x] Unit tests: non-staff ⇒ refused; self ⇒ refused; staff on other ⇒ `update_mfa(Disabled)`,
      audit emitted, notification dispatched
- [x] Gate: full
**Tests**: unit
**Gate**: full

### T24: Webapp — hosted login only [P]

**What**: `LoginPage` uses only `useHostedLogin`; delete `services/auth/magic-link.ts` and its
i18n keys (en/pt-br/es); update tests that reference it; regenerate
`src/services/openapi/mycelium-schema.d.ts` from the T9+ gateway OpenAPI (if regeneration needs
the running gateway, do it after T21 and note it).
**Where**: `modules/mycelium-webapp/src/`
**Depends on**: None (schema regeneration after T21)
**Requirement**: TOTP-16
**Done when**:
- [ ] `grep -rni "magic" src` → nothing
- [ ] Gate: webapp (`yarn build && yarn lint`, vitest suite passes)
**Tests**: existing unit tests updated
**Gate**: webapp

### T25: Docs, OpenRPC schema, changelog

**Status**: Done (bd2c62b2; scripts ported in the following `test:` commit)

**What**: Book chapters 03, 04, 10, 11, 18, 23 (+ pt-BR translations), `redoc-intro.md`,
`test/openrpc/schema.json`, CHANGELOG `BREAKING` section (removed routes/methods/CLI, 10.0.0),
`[auth.totp]` reference incl. "manager covers staff", TOTP recovery (staff reset + single-staff
SQL procedure), Telegram refusal.
**Depends on**: T6, T21, T22, T23
**Requirement**: TOTP-20
**Done when**:
- [x] `grep -rni "password\|magic.link" docs/book/src` → only historical/explanatory mentions
- [x] OpenRPC schema test (if any) passes; Gate: full
- Note: the crate CHANGELOGs are generated by git-cliff at release (`release.toml`
  pre-release hook) from the `!` commits, so they were not hand-edited; the book lists the
  removals under "Removed in 10.0.0" (chapter 11).
**Tests**: none
**Gate**: full

### T26: Final verification

**Status**: Gateway verified (2026-11-29); awaiting the user's UAT

**What**: Full gate on gateway (3 feature sets) and webapp; run the UAT checklist below with the
user.
**Depends on**: T24, T25
**Done when**:
- [x] All gates green; test counts reported vs. baseline (gateway: fmt, build, 1234 passed /
  0 failed / 2 ignored; postgres-only, standalone, federation builds. Webapp gate is T24's.)
- [ ] User ran UAT and approved → then commit plan

**Postgres smoke (agent, 2026-11-29, at 3d4cd9ce)**: throwaway `postgres:16-alpine`, develop's
`up.sql` + a seeded user with a `password_hash` row, then
`20261129_01_drop_identity_provider_password_hash.sql` (applied twice: idempotent); the
branch `up.sql` also installs on a fresh DB. `myc-api` built `postgres-only`,
`requiredFor = ["staff"]`, codes read from `message_queue` (SMTP unreachable on purpose). All
pass: U1 (200 `{}`, no token, user with `Provider::Internal`, bootstrap page then 404); U2 (QR,
F5 same secret, wrong code 400, right code → redirect → token, MFA stored with
`lastVerifiedStep`); U3 (challenge; the last-used code replayed in a new session is rejected;
5 wrong → "This sign-in can't continue", right code afterwards refused; a code from a later step
logs in; immediate replay rejected); per-email cap counts `secondFactor` sessions (4 pending
second factors + 1 code → 6th email refused, MYC00008); U4 (new user, no TOTP page); U5
(`["manager"]`: staff enrolls, regular unaffected, MYC00044 still); U6 (`totpDisable` →
MYC00044; voluntary RPC enrollment then challenge at login; `resetTotp` → regular user logs in
without TOTP, covered user re-enrolls with a new secret; self reset MYC00018, non-staff
MYC00019); U7 (seeded former password user logs in, same user and account ids). No bugs found.

**UAT checklist** (standalone mode is enough):

- U1 Fresh DB → bootstrap page → email code → "claimed" (no token) → normal hosted login.
- U2 `requiredFor = ["staff"]`, staff without TOTP → enrollment page with QR; F5 keeps the same
  secret; wrong code shows error; right code → logged in.
- U3 Same staff, new login → challenge page; 5 wrong codes → back to email step.
- U4 Regular user without TOTP → login unchanged (no TOTP page).
- U5 `requiredFor = ["manager"]` → staff still challenged.
- U6 RPC `totpDisable` as covered staff → coded error; staff resets another user's TOTP → that
  user re-enrolls on next login.
- U7 Former password user (seed data) logs in via hosted login with the same account.

---

## Validation

### Granularity

| Task | Scope | Status |
|---|---|---|
| T1 | 1 rename (mechanical, many call sites) | ⚠️ OK — single concept |
| T2 | 1 feature deletion across layers | ⚠️ OK — deletion of one cohesive feature; splitting leaves non-compiling states |
| T3 | 1 enum change + its 2 constructors | ✅ |
| T4 | 1 migration | ✅ |
| T5 | 1 migration | ✅ |
| T6 | 1 CLI command | ✅ |
| T7 | 1 token rename + 2 use-cases moved | ⚠️ OK — cohesive |
| T8 | 2 handlers of one flow | ✅ |
| T9 | 1 deletion set | ⚠️ OK — deletion |
| T10 | 1 config struct | ✅ |
| T11 | 1 use-case + its enum | ✅ |
| T12 | 2 primitives extracted | ✅ |
| T13 | 1 dispatcher change | ✅ |
| T14 | 1 rule in 1 use-case | ✅ |
| T15 | 1 DTO | ✅ |
| T16 | 1 trait + 1 impl | ✅ |
| T17 | 1 impl | ✅ |
| T18 | 1 use-case | ✅ |
| T19 | 1 use-case | ✅ |
| T20 | 1 use-case | ✅ |
| T21 | 1 page flow (handlers + 2 templates) | ⚠️ OK — untestable apart |
| T21b | 1 DTO field + 1 primitive rule | ✅ |
| T22 | 1 rule | ✅ |
| T23 | 1 use-case + RPC | ✅ |
| T24 | 1 screen | ✅ |
| T25 | docs | ✅ |
| T26 | verification | ✅ |

### Diagram-Definition Cross-Check

| Task | Depends On (body) | Diagram | Status |
|---|---|---|---|
| T1 | None | start of A | ✅ |
| T2 | T1 | T1 → T2 | ✅ |
| T3 | T2 | T2 → T3 | ✅ |
| T4 | T3 | T3 → T4 | ✅ |
| T5 | T4 | T4 → T5 | ✅ |
| T6 | T3 | A chain (after T5; T3 satisfied) | ✅ |
| T7 | T2 | T2 → T7 | ✅ |
| T8 | T7 | T7 → T8 | ✅ |
| T9 | T8 | T8 → T9 | ✅ |
| T10 | None | start | ✅ |
| T11 | T10 | T10 → T11 | ✅ |
| T12 | T9 | T9 → T12 | ✅ |
| T13 | T12 | T12 → T13 | ✅ |
| T14 | T11, T12 | T11, T12 → T14 | ✅ |
| T15 | None | start | ✅ |
| T16 | T15 | T15 → T16 | ✅ |
| T17 | T16 | T16 → T17 | ✅ |
| T18 | T11, T16 | T11, T16 → T18 | ✅ |
| T19 | T12, T16 | T12, T16 → T19 | ✅ |
| T20 | T19 | T19 → T20 | ✅ |
| T21 | T18, T20 | T18, T20 → T21 | ✅ |
| T21b | T20 | T20 → T21b (added after review) | ✅ |
| T22 | T10 | T10 → T22 | ✅ |
| T23 | T12 | T12 → T23 | ✅ |
| T24 | None | [P] | ✅ |
| T25 | T6, T21, T22, T23 | → T25 | ✅ |
| T26 | T24, T25 | → T26 | ✅ |

### Test Co-location

| Task | Layer | Convention | Task says | Status |
|---|---|---|---|---|
| T1 | core dtos | unit | unit (existing) | ✅ |
| T2 | deletion | none | none | ✅ |
| T3 | core + sqlite | unit | unit | ✅ |
| T4 | PG migration | none | none (applied twice) | ✅ |
| T5 | sqlite migration | unit | unit | ✅ |
| T6 | deletion | none | none | ✅ |
| T7 | core use-cases | unit | unit | ✅ |
| T8 | handlers | none | none + UAT | ✅ |
| T9 | deletion | none | none | ✅ |
| T10 | core models | unit | unit | ✅ |
| T11 | core use-case | unit | unit | ✅ |
| T12 | core use-cases | unit | unit | ✅ |
| T13 | dispatcher | none | none + UAT | ✅ |
| T14 | core use-case | unit | unit | ✅ |
| T15 | core dto | unit | unit | ✅ |
| T16 | trait + PG | unit (mocks) | unit | ✅ |
| T17 | sqlite repo | unit | unit | ✅ |
| T18–T20 | core use-cases | unit | unit | ✅ |
| T21b | core dto + primitive | unit | unit | ✅ |
| T21 | handlers/templates | none | none + UAT | ✅ |
| T22, T23 | core use-cases | unit | unit | ✅ |
| T24 | webapp | build/lint + existing | updated tests | ✅ |
| T25 | docs | none | none | ✅ |

---

## Commit plan (only after UAT approval)

Gateway `feat/staff-totp-enforcement` → PR into `develop`, one commit per phase:

1. `refactor(core)!: rename PasswordHash to SecretHash` (T1)
2. `feat(auth)!: remove password login` (T2–T6)
3. `feat(auth)!: remove magic link; bootstrap proves email with an internal code` (T7–T9)
4. `feat(auth): enforce TOTP for staff and managers in hosted login` (T10–T22)
5. `feat(staff): reset another user's TOTP` (T23)
6. `docs: TOTP policy and removed login flows` (T25)

Webapp `feat/hosted-login-only` → PR into `develop` (T24), merged before the gateway release.
Monorepo pointer PR after both merge.

---

## Follow-ups (2026-11-29)

Cleanups approved after T26, one local commit each.

| # | Change | Status |
|---|---|---|
| C1 | Remove email-confirmation activation (`check_token_and_activate_user`, REST `validate-activation-token`, RPC `beginners.users.checkTokenAndActivateUser`, `EmailConfirmationTokenMeta`, `UserRelatedMeta`, `activation-code` templates) | Done (fbe6b9ad) |
| C2 | Remove temporary JWT support (`encode_jwt` `is_temporary`, `tmpExpiresIn`; the config key is ignored, not rejected) | Done (dc5a81a3) |
| C3 | Register the staff bootstrap endpoints in the OpenAPI (`request-code`, `complete`; the HTML page stays undocumented like the hosted login pages) | Done (7e8d9789; webapp types 6160c9f) |

Note (C1): users left with `is_active = false` by an unfinished email confirmation can still
sign in through the hosted login, but `beginners.accounts.create` refuses them (`MYC00018`, inactive
`Provider::Internal` user) and nothing can activate them any more. Needs a product decision
(one-off SQL activation, or activate on proven email ownership in
`ensure_principal_user_by_email`).

- **C4** — hosted login activates users left inactive by the removed email-confirmation flow
  (`ensure_principal_user_by_email` upgrades to an *active* principal: proving the email is the
  activation); bootstrap doc comment no longer leaks spec references into the public OpenAPI.
  **Status**: Done (next commit).
