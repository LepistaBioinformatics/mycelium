# Guest License Access — Tasks

Spec `spec.md`, design `design.md`. One PR into `develop`; separate commits: Phase 0, #264, #258,
docs. No commit before the user approves.

| Task | What | Requirements | Depends on | Parallel group |
|---|---|---|---|---|
| T0 | `ports/api` Phase 0: split `main.rs` inside the crate | proposal §5 | — | — |
| T1 | Postgres migration, `up.sql`, live-test DDL, live flag round-trip test | GLA-01..03 | — | A |
| T2 | Core + adapters: `get_by_guest_email`, use case `email`, flag validation, `MYC00045` + HTTP map + counts, core tests | GLA-04..06 | — | A (same agent as T1, T3) |
| T3 | `GuestUser` flags in the per-account listing, both adapters | GLA-08 | — | A |
| T4 | Core `LicenseVerification` on `Profile`, filters, accessors, `without_pending_licenses`, direct readers, `answer_peer_resolution` param, policy use cases + key, core tests | GLA-09, 12, 13 (core), 14, 15 (core), 16 (core) | — | B |
| T5 | SQLite `InstanceSettingsUpdating` + test | GLA-15 | — | B (same agent as T4) |
| T6 | Ports #264: REST/RPC `email`, OpenRPC, REST response type, listing ports | GLA-07, 08 | T0, T2, T3 | C |
| T7 | Ports #258: policy cache, apply in recovery, router gates, header strip, federation caller, staff RPC methods + OpenRPC, boot warning, tests | GLA-10, 11, 13, 16, 17 | T0, T4, T5 | C (after T6 or with disjoint files) |
| T8 | Docs: `14-json-rpc.md`, `17-error-codes.md`, flags + verification policy section, config/upgrade note, `pt-BR.po` | GLA-18 | T6, T7 | — |
| T9 | Final gate, migration upgrade check on container, fixtures unchanged | Success criteria | all | — |

Gate per task: `cargo fmt --all -- --check`, build + tests of the touched crates in default,
standalone and postgres-only modes; T9 runs the full project gate (`.claude/rules/gate-checks.md`)
plus `cargo test --workspace --no-default-features --features standalone|postgres-only` and
`cargo test -p mycelium-api --features federation`, with `MYC_TEST_DATABASE_URL` set.
