# API Port Modularization — Proposal

**Scope:** `mycelium-api-gateway` (mainly `ports/api`)
**Status:** Proposal only — nothing implemented. Measurements (§8) show the crate split does not
pay off in build time; Phase 0 and runtime toggles remain candidates.
**Measured on:** `develop` at 11.0.0 (2026-12-05)

---

## 1. What the code looks like today

### 1.1 Size per crate (Rust lines)

| Crate | Lines | Files |
|---|---:|---:|
| `core` | 65 447 | 569 |
| `ports/api` | 45 727 | 314 |
| `adapters/diesel_postgres` | 18 190 | 179 |
| `adapters/diesel_sqlite` | 16 366 | 134 |
| `lib/http_tools` | 13 001 | 84 |
| everything else (12 crates) | < 1 500 each | |

`ports/api` is the second largest crate and it is a **binary-only crate**: there is no `lib.rs`,
every module is declared in `main.rs`.

### 1.2 What lives inside `ports/api`

| Module | Lines | What it is |
|---|---:|---|
| `rest/` | 15 942 | 116 REST handlers (84 of them in `role_scoped/`) + utoipa annotations |
| `rpc/` | 7 591 | JSON-RPC: 113 methods, `schemars` params, OpenRPC document |
| `middleware/` | 3 635 | credential checking, profile extraction and injection |
| `router/` | 2 651 | the reverse proxy to downstream services (the actual "gateway") |
| `dispatchers/` | 2 166 | background workers: email, webhook, audit log, health, federation, retention |
| `identity_provider_keys/` | 2 049 | provider JWKS and token verification |
| `models/` | 1 725 | `ApiConfig`, `ConfigHandler`, backend module aliases |
| `main.rs` | 1 669 | `main()` is ~920 lines; three `initialize_modules` variants |
| `federation/` | 1 590 | federation wiring (already behind the `federation` feature) |
| `openapi_processor/` | 1 470 | reads downstream OpenAPI specs into the tools registry |
| `openapi/` | 1 036 | the gateway's own `ApiDoc` (Swagger UI + Redoc) |
| `client_context/`, `mcp/`, `callback_engines/`, `webapp/`, `dtos/`, `profile_signing/`, `tls/`, `otel.rs`, `login_tracking/` | < 800 each | |

### 1.3 Coupling measured between those modules

Counting `use crate::<module>` references:

- `rest`, `rpc`, `mcp`, `router`, `dispatchers`, `webapp`, `callback_engines` are **leaves**:
  nothing else imports them (only `main.rs` mounts them). The single exception is `mcp`, which
  borrows three JSON-RPC envelope types from `rpc::types`.
- `models` and `dtos` are the **hub**: `models` is imported by 8 modules (42 times from `rest`,
  15 from `rpc`), `dtos` by 5.
- `middleware` is imported by `rest`, `rpc` and `router`.
- `web::Data<SqlAppModule>` appears 142 times in handlers. `SqlAppModule` is a type alias chosen
  by `cfg` in `models/active_backend_modules.rs` (Postgres or SQLite repository module).

So the surfaces are already independent from each other. What ties them into one crate is a
shared kernel (`models`, `dtos`, `middleware`, token verification) and the `cfg`-selected backend
alias.

### 1.4 Cargo features today

`mycelium-api` has six features: three mutually exclusive build modes (`full`, `postgres-only`,
`standalone`) and three capabilities (`federation`, `rhai`, `webapp`).

- `federation` is the only capability gated *inside* the crate, and it costs **72 `cfg`
  attributes across the crate** (32 in `rpc`, 5 in `rest`, the rest in `main.rs`, dispatchers and
  middleware).
- CI builds and tests three combinations (one per mode). `federation` needs its own gate line
  (`cargo test -p mycelium-api --features federation`) because nothing else builds it.
- Dependencies used by exactly one surface but always compiled: `tera` (only `rest`),
  `schemars` (only `rpc`), `utoipa-swagger-ui` and `utoipa-redoc` (only `main.rs`).
