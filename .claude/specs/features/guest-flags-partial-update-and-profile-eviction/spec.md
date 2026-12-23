# Guest Flags Partial Update and Profile Eviction Specification

**Issue:** LepistaBioinformatics/mycelium#281 (body and the design comment of 2026-12-17)
**Scope:** Complex: `core`, `adapters/diesel_postgres`, `adapters/diesel_sqlite`, `adapters/kv_db`,
`adapters/postgres_kv`, `adapters/moka_cache`, `ports/api`, `docs/book`. One PR into `develop`,
branch `feat/281`.
**Status:** Implemented 2026-12-23 (decisions D1–D6); gates green; awaiting user test and commit approval.

---

## Problem Statement

Downstream services segment access per guest with permit and deny flags (#264), but two gaps
remain.

1. **Flags can only be replaced.** `updateFlagsFromSubscriptionAccount` overwrites both lists. To
   add or remove one flag, a client reads, edits and writes the lists back. Two concurrent writers
   lose each other's change, and nothing reports it.
2. **Changes reach downstream only when the cached profile expires.** The resolved profile is
   cached for `[api.cache] profileTtl` (60 s by default) and nothing evicts it. A guest who gets a
   deny flag, or whose license is revoked, keeps the old access until the entry expires, and that
   includes deployments with several gateway instances sharing a KV store.

## Goals

- [ ] A manager can add or remove single flags. Concurrent partial updates never lose a flag.
- [ ] After a mutation that changes a user's profile, that user's next request through any gateway
      instance carries the new profile without waiting for `profileTtl`. This holds in every build
      mode: full (Redis), postgres-only (Postgres KV) and standalone (moka).

## Out of Scope

| Item | Reason |
|---|---|
| `flagsEtag` / `ifMatch` precondition (`MYC00049`) | D1: core scope only. Partial updates remove most of the need. |
| Resource audit event on flag updates | D1 |
| Classification table of every OpenRPC/OpenAPI mutation and the test that fails on unclassified ones | D1 |
| Narrowing the federated revocation of a flag update from `of_account` to the one guest | D1: federation keeps today's behaviour |
| Pre-existing fixes: `MYC00045` mapped to `INTERNAL_ERROR` on JSON-RPC; OpenAPI documenting 201/200 instead of 202; wrong doc comment on `GuestUserOnAccount.permit_flags` | D1: separate issue |
| OTel counters for profile cache lookups and evictions | D1. The `identity.profile.cache` log stage gains the `stale` outcome only. |
| Webapp and SDK changes | The SDK contract (`x-mycelium-profile`) does not change |
| Two-gateway end-to-end test harness | Covered by live adapter tests with two adapter instances on one store (see PCE-08) |

---

## Decisions

| # | Decision | Source |
|---|---|---|
| D1 | Scope is the core of the issue: partial flag lists and per-user eviction. Everything else in the comment is out of scope, except D3. | user, 2026-12-23 |
| D2 | Eviction uses a per-user **generation counter**, not key deletion: `{sha256(email)}:gen` is bumped on eviction, and an entry is valid only if its stored generation equals the current one. Keys live under a `v2` namespace. | user, 2026-12-23 |
| D3 | The evicting mutations are the comment's full list (see PCE-06). | user, 2026-12-23 |
| D4 | A flag update that changes nothing succeeds with the guest's current lists. It writes nothing and evicts nothing. | user, 2026-12-23 |
| D5 | The partial form uses four optional lists, `addPermitFlags`, `removePermitFlags`, `addDenyFlags` and `removeDenyFlags`. A `mode` field is not used. | issue, comment |
| D6 | The new error code is `MYC00048` (next free on `develop`). It maps to HTTP 400 and JSON-RPC `-32602`. | default |

---

## User Stories

### P1: Partial flag updates ⭐ MVP

**User Story**: As a subscriptions manager or an automation, I want to add or remove single flags
on a guest, so that concurrent updates never overwrite each other.

**Acceptance Criteria**:

1. WHEN a request carries any of `addPermitFlags`, `removePermitFlags`, `addDenyFlags` or
   `removeDenyFlags` THEN the system SHALL apply them to the guest's current lists:
   - a flag already present is not added again;
   - removing an absent flag is a no-op;
   - existing order is kept, and new flags are appended in request order, without duplicates.
2. WHEN two requests each add a different flag to the same guest concurrently, in any order, THEN
   both flags SHALL be stored. The merge happens under a lock on the guest's row in Postgres and
   SQLite.
3. WHEN a request mixes `permitFlags`/`denyFlags` with any partial list, or names the same flag in
   both the add and the remove list of one kind, or sends more than 256 items in one partial list THEN the
   system SHALL refuse it with `MYC00048` (HTTP 400, JSON-RPC `-32602`). The check runs after the
   privilege check and before anything is read or stored.
4. WHEN a flag being added is outside the alphabet THEN the system SHALL refuse it with `MYC00045`,
   as today. WHEN a flag being removed is any non-empty string of at most 256 characters THEN it
   SHALL be accepted for matching, so values stored before #264 can be removed.
5. WHEN the request succeeds THEN the response SHALL carry the guest's lists after the change (REST
   202, JSON-RPC result), including when nothing changed. A no-op writes nothing (D4).
6. WHEN a request uses only `permitFlags`/`denyFlags`, or no flag field at all, THEN behaviour SHALL
   be unchanged: both lists are replaced, and an omitted list is stored as empty.

