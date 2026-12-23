# Roadmap

**Current Milestone:** M1 — Stability & Safety
**Status:** In Progress

---

## M1 — Stability & Safety

**Goal:** Eliminate all production panic paths, fix HIGH/MEDIUM concerns from CONCERNS.md, and bring critical path test coverage to an acceptable baseline. Makes the codebase safe to release as GA.

**Target:** v8.4.0-GA (no explicit date)

### Features

**Panic Elimination** - COMPLETE

- Replace all `.unwrap()` / `panic!()` in production paths with `MappedErrors`
- Notifier email parsing (NPANIC-01..03) — done `b41b381c`
- Tera template init (NPANIC-04..05) — done `b41b381c`
- Service host selection (NPANIC-06) — done `b41b381c`

**Forwarded Header Compliance** - PLANNED

- Implement RFC 7239 `Forwarded` header parsing in `router/mod.rs`
- Validate `X-Forwarded-For` only from trusted proxies
- Replace the `TODO` at `router/mod.rs:53-55`

**JWT Secret Minimum Length Validation** - PLANNED

- Add ≥256-bit check in `lib/http_tools/src/functions/encode_jwt.rs`
- Return `MappedErrors` on undersized secrets

**Router & Auth Middleware Tests** - PLANNED

- Unit tests: source IP validation, method permission checks, secret injection, header filtering, URL building
- Integration tests: all REST/RPC/MCP endpoint handlers via `actix-rt::test`

**mTLS Client Certificate Authentication** - PLANNED

- Implement client cert validation in `inject_downstream_secret.rs`
- Unblock the `TODO` in `core/src/domain/dtos/http_secret.rs:66`

---

## M2 — Observability & Resilience

**Goal:** Improve operational visibility and harden the database and async initialization layers.

### Features

**Database Integration Tests** - PLANNED

- testcontainers-based PostgreSQL tests for all Diesel repositories
- Catch migration regressions before production

**Connection Pool Limits** - PLANNED

- Verify and document `DieselDbPoolProvider` pool size configuration
- Add hard limits to prevent DB exhaustion

**Async Config Initialization** - PLANNED

- Replace `lazy_static! + Mutex` in `lib/config/src/settings.rs` with `tokio::sync::OnceCell`
- Eliminate lock contention on startup

---

## M3 — Auth Evolution

**Goal:** Reduce friction for end users with passwordless login and enable Mycelium to run with zero external dependencies for simpler deployments.

### Features

**Magic Link (Passwordless Login)** - COMPLETE

Spec: `.claude/specs/features/magic-link-auth/`

- Two-secret design: UUID token (in email link) + 6-digit code (shown on gateway HTML page)
- Token single-use on display; code single-use on verify
- `POST /_adm/beginners/users/magic-link/request` — sends email with display link
- `GET /_adm/beginners/users/magic-link/display?token&email` — gateway-rendered HTML page with code
- `POST /_adm/beginners/users/magic-link/verify { email, code }` — issues JWT
- JWT identical to password-based login (`iss: "mycelium"`, HS512)
- Fix: `BEGINNERS_ACCOUNTS_CREATE` RPC dispatcher accepts internal provider

**Standalone Mode** - IMPLEMENTED (SM-T1..T30 done, including the full scripted E2E smoke)

Spec: `.claude/specs/features/standalone-mode/` (spec.md + design.md + tasks.md, 2026-07-06/07)
Docs: `docs/book/src/23-standalone-mode.md`. Tracking issue: #159.

- Run Mycelium with zero external runtime deps: no PostgreSQL, no Redis, no SMTP, no Vault —
  **verified end-to-end**, not just built: the standalone binary boots against an empty working dir,
  auto-provisions its SQLite database, and serves `/health`, confirmed across real process restarts
  and a real `docker build`/`docker run`/`docker restart` cycle.
- SQLite backend lives in its own sibling crate, `adapters/diesel_sqlite` (not a feature on the
  Postgres adapter) — a parallel schema + model set was required, since every table uses
  Postgres-only Diesel types (`Uuid`, `Timestamptz`, `Jsonb`, `Array`), each mapped to SQLite TEXT
  with dedicated encode/decode helpers.
- In-process cache replaces Redis via a new sibling crate, `adapters/moka_cache`, implementing
  `KVArtifactRead`/`Write` with true per-key TTL (a `moka::Expiry` impl, not the crate's uniform
  `time_to_live`).
- Secrets **auto-generated on first boot and persisted** (OS keyring preferred, encrypted
  AES-256-GCM local-file fallback — keyring is usually absent on container/air-gapped/edge targets;
  verified this is exactly what happens in a real Docker container).
- Email falls back to lettre `StubTransport` (default, logs the magic-link URL) or `FileTransport`
  (`.eml`); real SMTP is also available, opt-in via an optional `[smtp]` config section (same
  precedence logic and construction path as full mode).
