# Per-method policy for downstream JSON-RPC services: tasks

Nothing is committed: the maintainer tests by hand and commits.

## Stage 1: weight in the rate limit

- [x] `RequestWeight`, weighted GCRA, memory store
- [x] Redis script and `rate_limit_consume_weighted`
      (`20261223_02_rate_limit_weight.sql`, `up.sql`, CI)
- [x] Weight in the deny cache key and in `enforce_rate_limit`

## Stage 2: domain

- [x] DTOs in `core/src/domain/dtos/json_rpc/`
- [x] Strict reader, rule matching, identity need, decision, boot checks
- [x] Property tests, native codes `MYC00062` to `MYC00068`

## Stage 3: router

- [x] `jsonRpc` on routes, declared roles, boot validation
- [x] Router steps, refusals, telemetry
- [x] HTTP and configuration tests
- [x] Book chapter, pt-BR translation, config examples
- [x] `POST /rpc` on the test service, `test/json_rpc_e2e/run.sh`
- [x] Timing test of reading and matching (T-PERF-01, T-PERF-02)

## Stage 4: remaining checks

- [x] MCP `tools/call` (T-HTTP-17), retry replay (T-HTTP-16), catalog (T-HTTP-18), body limits,
      expired token, first-staff wait, security group header, telemetry (T-OBS-01 to T-OBS-03)
- [x] Fuzz target `fuzz/json_rpc_envelope` (T-FUZZ-01): 14.4 million runs in 10 minutes, no finding
- [x] End to end with a signed-in user and an access key in the three modes, two instances on one
      quota, previous and new version on one database (Postgres and Redis)
- [x] Load timings (T-PERF-03, T-PERF-04), recorded in `design.md` §8

## Stage 5: fixes from the audit of 2026-12-24

- [x] A block that would be ignored (misspelled, as a table, outside a route) stops the boot
      (`refuse_misplaced_json_rpc.rs`)
- [x] Rule lookup tries only the prefix lengths that exist; equal calls of a batch are counted
      together
- [x] Tests that were missing: `identitySource` at boot, every row of `convert_gateway_error.rs`,
      a scoped key stopping before the lookup, `id` text returned intact, quota left whole by 400,
      401, 403, 404 and 413, a batch against single calls, `perClientIp`, `open` without a backend
- [x] Redis script flush test alone in its binary (#314)
- [x] Book (EN and pt-BR): key permission must be equal, MCP servers that ask the client something,
      refusals in the common format, large bodies
- [x] `test/json_rpc_e2e/run.sh` runs from any directory and on the port it is given

## Not met

- T-PERF-05: large bodies raise the p99 of other routes more than 2x, with or without the block
  (`design.md` §8). Stated in the book chapter; needs the maintainer's agreement
