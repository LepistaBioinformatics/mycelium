# Guest Flags Partial Update and Profile Eviction: Design

**Spec:** `spec.md` (GFP-01..08, PCE-01..10), decisions D1–D6.

---

## 1. Partial flag updates (GFP)

### 1.1 Domain (`core`)

`core/src/domain/dtos/guest_flags_change.rs`:

```rust
pub struct GuestFlags { pub permit: Vec<String>, pub deny: Vec<String> }

pub enum GuestFlagsChange {
    Replace(GuestFlags),
    Partial { add: GuestFlags, remove: GuestFlags },
}

impl GuestFlagsChange {
    /// Pure merge (GFP-02): keeps order, appends new flags in request
    /// order, never duplicates, ignores absent removals
    pub fn apply_to(&self, current: &GuestFlags) -> GuestFlags;
}
```

`validate_guest_flags_change.rs` replaces `validate_guest_flags.rs` in the use-case folder. It
builds a `GuestFlagsChange` from the four `Option<Vec<String>>` partial lists and the two replacing
lists:

- Partial and replacing lists mixed, the same flag in add and remove of one kind, or more than 256
  items in a list → `MYC00048` (`use_case_err`, `with_exp_true`).
- An added or replacing flag outside the alphabet → `MYC00045`. The current check is reused.
- A removed flag that is empty or longer than 256 characters → `MYC00048`.
- No list at all → `Replace(empty, empty)`, which is today's behaviour (GFP-07).

`NativeErrorCodes::MYC00048`: "Invalid guest flags change". It maps to HTTP 400 in
`default_response_to_http_response.rs` and is listed under `INVALID_PARAMS` in `rpc/errors.rs`, with
a test. `MYC00045` is left as it is (D1).

### 1.2 Port (`GuestUserOnAccountUpdating`)

The trait gets a new method. The existing `update` is kept for other callers.

```rust
async fn change_flags(
    &self, guest_user_id: Uuid, account_id: Uuid, change: GuestFlagsChange,
) -> Result<UpdatingResponseKind<GuestUserOnAccount>, MappedErrors>;
```

- `Updated(record)`: the lists changed and were written.
- `NotUpdated(record, "unchanged")`: nothing changed and nothing was written. `record` holds the
  current lists.

Adapters (GFP-03):

- **Postgres.** One `conn.transaction`:
  1. `SELECT permit_flags, deny_flags … FOR UPDATE` on `(guest_user_id, account_id)`.
  2. `change.apply_to(current)`.
  3. If the result differs, `UPDATE` the lists and store an empty list as `NULL`.
  4. Read the full record back, as the current `update` does.
- **SQLite.** The same steps inside `conn.immediate_transaction`. SQLite has a single writer, and
  `BEGIN IMMEDIATE` takes the write lock before the read. The lists are JSON text, read and written
  through `string_array_from_text` / `string_array_to_text`.
- **Row not found.** Each adapter maps it to `updating_err`, as `update` does today.

### 1.3 Use case

`update_flags_from_subscription_account` keeps its order:

1. privilege check;
2. `validate_guest_flags_change`;
3. fetch the account and `select_guest_on_account`;
4. the subscription, verified and guest checks;
5. `change_flags`.

It returns a `GuestFlagsUpdate { guest: GuestUserOnAccount, changed: bool }`
(`core/src/domain/dtos/guest_flags_update.rs`). The port evicts only when `changed` is true and
always responds with `guest`. No-op success (D4) is handled here; the global `NotUpdated` mapping is
not touched.

### 1.4 API

- The RPC params `UpdateFlagsFromSubscriptionAccountParams` and the REST body gain
  `add_permit_flags`, `remove_permit_flags`, `add_deny_flags` and `remove_deny_flags`
  (`Option<Vec<String>>`, camelCase, `maxItems: 256` in the schema).
- On success the RPC returns the guest JSON. REST returns 202 with the guest.
- The OpenRPC method lists `MYC00048` under `-32602`, and the `test/openrpc/schema.json` snapshot is
  regenerated.
- The utoipa block documents the new body fields. Its status lines are not changed (D1).

---

## 2. Profile cache with per-user generations (PCE)

### 2.1 KV port extension (`core/src/domain/entities/kv_artifact/`)

Both traits gain methods. The existing methods stay, because JWKS and email caching use them.