- The Python and JavaScript callback engines (they spawn `python`/`node` processes) are always
  compiled in; only the Rhai engine is optional.

### 1.5 REST and RPC are the same surface twice

REST has 116 handlers and RPC has 113 methods, both calling the same `core` use cases for the
same roles (`beginners`, `tenant-owner`, `subscriptions-manager`, ...). The webapp still calls
REST for most screens (`/_adm/rpc` appears in 4 places; `/_adm/beginners`, `/_adm/subscriptions-manager`
and the others in more than 130). The REST → RPC migration of the webapp is the already planned
way out of this duplication.

---

## 2. Problems worth solving

| # | Problem | Evidence |
|---|---|---|
| P1 | Any edit in any surface recompiles all 45 k lines of `ports/api` | single binary crate |
| P2 | `main.rs` is a 1 669-line composition root with three copies of `initialize_modules` | §1.2 |
| P3 | No surface can be left out of a build; every deployment ships REST admin, RPC, MCP, Swagger UI, Redoc, hosted login, Telegram, script callbacks | §1.4 |
| P4 | In-crate feature gating does not scale: one capability cost 72 `cfg` attributes | §1.4 |
| P5 | A binary crate cannot have integration tests under `tests/`, and nothing can depend on it | no `lib.rs` |
| P6 | REST and RPC duplicate the admin surface | §1.5 |

P6 is a product decision (drop REST admin once the webapp is on RPC), not a structural one. The
structure proposed below only has to make that removal a one-line change.

---

## 3. Options

### Option A — Cargo features inside `ports/api`

Add `rest-admin`, `rpc`, `mcp`, `api-docs`, `hosted-login`, `telegram`, `script-callbacks`
features and gate the modules with `#[cfg]`.

- Solves P3.
- Does not solve P1, P2, P5 (still one crate).
- Makes P4 worse: each new feature multiplies the combinations nobody builds. With 3 modes and
  7 capabilities there are 384 valid combinations and CI builds 3.
- Contradicts a rule the project already follows for adapters: new backends are sibling crates,
  never feature-gated submodules.

### Option B — One crate per surface, features only in the binary (recommended)

Turn each leaf module into a library crate that exposes one entry point
(`pub fn configure(cfg: &mut web::ServiceConfig)` or a `spawn_*` function for workers). The
binary keeps one feature per optional crate, and a feature does nothing except pull the crate in
and mount it. The `cfg` attributes live in one file (the composition root) instead of being
spread through handlers.

- Solves P1 (crates compile in parallel and are cached independently), P3, P4, P5.
- Solves P2 as a side effect, because the composition root is all that is left in the binary.
- Cost: more crates to version and publish (see §6), and one extraction that must come first
  (the kernel).

### Option C — Runtime toggles in the config file

`[api.surfaces] rest = false`, etc. Mounts or skips scopes at boot.

- Solves the operational half of P3 (attack surface) with no rebuild.
- Solves nothing else: all code is still compiled and linked.
- Worth having **in addition** to B for surfaces operators want to switch off without a custom
  build (MCP, Swagger UI/Redoc, REST admin). It is cheap once each surface has a single
  `configure` entry point.

**Recommendation (before measuring):** B, done in phases, plus C for the three surfaces named above.
The measurements in §8 withdraw B on build-time grounds; see the verdict there.

---

## 4. Proposed target structure

