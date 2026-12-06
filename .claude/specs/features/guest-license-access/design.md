# Guest License Access — Design

Spec: `spec.md` (decisions D1–D6, requirements GLA-01..18).

---

## 1. Flags (#264)

### 1.1 Postgres storage (GLA-01..03)

Migration `adapters/diesel_postgres/sql/migrations/20261206_01_guest_flags_text_array.sql`,
following the house style (why/compatibility header, "MUST BE APPLIED AS THE TABLE OWNER",
idempotent):

```sql
DO $$
BEGIN
  IF EXISTS (
    SELECT 1 FROM information_schema.columns
    WHERE table_name = 'guest_user_on_account'
      AND column_name IN ('permit_flags', 'deny_flags')
      AND udt_name = '_jsonb'
  ) THEN
    -- USING refuses subqueries (verified on Postgres 16): convert through a temp function
    CREATE FUNCTION pg_temp.jsonb_array_to_text_array(a JSONB[]) RETURNS TEXT[]
      LANGUAGE sql IMMUTABLE AS $f$
        SELECT CASE WHEN a IS NULL THEN NULL ELSE COALESCE(
          (SELECT array_agg(e #>> '{}' ORDER BY o)
           FROM unnest(a) WITH ORDINALITY AS u(e, o)), '{}') END $f$;
    DROP VIEW IF EXISTS licensed_resources;
    ALTER TABLE guest_user_on_account
      ALTER COLUMN permit_flags TYPE TEXT[]
        USING pg_temp.jsonb_array_to_text_array(permit_flags),
      ALTER COLUMN deny_flags TYPE TEXT[]
        USING pg_temp.jsonb_array_to_text_array(deny_flags);
  END IF;
END $$;

CREATE OR REPLACE VIEW licensed_resources AS ... ;   -- same text as up.sql
GRANT SELECT ON licensed_resources TO :"db_role";
```

(The `DO` block cannot see psql variables, so the view and the grant stay outside it; both are
idempotent.) `up.sql` gets `TEXT[]` in the table; `schema.rs` already says `Array<Text>`;
`account_deletion_live_test.rs` copies the DDL and is updated. A new live test
(`MYC_TEST_DATABASE_URL`) writes flags through the updating repository and reads them through
`licensed_resources`.

Upgrade verification: a `postgres:16-alpine` container loaded with `git show
HEAD:.../up.sql`, jsonb flag rows inserted, the migration applied twice, values read back.

### 1.2 Addressing one guest (GLA-04..07)

- `GuestUserOnAccountFetching` gains
  `get_by_guest_email(email: Email, guest_role_id: Uuid, account_id: Uuid)
  -> Result<FetchResponseKind<GuestUserOnAccount, String>, MappedErrors>`, implemented in both
  adapters (join `guest_user` on `email` + `guest_role_id`, filter `account_id`; same email
  normalisation as `GuestUserRegistration::get_or_create`).
- `update_flags_from_subscription_account` gains `guest_email: Option<Email>`. With it: fetch by
  email, `NotFound` → `MYC00018`. Without it: today's `list_by_guest_role_id` path; the
  multi-guest message becomes "Several guests share this role on the account; pass `email` to
  choose one".
- Flag validation in its own module (`validate_guest_flags.rs`), run before any repository call;
  first invalid flag → new public code `MYC00045` ("Invalid guest flag"), HTTP 400 in
  `default_response_to_http_response.rs`, public count 31 → 32 in the two hard-coded asserts,
  documented in `17-error-codes.md`.
- Ports: REST body `UpdateFlagsFromSubscriptionAccountBody` and RPC
  `UpdateFlagsFromSubscriptionAccountParams` gain `email: Option<String>` (parsed with
  `Email::from_string`, as `guestUserToSubscriptionAccount` does); OpenRPC schema regenerated
  from `schemars`; REST utoipa response → `GuestUserOnAccount`.

### 1.3 Reading flags back (GLA-08)

`GuestUser` gains

```rust
#[serde(skip_serializing_if = "Option::is_none")]
pub permit_flags: Option<Vec<String>>,
#[serde(skip_serializing_if = "Option::is_none")]
pub deny_flags: Option<Vec<String>>,
```

set to `Some(..)` (empty when none) only by `GuestUserFetching::list(account_id, ..)`, whose
Postgres query already joins `guest_user_on_account` and now also selects the two columns (SQLite
likewise). Every other response that carries a `GuestUser` keeps its current JSON (fields
absent). The rest of the codebase builds `GuestUser` through constructors; struct literals get
`None`.