- Selected at **compile time** via a `standalone` cargo feature (separate binary/image) — mutually
  exclusive with the default `full` feature via a `compile_error!` guard. A runtime
  `mode = "standalone"` flag was rejected early: Postgres-only column types cannot compile against
  the SQLite backend in one binary.
- Single binary, zero infra: ideal for local dev, edge deployments, and small teams.
- Internal (database-backed) JWT auth is enabled by default (`[auth.internal.define]`) with
  `jwtSecret` wired into the same autogen-secrets flow as `tokenSecret`/HMAC — verified end-to-end
  with a real magic-link request through a running standalone instance. All three secrets now also
  honor an operator-supplied `{ env = "..." }` value as an explicit override before falling back to
  keyring/file/generate, matching SM-R9's original resolution order.
- Mycelium's email validation accepts `localhost` as a domain (in both build modes), so a fresh
  standalone install doesn't need a placeholder real-looking domain for `noreplyEmail`/`supportEmail`.
- The full scripted E2E smoke (magic-link → add a downstream route → proxy a request) is automated
  and repeatable: `scripts/standalone-e2e-smoke.sh` boots a real standalone binary against an empty
  temp dir and asserts every step, including a config-declared downstream route proxied through the
  gateway (routes are config-driven — `[api.services]`/`[[service-name]]` — not REST-managed).

**Staff Bootstrap (Autonomous First-Login Onboarding)** - IMPLEMENTED (SB-T1..T17 done)

Spec: `.claude/specs/features/staff-bootstrap/` (spec.md + design.md + tasks.md, 2026-07-13)

- Replaces the credential-driven CLI path (`accounts create-seed-account`, which needed
  `DATABASE_URL` typed at execution time) with a **self-service, one-time, web-based onboarding
  flow** served by the running gateway itself for autonomous deploys (e.g. dokploy) — no external
  interface required beyond a browser and the operator's own deploy config.
- New **generalized key/value settings table** `instance_settings` (Postgres **and** SQLite, `key
  PK`/`value JSONB`) — reusable for any future instance-wide setting, not shaped around this one
  flag. The staff bootstrap claim is its first consumer: a row keyed `staff_bootstrap` whose
  *presence* means claimed, whose *absence* means pending — no `status` column to drift out of
  sync. Multi-replica safe via a single atomic `INSERT ... ON CONFLICT (key) DO NOTHING`; whoever's
  insert lands wins the claim, no separate CAS-update step or advisory locks needed.
- The "proof you are the deployer" is an **operator-supplied secret** (`staff_bootstrap_secret`,
  `SecretResolver`-backed, same pattern as every other gateway secret) — not a generated/logged
  token, which would break down across replicas, and not a pre-configured email, which would force
  a redeploy over a typo. Bootstrap is opt-in: unset the secret and the three new routes
  (`/_adm/instance/bootstrap*`) 404 unconditionally, zero behavior change for existing deployments.
- Reuses the existing magic-link use-cases (`request_magic_link`/`verify_magic_link`) completely
  unmodified — verified zero diff against `develop`. The operator's browser genuinely bounces
  through the standard magic-link display page to read the 6-digit code before returning to
  complete the claim (four hops total, not three — the email template and display page are
  untouched, by design, to keep the reuse total).