```
ports/
├── api/                  bin `myc-api` — composition root only
│   └── src/
│       ├── main.rs               parse config, call bootstrap, run server
│       ├── bootstrap/
│       │   ├── full.rs           initialize_modules for full
│       │   ├── postgres_only.rs
│       │   └── standalone.rs
│       ├── server.rs             App assembly: mounts each surface's configure()
│       ├── otel.rs
│       └── tls/
├── api_kernel/           lib — what every surface shares
│       models/ (ApiConfig, ConfigHandler, SqlAppModule/KVAppModule aliases)
│       dtos/, middleware/, identity_provider_keys/, client_context/,
│       profile_signing/, login_tracking/
├── gateway_router/       lib — reverse proxy (`router/`), always on
├── rest_admin/           lib — `rest/role_scoped`, `staff`, `manager`, `audit`, `instance`
├── rest_public/          lib — `rest/index`, `openid`, `service`, `notifications`
├── hosted_login/         lib — `rest/hosted_login` (+ `tera`)
├── telegram/             lib — `rest/telegram` + the Telegram body-IdP resolver
├── rpc/                  lib — JSON-RPC + OpenRPC (+ `schemars`)
├── mcp/                  lib — MCP endpoints + `openapi_processor`
├── api_docs/             lib — `ApiDoc`, Swagger UI, Redoc
├── federation_api/       lib — `federation/`, `rest/federation`, federation dispatcher
├── workers/              lib — `dispatchers/` (email, webhook, audit, health, retention)
├── callbacks/            lib — `callback_engines/` (http always; python/js/rhai as features)
├── webapp_server/        lib — `webapp/` (+ `actix-files`)
└── cli/                  unchanged
```

Features of the binary after the split:

```toml
default = ["full", "rest-admin", "rpc", "mcp", "api-docs", "hosted-login", "telegram"]

# build modes (unchanged, mutually exclusive)
full / postgres-only / standalone

# surfaces: each one is exactly `dep:<crate>`
rest-admin   = ["dep:mycelium-rest-admin"]
rpc          = ["dep:mycelium-rpc"]
mcp          = ["dep:mycelium-mcp"]
api-docs     = ["dep:mycelium-api-docs"]
hosted-login = ["dep:mycelium-hosted-login"]
telegram     = ["dep:mycelium-telegram"]
federation   = ["dep:mycelium-federation-api"]      # still opt-in
webapp       = ["dep:mycelium-webapp-server"]       # still opt-in
rhai / script-callbacks → forwarded to mycelium-callbacks
```

The default build stays byte-for-byte equivalent in behaviour to today's `full` build. No
deployment changes unless an operator opts out of something.

### 4.1 The one hard design point: the backend alias

`SqlAppModule` is chosen by `cfg` and used in 142 handler signatures. Two ways to carry it
across crates:

1. **Kernel owns the alias and forwards the mode features** (`mycelium-api-kernel/full`, etc.).
   Surface crates depend on the kernel and write `web::Data<SqlAppModule>` exactly as today. The
   move is mechanical (`crate::models` → `mycelium_api_kernel::models`). Downside: surface crates
   are compiled per mode, and a surface crate cannot be tested without choosing a mode.
2. **Handlers become generic or take `Arc<dyn Trait>`** from `core`. Cleaner, but it rewrites 142
   signatures and changes how shaku modules are resolved.

Proposal: (1). It keeps the split a move, not a rewrite. (2) can be evaluated later on its own.

Note on the architecture rule "`ports/api` is the only layer that knows about all adapters":
with (1) the kernel crate re-exports the adapter module alias, so the rule has to be reworded to
"the `ports/` layer". With (2) the rule holds as written, because only the binary names adapters.

### 4.2 Federation

`rpc` holds 32 of the 72 federation `cfg` attributes (the `federation*` dispatchers). In the
target structure those RPC methods move to `federation_api`, which registers them into the RPC
dispatcher through a registration hook. That requires the RPC dispatcher to accept methods
registered from outside instead of one closed `match`. This is the only place where the split
needs new design rather than moving code, and it should get its own design note before Phase 4.

---

## 5. Phases

Each phase is independently shippable and leaves the default build unchanged.