```rust
// KVArtifactRead
/// Entry and generation in one round trip; a missing generation reads as 0
async fn get_encoded_artifact_with_generation(
    &self, key: String, generation_key: String,
) -> Result<(Option<String>, u64), MappedErrors>;

// KVArtifactWrite
/// Store the entry and push the generation key's expiry to
/// `generation_ttl` when the key exists (PCE-05)
async fn set_encoded_artifact_with_generation(
    &self, key: String, value: String, ttl: u64,
    generation_key: String, generation_ttl: u64,
) -> Result<CreateResponseKind<String>, MappedErrors>;

/// Increment every generation key (created at 1) and set its expiry,
/// in one round trip (PCE-03)
async fn bump_generations(
    &self, generation_keys: Vec<String>, generation_ttl: u64,
) -> Result<(), MappedErrors>;
```

| Adapter | read | write | bump |
|---|---|---|---|
| Redis `kv_db` | `MGET key gen` | `MULTI SET key EX ttl; EXPIRE gen gttl; EXEC` | `MULTI (INCR g; EXPIRE g gttl)* EXEC` (Redis 6.2 compatible) |
| Postgres KV | `SELECT key, value FROM kv_artifact WHERE key IN ($1,$2) AND expires_at > now()` | transaction: upsert entry; `UPDATE … SET expires_at WHERE key = gen AND expires_at > now()` | `INSERT … SELECT unnest($1::text[]), '1', $exp ON CONFLICT (key) DO UPDATE SET value = CASE WHEN kv_artifact.expires_at > now() THEN (kv_artifact.value::bigint + 1)::text ELSE '1' END, expires_at = excluded.expires_at` |
| moka | two `get` | `insert` entry; `and_compute_with` on gen to re-insert with the new TTL | `and_compute_with` per key (+1 or 1) |

- **Redis connection.** The `kv_db` read and write repositories move from the blocking
  `Client::get_connection` to an async `ConnectionManager`. The repository builds it once, through a
  `tokio::sync::OnceCell`, from the injected client. Every Redis call is now async, including the
  existing `get`/`set`.
- **Postgres KV.** No migration is needed; generations are rows in `kv_artifact`.

**Why the write refreshes the generation key's expiry.** An entry stores generation N. If N's key
expired while the entry was still alive, the next bump would recreate the key at 1, and an entry
that stored 1 would become valid again. Refreshing the key's expiry on every entry write keeps the
key alive longer than the entry (`gttl ≥ 2 × profileTtl > ttl`). The key also keeps counting from
where it was.

### 2.2 Profile cache module (`ports/api/src/profile_cache/`)

The middleware's cache code moves into named files (screaming architecture):

- `profile_cache_keys.rs`
  - `subject_tag(email) = hex(sha256(email.email()))`.
  - The entry key is `v2:profile:{<tag>}:<hex(sha256(tenant | roles))>`, where the tenant/roles
    hash is today's `hash_profile_request` without the email.
  - The generation key is `v2:profile:{<tag>}:gen`. The braces form a Redis Cluster hash tag.
- `cached_profile_payload.rs`: the value is `"<generation>.<base64 json>"`, with encode and decode.
- `read_cached_profile.rs`
  1. Returns `CacheLookup::Hit(Profile)`, `Miss { generation }`, `Stale { generation }` or
     `Unavailable`.
  2. Logs `identity.profile.cache` with outcome `hit`, `miss`, `stale` or `error`.
- `write_cached_profile.rs`: stores the entry with the generation observed by the lookup (PCE-04).
- `profile_cache_eviction.rs`
  - `ProfileCacheEviction { kv: Arc<KVAppModule>, generation_ttl: u64 }`, built at boot and
    registered as `web::Data`. `generation_ttl = max(86_400, 2 × profileTtl)`.
  - `evict(&self, emails: &[String])` normalizes each email, builds the generation keys and calls
    `bump_generations`.
  - It is spawn-free and awaited before the response. On error it logs (redacted count, no emails)
    and returns (PCE-07).

`recovery_profile_from_storage_engines` becomes:

1. lookup;
2. on a `Hit`, return the cached profile;
3. on a `Miss` or `Stale`, read the database and write the entry with that generation;
4. on `Unavailable`, read the database and do not cache (PCE-02/04).

### 2.3 Subject resolution (`ProfileSubjectsFetching`)

`RevocationSubjectsFetching` is renamed `ProfileSubjectsFetching` and moved to
`core/src/domain/entities/profile_subjects/`, because it now serves eviction and federation. Its
methods (PCE-09):

