# Tasks: Guest Flags Partial Update and Profile Eviction

**Design:** `design.md`. Branch `feat/281` from `origin/develop` (5958c091).

| ID | Task | Depends | Parallel | Reqs | Status |
|---|---|---|---|---|---|
| T1 | Core flags: `GuestFlags`/`GuestFlagsChange` (+`apply_to`), `GuestFlagsUpdate`, `validate_guest_flags_change`, `MYC00048`, trait `change_flags`, use-case rewrite + tests | — | [P] | GFP-02,04,05,06,07 | Done |
| T2 | Adapters: `change_flags` on Postgres (`FOR UPDATE`) and SQLite (`immediate_transaction`) + live 50-concurrent tests | T1 | | GFP-03 | Done |
| T3 | `ProfileSubjectsFetching`: rename/move from federation, add `emails_of_tenant_owners`, `email_of_user`; Postgres move + SQLite impl + tests | — | [P] | PCE-09 | Done |
| T4 | KV traits: `get_encoded_artifact_with_generation`, `set_encoded_artifact_with_generation`, `bump_generations`; Redis (async `ConnectionManager`), Postgres KV, moka; live tests with two instances | — | [P] | PCE-02,03,05,08 | Done |
| T5 | `ports/api/src/profile_cache/`: keys, payload, read, write, `ProfileCacheEviction` (boot + `web::Data`); middleware rewrite; `profileTtl` doc comment | T4 | | PCE-01,02,04,05,07 | Done |
| T6 | `AffectedProfiles` replaces `FederatedAccessRevocation`; wire every site of design §2.5 on RPC + REST | T3, T5 | | PCE-06 | Done |
| T7 | Flags API: RPC params, REST body, dispatcher/handler response + eviction, OpenRPC/OpenAPI, `MYC00048` mapping (RPC + HTTP) + tests, snapshot | T1, T6 | | GFP-01,06,08 | Done |
| T8 | Docs: `docs/book` EN + `po/pt-BR.po` + `po/messages.pot`, config examples | T7 | | GFP-08, PCE-10 | Done |
| T9 | Gate checks: fmt, build, test (full, `federation`, postgres-only, standalone); `graphify update .` | all | | — | Done |

## Gate (every task)

From `modules/mycelium-api-gateway/`: `cargo fmt --all -- --check` and `cargo test -p <crates touched>`.
T9 runs the full gate list from `.claude/rules/gate-checks.md`.

## Rules for implementers

- Never run `git stash`, `git checkout`, `git reset`, `git switch`, or commit. The working tree is
  shared.
- Follow `.claude/rules/` (hexagonal direction, `MappedErrors`, `// ? ---` sections,
  `#[tracing::instrument]` on public async fns, no `else`, files ≤ 200 lines excluding tests,
  unit tests at the file bottom).
- Generic names only in fixtures (`service-01`, `user@example.com`).

## Execution notes (2026-12-23)

- T1: the validator takes a `GuestFlagsChangeRequest` DTO (three `RequestedGuestFlags`) instead
  of six arguments. An empty partial list (`[]`) counts as partial. The 256-item limit applies to
  the partial lists only, so the replacing form keeps today's behaviour (GFP-07).
- T2: the 50-concurrent tests fail without the lock: Postgres keeps 17/50 without `FOR UPDATE`,
  SQLite returns "database is locked" with a plain transaction. The row-to-DTO mapping no longer
  unwraps.
- T4: moka overwrites now restart the TTL (matches Redis `SETEX`). Redis artifact calls have a 1s
  connect and 2s response timeout. New live tests run in the `rate-limit-integration` CI job.
- T5: the KV connection is warmed at boot. The `identity.profile outcome=from_cache` log and the
  `cache_hit` field are kept for `scripts/python/evaluate_security_group_logs.py`.
- T6: accepting an invitation evicts every owner email of the caller's profile (`of_owners`).
  RPC reads the eviction handle from `req.app_data`. Without it, the mutation runs and a warning
  is logged.
- T6/flags: a flag update that names the guest's email evicts that email. Without the email (the
  role's single guest on the account), it evicts the guests of the role (`of_flags_update`).
- T7: `test/openrpc/schema.json` is maintained by hand and is stale. Only this method's entry was
  replaced.
- Not wired, and not in the D3 list: tenant archive, trash and verify status (no profile field).
  `ensure_principal_user_by_email` in the login flows changes `owner_is_active`; deferred.
- Review fix: a flag update that changes nothing queues no federation tombstones; the queue is
  gated on `update.changed`, like eviction (D4).
- Not covered by automated tests: the end-to-end path (cache a profile, mutate through the API,
  next request carries the new profile). It needs a manual test before commit.