- `claim_staff_bootstrap` attempts the key insert first, with no cross-repo transaction (none exist
  anywhere in this codebase — verified against `create_seed_staff_account`'s precedent): the claim
  insert runs before the Account repo is ever touched, so a lost race never creates anything to roll
  back.
- The manual CLI path (`create-seed-account`) is unchanged and remains available; using it also
  best-effort closes the web bootstrap flow so both paths stay consistent.
- `instance_settings.created_by`/`updated_by` (JSON, nullable) record who wrote each entry. This
  drove a generalization of the shared `WrittenBy` DTO (`core/src/domain/dtos/written_by.rs`):
  `id`/`from` are now optional and an independent, base64-encoded `email` field carries identity
  even before any User/Account exists (the staff bootstrap flow's exact situation) — old
  `created_by`/`updated_by` JSON on `account`/`webhook` rows (no `email` key) still deserializes
  unchanged, no retroactive migration.
- Postgres migration is operator-applied (`sql/migrations/20260713_01_instance_settings.sql`),
  matching this project's existing manual-migration convention (verified: the prior
  envelope-encryption migration isn't auto-applied either); a missing table degrades boot
  gracefully (logged, non-fatal) rather than panicking, since this is an optional, opt-in feature.

**Messaging Platform Identity Providers (WhatsApp + Telegram)** - PLANNED

WhatsApp and Telegram as identity sources for Mycelium accounts. Scoped to accounts (not
user-level). Credentials configurable per tenant.

_Identity linking (one-time per account)_

- Telegram: Mini App submits `initData` to `POST /auth/telegram/link`; Mycelium verifies
  HMAC-SHA256 locally using the tenant bot token; stores `from.id` + `from.username` in
  `AccountMetaKey::TelegramUser`
- WhatsApp: user initiates from Mycelium UI; receives a short-lived code; sends it to the
  tenant WhatsApp Business number; Mycelium webhook validates `X-Hub-Signature-256` on the
  raw body and stores `wa_id` in `AccountMetaKey::WhatsAppUser`
- Both: identity stored only after platform-verified challenge — never self-declared

_Telegram Mini App login (direct session, optional)_

- Mini App submits `initData` to `POST /auth/telegram/login`
- Mycelium verifies HMAC-SHA256, resolves account by `from.id`, issues session token
- WhatsApp has no Mini App equivalent — no direct login path for WA

_Webhook ingestion and body-based identity resolution_

- Mycelium exposes public webhook endpoints per tenant:
  `POST /webhooks/telegram/{tenant_id}` and `POST /webhooks/whatsapp/{tenant_id}`
- Incoming payloads validated at the edge via platform signature before any processing:
  Telegram via `X-Telegram-Bot-Api-Secret-Token`; WhatsApp via `X-Hub-Signature-256`
- After validation, `from.id` (Telegram) or `wa_id` (WhatsApp) is extracted from the body
  and used to resolve the account — same lookup used for linking
- Routes can declare `identity_source: telegram | whatsapp`; when set, `check_security_group`
  extracts identity from the request body instead of expecting a JWT; the rest of the gateway
  pipeline (profile injection, downstream secret, routing) runs unchanged

_Infrastructure_

- New per-tenant config: Telegram bot token + webhook secret; WA app secret + phone number ID
  — stored via `SecretResolver`
- GIN index on `account.meta` for `telegram_user` and `whatsapp_user` key lookups
- HMAC-SHA256 verification utility in `lib/http_tools` (shared by Telegram initData and WA
  body signature verification)
- New `identity_source` field on `Route` DTO and corresponding branch in `check_security_group`
- `AccountMetaKey::TelegramUser` and `AccountMetaKey::WhatsAppUser` already exist

---

## M4 — Gateway Policy

**Goal:** Give operators fine-grained control over downstream API consumption with quota enforcement at the gateway layer.

### Features

**Rate Limiting for Downstream APIs** - DONE (issue #146, `[api.rateLimit]` in TOML)

- Implemented in TOML rather than the gateway DB: the per-route and per-service limits live in the config file, validated at boot. Tenant-level overrides remain out of scope.

- Per-route and per-tenant configurable quotas (req/min, req/day)
- Quota config stored in gateway DB alongside route definitions
- Enforcement via middleware before the request is forwarded downstream
- HTTP 429 with `Retry-After` header on limit exceeded
- Tenant-level override support (e.g., premium tenants get higher quotas)

**Gateway-level Inbound Rate Limiting** - DONE (`perClientIp` and `max` in `[api.rateLimit]`)

- Per-IP barrier counted before routing and login; global ceiling via `max`
- Configurable via gateway settings

---

## M5 — MCP & Ecosystem

**Goal:** Stabilize and extend the MCP endpoint for production LLM agent use cases.

### Features

**MCP Tool Schema Validation** - PLANNED

- Validate tool input against downstream OpenAPI schema before forwarding
- Return structured JSON-RPC errors on schema mismatch

**MCP Authentication Scoping** - PLANNED

- Per-tool auth context injection
- Allow downstream services to declare required scopes per MCP tool

**Guest Role Endpoints** - PLANNED

- Complete the `TODO` implementation in `guest_role_endpoints.rs`
- Cover with integration tests

---

## M6 — Mycelium Hub

**Goal:** Enable multiple Mycelium instances to federate identities, so a user authenticated in one node is recognized by all nodes in the hub — without duplicating user stores.

### Features

**Inter-node Identity Federation** - PLANNED

- Nodes discover each other via a hub registry (DNS-SD or static config)
- Identity tokens issued by any node carry a `node_id` claim
- Receiving node validates the token signature against the issuing node's public key (fetched on first contact, cached with TTL)
- No shared database required — each node keeps its own store; only token validation is federated
- Trust model: explicit allowlist of trusted node URLs per instance

**Hub Node Registry** - PLANNED

- New endpoint: `GET /hub/nodes` — list trusted peer nodes
- New endpoint: `POST /hub/nodes` — register a peer (admin only)
- Peer health checked periodically; stale nodes marked inactive

**Cross-node Profile Propagation** - PLANNED

- Profile (identity context) injected by the originating node and forwarded as a signed header
- Receiving node verifies signature and passes Profile to downstream as usual
- Downstream services remain unaware of the multi-node topology

---

## Future Considerations

- **WebAuthn / Passkey** — hardware-backed passwordless auth (Touch ID, YubiKey); add after magic link proves adoption
- JSONB column schema validation (prevent schema drift in `up.sql`)
- Config hot-reload for non-critical settings (log level, rate limits)
- `cargo audit` in CI + Dependabot integration for dependency CVEs
- Route matching optimization (HashMap/trie) for high service-count deployments
- GA version release: promote out of `8.3.1-beta.x` once M1 is complete