- `emails_of_account(account_id)`: users and direct guests, as today.
- `emails_of_guest_role(guest_role_id)`, as today.
- `emails_of_tenant_owners(tenant_id)`: new; `owner_on_tenant` joined with `user`.
- `email_of_user(user_id)`: new; `Option<String>`, used by include/exclude tenant owner.

The Postgres implementation moves from `federation_revocation/` to `profile_subjects/`. A SQLite
implementation is added to its `module!`. The federation use case `queue_revocations` and its
callers use the new name.

### 2.4 Mutation hook (`ports/api/src/affected_profiles.rs`)

`FederatedAccessRevocation` becomes `AffectedProfiles`. It collects emails in every build mode, not
only with `federation`:

```rust
AffectedProfiles::of_email(email)
AffectedProfiles::of_account(&sql, account_id).await
AffectedProfiles::of_guest_role(&sql, role_id).await
AffectedProfiles::of_tenant_owners(&sql, tenant_id).await
AffectedProfiles::of_user(&sql, user_id).await

affected.evict(&eviction).await                  // every site
affected.queue_federated_revocation(&sql).await  // only today's revocation sites
```

`queue_federated_revocation` is a no-op without `federation`, exactly as `queue` is today. The sites
that queue tombstones are the same as before, so federation behaviour does not change (D1).

**Access.** REST handlers add the extractor `eviction: web::Data<ProfileCacheEviction>`. The RPC
handler extracts it once and passes `Option<&ProfileCacheEviction>` through `process_single_request`
to the dispatchers that need it.

### 2.5 Site table (PCE-06)

Subjects are collected before the use case runs. Eviction happens after `Ok`, plus the `changed`
flag for flag updates.

| Mutation | Subjects | Federation queue |
|---|---|---|
| Invite: subscription / subscription-manager / children account | `of_email(guest)` | no |
| Accept invitation | `of_email(caller)` | no |
| Revoke guest (subscriptions manager, tenant manager) | `of_email(guest)` | yes (today) |
| Update flags | `of_email(guest)` for eviction; `of_account` kept for federation | yes (today) |
| Guest role: update permission, delete | `of_guest_role` | yes (today) |
| Tenant owner include / exclude | `of_user(owner_id)` | no |
| Tenant owner guest / revoke | `of_email(owner)` | no |
| Tenant rename, delete | `of_tenant_owners` | no |
| Account approve / disapprove / activate / deactivate / archive / unarchive | `of_account` | disapprove, deactivate, archive (today) |
| Account rename and flags; own account rename | `of_account` | no |
| Account deletes (own, subscription, tenant manager) | `of_account` | yes (today) |
| Upgrade / downgrade privileges | `of_account` | no |

`of_account` includes guests, which is more than the users the status flags affect. The extra
evictions are harmless and cost one counter bump each.

**Flag updates.** The flag-update site keeps `of_account` for federation, so its tombstones are
unchanged, and uses `of_email(guest)` for eviction. The guest email comes from the request, or from
the record the use case returns when no email was given.

---

## 3. Tests

| Layer | Tests |
|---|---|
| core | `GuestFlagsChange::apply_to` table and property-style cases; validation (`MYC00048` cases, `MYC00045`, lenient remove); use case (no-op, privilege precedence, partial path) with the existing fakes |
| diesel_postgres | live test (`MYC_TEST_DATABASE_URL`): 50 concurrent `change_flags` adds leave 50 flags; replace path; no-op returns `NotUpdated` |
| diesel_sqlite | the same 50-concurrent test on a temp-file database; subject resolution queries |
| kv_db | live test (`MYC_TEST_REDIS_URL`): two repository instances; bump through one makes the other's read report the new generation; write refreshes the generation key's expiry |
| postgres_kv | the same live test (`MYC_TEST_DATABASE_URL`) |
| moka_cache | unit tests for read, write and bump |
| ports/api | key/payload encoding; stale detection; `MYC00048` → `-32602` and 400; params parsing of the new fields; the OpenRPC snapshot |

## 4. Docs

- `docs/book/src/04-configuration.md`: `profileTtl` is now an upper bound, and listed mutations
  evict.
- `docs/book/src/17-error-codes.md`: `MYC00048`.
- `docs/book/src/15-account-types.md`: partial flag lists.
- pt-BR through `po/pt-BR.po` and `po/messages.pot`.
- The `profileTtl` doc comment in `api_config.rs` and the config examples.