**Independent Test**: Add `a` through REST and `b` through JSON-RPC concurrently to the same guest,
then list the guests: both flags are there. Removing `zzz` returns the unchanged lists.

---

### P1: Per-user profile eviction ⭐ MVP

**User Story**: As an operator, I want profile-affecting changes to reach downstream services
immediately, so that revocations and deny flags take effect on the next request.

**Acceptance Criteria**:

1. WHEN a profile is cached THEN the entry key SHALL be
   `v2:profile:{sha256(email)}:<hash of tenant and roles>`, and the entry SHALL store the user's
   generation observed **before** the profile was read from the database.
2. WHEN a profile is read from the cache THEN the entry and the user's generation SHALL be fetched
   in one round trip, and the entry SHALL be used only if the generations match. A mismatch is a
   miss, logged as `outcome = "stale"`.
3. WHEN a user's profiles are evicted THEN the user's generation counter SHALL be incremented with
   no key scan. When one change affects many users, all their counters are bumped in one call per
   store.
4. WHEN the generation cannot be read on a miss THEN the profile SHALL be served from the database
   and not cached.
5. A generation counter SHALL live `max(24h, 2 × profileTtl)` from its last bump or from the last
   entry write that observed it, so it always outlives every entry that recorded it.
6. WHEN one of the following mutations succeeds THEN the affected users' profiles SHALL be evicted
   before the response is sent, on JSON-RPC and REST (MCP inherits REST). The affected users are
   collected before the change:
   - guest invitation (subscription, subscription-manager and children accounts), acceptance and
     revocation;
   - guest flag updates (not when D4 applies);
   - guest role permission changes;
   - tenant owner include/exclude, tenant rename and delete;
   - account approve/disapprove, activate/deactivate, archive/unarchive, rename and delete;
   - upgrade/downgrade of account privileges.
7. WHEN the KV store fails during eviction THEN the mutation SHALL still succeed. The failure is
   logged, and `profileTtl` remains the upper bound.
8. WHEN two gateway instances share a KV store (Redis or Postgres KV) THEN an eviction through one
   SHALL make the other reject its stale entry on the next read.
9. Subject resolution (the emails affected by a change) SHALL work on Postgres and SQLite, so
   eviction works in every build mode, with or without `federation`.

**Independent Test**: Cache a guest's profile, add a deny flag through the API, and send the next
request: the profile carries the deny flag. With Redis, run this with two adapter instances.

---

## Edge Cases

- WHEN the guest has no flags (NULL in Postgres) THEN partial adds SHALL start from an empty list.
- WHEN a partial update empties a list THEN it SHALL be stored as NULL in Postgres, like the
  replacing form.
- WHEN an add list repeats a flag THEN it SHALL be stored once.
- WHEN a mutation is refused (privilege, validation, not found) THEN nothing SHALL be evicted.
- WHEN an old gateway version runs during a rollout THEN it keeps using its unversioned keys and
  stays bounded by `profileTtl`. New instances never read those keys.
- WHEN the email casing differs between the stored record and the request THEN generation keys
  SHALL use the normalized (`Email::email()`) form on both sides.

---

## Requirement Traceability

| ID | Story | Phase | Status |
|---|---|---|---|
| GFP-01 | P1 Partial flags: four optional lists on RPC + REST | Execute | Implemented |
| GFP-02 | P1 Partial flags: merge semantics in a pure `core` function | Execute | Implemented |
| GFP-03 | P1 Partial flags: row-locked merge (Postgres, SQLite) | Execute | Implemented |
| GFP-04 | P1 Partial flags: `MYC00048` validation | Execute | Implemented |
| GFP-05 | P1 Partial flags: add alphabet / lenient remove | Execute | Implemented |
| GFP-06 | P1 Partial flags: lists in response; no-op success | Execute | Implemented |
| GFP-07 | P1 Partial flags: replacing form unchanged | Execute | Implemented |
| GFP-08 | P1 Partial flags: OpenRPC/OpenAPI/snapshot/docs | Execute | Implemented |
| PCE-01 | P1 Eviction: v2 keys with stored generation | Execute | Implemented |
| PCE-02 | P1 Eviction: one-round-trip validated read | Execute | Implemented |
| PCE-03 | P1 Eviction: O(1) batch generation bump | Execute | Implemented |
| PCE-04 | P1 Eviction: no stale write-back | Execute | Implemented |
| PCE-05 | P1 Eviction: counter lifetime | Execute | Implemented |
| PCE-06 | P1 Eviction: hook on the mutation list | Execute | Implemented |
| PCE-07 | P1 Eviction: KV failure does not fail the mutation | Execute | Implemented |
| PCE-08 | P1 Eviction: shared store across instances (live tests) | Execute | Implemented |
| PCE-09 | P1 Eviction: subject resolution on Postgres + SQLite | Execute | Implemented |
| PCE-10 | P1 Eviction: `profileTtl` doc comment and `docs/book` | Execute | Implemented |

**Coverage:** 18 total, 0 mapped to tasks.

---

## Success Criteria

- [ ] 50 concurrent calls, each adding a different flag, leave all 50 flags on Postgres and SQLite.
- [ ] After a flag update, the next gateway request carries the new flags in `x-mycelium-profile`,
      in every build mode.
- [ ] All gate checks pass: full, postgres-only, standalone and `federation`.