| Phase | What | Risk | Removes |
|---|---|---|---|
| 0 | Split `main.rs` inside the crate. No new crates. **Done (2026-12-05, branch `feat/guest-license-access`):** `main.rs` 1 669 → 398 lines; `initialize_modules/{full,postgres_only,standalone,build_mem_db_module,backend_modules}.rs`, `serve_gateway/` (app assembly split into `configure_*` groups), `fire_background_dispatchers/`, `override_standalone_secrets/`, `announce_staff_bootstrap_status.rs`, `prepare_instance_federation.rs`, `propagate_declared_roles_at_boot.rs`. Moved log lines now carry the target `myc_api::<module>` instead of `myc_api` (prefix filters unaffected). | Low | P2 |
| 1 | Extract `api_kernel` (models, dtos, middleware, identity_provider_keys, client_context, profile_signing, login_tracking). Everything else keeps living in `ports/api` and imports the kernel. | Medium — touches most imports | prerequisite |
| 2 | Extract the leaves with no design work: `api_docs`, `webapp_server`, `callbacks`, `workers`, `mcp` (+ `openapi_processor`), `gateway_router`. | Low | part of P1, P3 |
| 3 | Extract `rpc`, then `rest_admin`, `rest_public`, `hosted_login`, `telegram`. Add the surface features and the runtime toggles for REST admin, MCP and API docs. | Medium — the two largest moves | P1, P3, P5 |
| 4 | Extract `federation_api` with the RPC registration hook; delete the scattered `cfg(feature = "federation")`. | Medium-high — needs design | P4 |
| later | Remove `rest_admin` from `default` when the webapp is fully on RPC. | Product decision | P6 |

Phase 0 alone is worth doing even if nothing else is approved.

---

## 6. Costs and risks

- **Publishing.** The release workflows publish every workspace crate to crates.io
  (`cargo release publish`). Thirteen new crates means thirteen new names to register and keep
  in publish order. Alternative: mark the new surface crates `publish = false` and stop
  publishing `mycelium-api` as an installable crate — which breaks `cargo install mycelium-api`
  if anyone uses it. This needs a decision before Phase 1.
- **CI matrix.** Surface features must not multiply CI jobs. Proposed rule: CI builds the three
  modes with default surfaces, plus **one** `--no-default-features --features <mode>` job (router
  only, no surfaces) to prove every surface is really optional, plus the existing federation
  line. Five builds instead of three.
- **Shaku wiring.** The DI modules are built in `main.rs` and handed to handlers as
  `web::Data`. That keeps working across crates as long as the alias comes from the kernel
  (§4.1). Not verified by experiment: whether any handler resolves a component whose provider
  type is private to `ports/api`.
- **OpenAPI document.** `ApiDoc` lists every REST handler path in one `#[derive(OpenApi)]`. After
  the split each REST crate must export its own partial document and `api_docs` merges them
  (`utoipa` supports `merge`/`nest`); when a surface is left out, its paths must leave the
  document too. Not verified against the utoipa version pinned in the workspace.
- **Build time.** The expected gain (incremental builds touching one surface) is real but was not
  measured. Clean builds get slightly slower from extra crate metadata. Measure with
  `cargo build --timings` before and after Phase 2 to confirm it is worth continuing.
- **Churn.** Phases 1 and 3 conflict with any long-lived feature branch touching `ports/api`.
  They should run when no such branch is open.

---

## 7. Outside `ports/api`

Not part of this proposal, listed because the survey surfaced them:

- `adapters/diesel_postgres` (18 k lines) and `adapters/diesel_sqlite` (16 k lines) mirror each
  other repository by repository. Sharing code between them is a separate, larger discussion
  (Diesel backends make generic repositories costly) and was deliberately kept as sibling crates.
- `core` (65 k lines) already groups use cases by role; `core/src/use_cases/federation` (51
  files) is compiled into every build even when the `federation` feature is off. A `federation`
  feature in `core` would be consistent with Phase 4 but saves compile time only.
- `lib/http_tools` (13 k lines) mixes the downstream-facing SDK surface (profile, signatures)
  with gateway-internal helpers. It is published and mirrored by the three SDKs, so reshaping it
  has contract implications.

---

## 8. Measurements (2026-12-05)