---

## 2. Verification policy (#258)

### 2.1 Where enforcement lives

The profile cache stores the raw profile, `acceptInvitation` and `beginners.profile.get` need
the pending licenses, and anything serialized on `Profile` reaches the cache and the signed
header (the SDK contract). So:

- `Profile` gains a **non-serialized** field
  `#[serde(skip)] license_verification: LicenseVerification` (enum `AcceptedOnly` /
  `IncludePending`, default `IncludePending`, own module under `dtos/profile/`), carried along
  every filter (filters already build the next `Profile` from `self`; the field must follow).
- `Profile::requiring_accepted_licenses(self) -> Self` sets it.
- One private accessor `effective_licenses()` replaces the direct `to_licenses_vector()` reads
  inside the filters and terminal checks: with `AcceptedOnly` it drops `verified == false`.
- Public `effective_licensed_resources()` / `has_effective_licenses()` for code outside the
  filters (router gates, core direct readers).
- `licensed_resources` itself stays raw, so `find_pending_license` and `beginners.profile.get`
  are unchanged (GLA-14).
- `Profile::without_pending_licenses(&self) -> Profile` returns a copy for the downstream header.

### 2.2 Policy storage and reading (GLA-15..17)

- Key `LICENSE_VERIFICATION_KEY = "account.requireVerifiedLicenses"` in
  `core/src/domain/dtos/instance_settings.rs`; value JSON `true`/`false`; missing → off (D1).
- Core use cases `super_users/staff/instance/{read_license_verification,
  set_license_verification}.rs`: staff-only check on the profile (same rule as
  `ensure_federation_operator`), `InstanceSettingsUpdating::set` with `updated_by`.
- SQLite gains `InstanceSettingsUpdating` (`set` upsert, `list`), registered in its module, with
  a round-trip test; the Postgres doc comment that says "Postgres only" is updated.
- `ports/api`: `LicenseVerificationPolicy` (`web::Data`, shared by all workers) caching the
  stored value for **30 s** behind a `tokio::sync::RwLock` with the read time; on read error it
  logs and keeps the last value (default when none). The set RPC method also refreshes the local
  cache immediately; other pods see the change within 30 s.
- Boot: when the stored value is off/missing, log a `warn!` deprecation line ("pending
  invitations grant access; the next major release requires accepted invitations by default;
  enable now with `staff.instance.setLicenseVerification`").

### 2.3 Applying it (GLA-09..13)

| Place | Change |
|---|---|
| `middleware/recovery_profile_from_storage_engines.rs` (all three profile entry points) | after the cache read / DB fetch, call `requiring_accepted_licenses()` when the policy is on |
| `fetch_and_inject_profile_from_token_to_forward.rs`, `enforce_rbac` in `fetch_and_inject_profile_from_body_idp.rs` | `licensed_resources.is_none()` → `!has_effective_licenses()` |
| `middleware/inject_signed_profile.rs` | serialize `without_pending_licenses()` when the profile is `AcceptedOnly` |
| `list_notification_issuance_options`, `guest_to_children_account`, `fetch_resource_audit_trail` | read `effective_licensed_resources()` |
| `answer_peer_resolution` | new `accepted_only: bool` parameter → `was_verified: Some(true)`; caller passes the policy |
| JSON-RPC / MCP | covered: they use the same middleware profile and filters |

New RPC methods (staff, `rpc/method_names.rs`, dispatcher in `rpc/dispatchers/staff.rs`, OpenRPC
entries): `staff.instance.getLicenseVerification` → `{ requireVerifiedLicenses, updated?,
updatedBy? }`, `staff.instance.setLicenseVerification` with `{ requireVerifiedLicenses: bool }`.
No REST twin (new admin surface goes to JSON-RPC only).

---

## 3. Tests

- Core: each filter and terminal check with verified / pending licenses under both policies;
  `without_pending_licenses`; `find_pending_license` still sees pending with `AcceptedOnly`;
  the flags use case with/without email, multi-guest message, invalid flags; staff-only policy
  use cases.
- Adapters: Postgres live round-trip of flags and of `get_by_guest_email`; SQLite round-trips of
  flags in the listing, `get_by_guest_email`, settings `set`.
- Ports: RPC param parsing for `email`; policy cache (TTL, error keeps last value); header
  stripping only when `AcceptedOnly`; router gate on pending-only profile.
- Fixtures under `lib/http_tools/test/mock/profile-signature/` must not change.