**Decision rule, fixed before measuring:** splitting into crates pays off only if, for REST and
RPC edits, (edit rebuild − no-op rebuild) is above ~10 s or above ~40 % of the edit rebuild.
The no-op rebuild (touch `main.rs`, no content change) is the floor: after a split the binary is
still relinked on every edit, so the split can save at most (edit − floor).

**Setup:** `develop` at `97b26ad5`, 20 cores, 30 GB RAM, rustc 1.96.0, default `dev` profile,
default features (`full`), local `target/`. Each edit changes a string literal inside a function
body and is reverted with `git checkout`; 3 runs each, median shown. Load average stayed between
1.6 and 4.3 (another job shared the machine).

Clean build of `mycelium-api`: **64 s**; the `mycelium-api` crate itself takes 17 s and is the
last unit on the critical path (`mycelium-diesel` also 17 s, `myc-core` 9.5 s).

| Edit in | `cargo build` | `cargo check` | `cargo test --no-run` |
|---|---:|---:|---:|
| nothing (floor) | 3.4 s | 2.0 s | 3.3 s |
| REST handler body | 5.4 s | 2.0 s | 3.6 s |
| REST: new handler added | 5.0 s | | |
| RPC dispatcher body | 3.6 s | 2.1 s | 3.6 s |
| middleware body (kernel side) | 4.1 s | 2.0 s | 3.4 s |
| `core` use case body (control) | 14.9 s | 6.2 s | 15.6 s |

Where edits happen (files touched in the last 6 months): `core` 781, `ports/api` 668
(`rest` 198, `rpc` 138, `main.rs` 43), `adapters/diesel_postgres` 360, `adapters/diesel_sqlite`
270, `lib/http_tools` 205.

**Reading:**

- Measured against today's floor, a split would save about **2 s** on a REST `build` (37 %, just
  under the 40 % leg), 0.2 s on RPC, 0.3 s on `test --no-run` and nothing on `check`. This is an
  estimate, not a bound: after a split the binary crate is small, so the floor would also drop
  below 3.4 s. The firm bound is simpler: no split can save more than the whole edit rebuild,
  which is 5.4 s for REST and 3.6 s for RPC, both below the 10 s leg. With a ~5 s loop the
  percentage leg carries little meaning.
- The slow loop is a `core` edit (15 s), and a split of `ports/api` does not touch it: `core`
  changes still rebuild every crate that depends on it. With more crates downstream of the
  kernel, a kernel edit would get slightly slower, not faster.
- On a clean build the 17 s of `mycelium-api` could partly overlap with other crates after a
  split, saving at most a few seconds out of 64 s.
- Scope: this answers P1 (build time) only. It says nothing about P4 (federation `cfg`s) or P5
  (integration tests), which remain weak-to-moderate reasons on their own.
- Limits: only edits inside function bodies and one added handler were measured; a change to a
  shared type signature was not. Linking was not isolated, so the floor includes metadata and
  link time together.

**Verdict:** the crate split (phases 1–4) does not pay for itself in build time. What remains
worth doing is Phase 0 (readability of `main.rs`), runtime toggles if switching surfaces off in
production is a real need, and removing the REST admin surface once the webapp is fully on RPC.
If build time ever becomes a concern, the place to look is `core` (15 s per edit).

---

## 9. Decisions needed

| # | Decision | Recommendation |
|---|---|---|
| D1 | Features inside the crate (A) or crates per surface (B)? | Neither for now: Phase 0 + optional runtime toggles; the crate split is not justified by build time (§8) |
| D2 | Runtime toggles in addition (C)? | Yes, for REST admin, MCP, API docs |
| D3 | New crates published to crates.io or `publish = false`? | Moot unless the split is revived for a non-build reason |
| D4 | Backend alias: forwarded features (4.1-1) or generic handlers (4.1-2)? | Moot unless the split is revived |
| D5 | Granularity: 13 crates as in §4, or a coarser first cut (kernel + router + rest + rpc + mcp + workers)? | Moot unless the split is revived |
| D6 | Start with Phase 0 regardless of D1–D5? | Yes |
