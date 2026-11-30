# New Device Login Alert Tasks

**Design**: `.claude/specs/features/new-device-login-alert/design.md`
**Status**: In Progress

**Branch**: gateway `feat/new-device-login-alert` stacked on `feat/staff-totp-enforcement`;
webapp `feat/recent-login-activity` stacked on `feat/hosted-login-only`. **User instruction
(2026-11-29): implement sequentially, one independent local commit per task, stop only when truly
necessary; no push.**

**Gates**: same as `staff-totp-enforcement/tasks.md` (quick = crate tests; full = fmt check +
workspace build + workspace tests (+ postgres-only / standalone / federation builds when adapters
change); webapp = `yarn build && yarn lint && yarn test`).

**Test convention**: core dtos/use-cases/models → unit (mockall); diesel_sqlite repos → unit
(in-memory); diesel_postgres → build + smoke; ports handlers/templates → build + UAT; new adapter
crate → unit.

**Parallelism**: Rust tasks sequential (shared tree + target dir). L17 (webapp) `[P]` after L15.

---

## Execution Plan

```
L1 ─┐
L2 ─┼→ L4 → L5 → L6 → L7 → L8 → L9 → L10 → L11 → L12 → L13 → L14 → L15 → L16 → L18 → L19
L3 ─┘                                                              L15 → L17 [P] ──────────┘
```

---

## Task Breakdown

### L1: Trusted client IP resolution
**Status**: Done (7c5726d6)
**What**: `TrustedProxies` (ipnet CIDR list, strict parsing) in `ApiConfig` (`[api] trustedProxies`,
default empty) and `[api] trustedProxyHeader` (`x-forwarded-for` default | `forwarded`); `ports/api/src/client_context/resolve_trusted_client_ip.rs`; move
`parse_forwarded_for` to `client_context/parse_forwarded_for.rs` (router imports it).
**Depends on**: None — **Requirement**: NDL-01, NDL-02
**Done when**: unit tests for: empty list → peer; untrusted peer with spoofed XFF → peer; trusted
peer → right-most untrusted hop; all trusted → left-most; `trustedProxyHeader = "forwarded"` reads only `Forwarded`;
malformed hop → last valid; IPv6; invalid CIDR → config error; trusted peer forwarding an
attacker-supplied `Forwarded` header with `trustedProxyHeader = "x-forwarded-for"` → the XFF hop
wins (the other header is never read). Gate: full.
**Tests**: unit — **Gate**: full

### L2: Login tracking DTOs
**Status**: Done (ea44d1b6)
**What**: `core/src/domain/dtos/login_tracking/`: `DeviceId`, `DeviceIdDigest`, `UserAgentText`
(512-byte truncation), `normalize_user_agent.rs` + `DeviceFingerprint`, `LoginClientContext`,
`LoginChannel`, `LoginLocation`, `LoginEvent`, `KnownDevice`, `DeviceNovelty`.
**Depends on**: None — **Requirement**: NDL-04, NDL-05
**Done when**: normalizer tests over real UA strings (Chrome/Edge/Opera/Samsung/Firefox/Safari on
Windows/macOS/iOS/Android/Linux/ChromeOS, missing UA, garbage); digest stability; truncation on
a UTF-8 boundary. Gate: quick.
**Tests**: unit — **Gate**: quick

### L3: `LoginTrackingConfig`
**Status**: Done (2546fd38)
**What**: `core/src/models/login_tracking_config.rs` (+ geoIp sub-struct), defaults, validation,
`#[serde(default)]` in `CoreConfig`; commented examples in the 3 `settings/*.example.toml`.
**Depends on**: None — **Requirement**: NDL-08, NDL-10, NDL-15, NDL-17
**Done when**: tests: absent → defaults; geoIp absent → disabled; zero retention rejected; unknown
key rejected. Gate: quick.
**Tests**: unit — **Gate**: quick

### L4: Ports
**Status**: Done (c3a51c68)
**What**: `core/src/domain/entities/login_tracking/` traits `KnownDeviceFetching`,
`KnownDeviceRegistration`, `LoginEventRegistration`, `LoginEventFetching`,
`LoginLocationResolving` (automock).
**Depends on**: L2 — **Requirement**: NDL-09
**Done when**: compiles; mocks available. Gate: full.
**Tests**: none (traits) — **Gate**: full

### L5: Postgres storage
**Status**: Done (aa16b0ee)
**What**: migration `adapters/diesel_postgres/sql/migrations/<date>_01_login_tracking.sql`
(idempotent, grants per convention), `up.sql` fold, schema, models, repos registered in
`SqlAppModule`.
**Depends on**: L4 — **Requirement**: NDL-09
**Done when**: migration applies twice on a throwaway PG; full gate + postgres-only build.
**Tests**: none in-crate — **Gate**: full

### L6: SQLite storage
**Status**: Done (1791b55d)
**What**: migration dir, schema, models, repos registered in `SqlAppModule`.
**Depends on**: L5 — **Requirement**: NDL-09
**Done when**: repo tests: upsert/find by digest and by fingerprint+channel, count, list paginated
desc, dedup query, purge both tables, cascade on user delete. Gate: full + standalone build.
**Tests**: unit — **Gate**: full

### L7: `adapters/geoip` crate
**Status**: Done (53ab4228)
**What**: new sibling crate: `MaxMindLocationResolver` (`maxminddb`), `DisabledLocationResolver`;
private/loopback short-circuit; constructor from `LoginTrackingConfig`.
**Depends on**: L4 — **Requirement**: NDL-15, NDL-16, NDL-18
**Done when**: tests: disabled → None; private IP → None without lookup; missing file → error; if a
MaxMind test DB can be vendored under its license (record the license; write against docs.rs of
the pinned `maxminddb` version — the lookup API changed across versions) (MaxMind-DB repo test-data), lookup of a known
test IP returns the expected country; otherwise document. Justification in crate README-less
doc comment + Cargo.toml comment. Gate: full.
**Tests**: unit — **Gate**: full

### L8: `decide_device_novelty`
**Status**: Done (c3d09dae)
**What**: `core/src/use_cases/role_scoped/beginner/login_tracking/decide_device_novelty.rs`.
**Depends on**: L6 — **Requirement**: NDL-05, NDL-17
**Done when**: tests: known cookie+fingerprint → Known; unknown cookie → New; known cookie,
other fingerprint → New; no cookie → fingerprint+channel match; country change with/without
`alertOnCountryChange`; `had_devices_before` correct. Gate: quick.
**Tests**: unit — **Gate**: quick

### L9: `notify_new_device_login` + templates
**Status**: Done (dcfb25e4)
**What**: use-case + `templates/{en-us,pt-br,es}/email/new-device-login.{jinja,subject}` (no auth
links; location block only when present).
**Depends on**: L8 — **Requirement**: NDL-07
**Done when**: tests: params rendered (date UTC, IP, browser, OS, channel, location optional);
template renders in 3 locales; the email tells the reader what to do if it wasn't them (secure
the mailbox, enable TOTP, contact staff). Gate: quick.
**Tests**: unit — **Gate**: quick

### L10: `register_login`
**Status**: Done (4cbcbd68)
**What**: orchestrating use-case (fingerprint, location, novelty, upsert, insert, notify rules:
first login, toggle, dedup).
**Depends on**: L9, L7 — **Requirement**: NDL-07, NDL-08, NDL-09, NDL-16
**Done when**: tests: first login → no email; second device → email; dedup window (sent alert,
same fingerprint + IP) → one email; first login then a different-cookie login with the same
fingerprint inside the window → email sent (silent baseline never dedups); different IP → email;
`notifyNewDevice=false` → recorded, no email; notification failure → Ok (logged). Gate: quick.
**Tests**: unit — **Gate**: quick

### L11: Hosted-login capture
**Status**: Done (835933d3)
**What**: `device_cookie.rs` set on `GET /authorize`; `build_login_client_context.rs`;
`HostedLoginSession.client_context`; `attach_email_code(.., client_context)` in core + both
adapters; `submit_email_url` passes it.
**Depends on**: L1, L10 — **Requirement**: NDL-03, NDL-06
**Done when**: tests: cookie attributes + Max-Age; malformed cookie replaced; session round-trips
context (core + SQLite); old session JSON deserializes. Gate: full + feature builds.
**Tests**: unit — **Gate**: full

### L12: Record on exchange and federation link
**Status**: Done (9fefbf1f)
**What**: `exchange_hosted_login_code` → `HostedLoginExchange { user, client_context }`;
`exchange_token_url` calls `register_login` best-effort (channel HostedLogin) after the JWT;
federation `link_callback` (channel FederationLink).
**Depends on**: L11 — **Requirement**: NDL-06, NDL-11
**Done when**: exchange use-case tests updated (context returned); gate full incl. federation.
**Tests**: unit (use-case) — **Gate**: full

### L13: Telegram recording
**Status**: Done (a409dad9)
**What**: Telegram login handler builds context from the request (no cookie) and records for the
personal account's owner user (resolve via account owners; skip+log when none).
**Depends on**: L12 — **Requirement**: NDL-05, NDL-11
**Done when**: use-case-level test for owner resolution/skip; gate full.
**Tests**: unit — **Gate**: full

### L14: Retention
**Status**: Done (43c062c9)
**What**: `ports/api/src/dispatchers/login_tracking_retention.rs` (hourly, email dispatcher tick).
**Depends on**: L6 — **Requirement**: NDL-10
**Done when**: tests mirror `notification_dispatch_retention` (due/not due, failure counts as run,
cutoffs from config). Gate: full.
**Tests**: unit — **Gate**: full

### L15: List own login events
**Status**: Done (237de484)
**What**: use-case `list_own_login_events` + RPC `beginners.loginActivity.list` (params, dispatcher
using the authenticated email, OpenRPC, schema.json; REST mirror if convention).
**Depends on**: L6 — **Requirement**: NDL-12
**Done when**: tests: only caller's events, pagination, no user param. Gate: full.
**Tests**: unit — **Gate**: full

### L16: Wiring
**Status**: Done (no code change: app data was wired in L11–L13 on `base_app`, shared by every
build mode; the retention was registered in the email dispatcher by L14 (43c062c9). Verified by a
standalone boot smoke: boots without geoIp and with the GeoIP2 test DB; a bad `databasePath`
fails the boot with "Error opening the GeoIP database"; hosted logins recorded `login_event` /
`known_device` rows (second device from 81.2.69.142 → GB/London, alert sent); expired rows
purged by the retention on the first tick; `beginners.loginActivity.list` and
`GET /_adm/beginners/users/login-activity` return the caller's events.)
**What**: `main.rs` app data (`TrustedProxies`, `LoginTrackingConfig`, location resolver
built once at boot — fail fast on bad GeoIP path), dispatcher registration.
**Depends on**: L11–L15 — **Requirement**: NDL-01, NDL-15
**Done when**: gateway boots in standalone with and without geoIp; full gate + feature builds.
**Tests**: none (wiring) → L19 — **Gate**: full

### L17: Webapp recent activity [P]
**What**: regenerate OpenAPI types if needed; typed RPC wrapper; "Recent activity" section in
Dashboard profile; i18n en/pt-br/es; vitest for the component/hook.
**Depends on**: L15 — **Requirement**: NDL-13
**Done when**: webapp gate green.
**Tests**: unit (vitest) — **Gate**: webapp

### L18: Docs
**Status**: Done
**What**: book section "Login tracking" (K8s ingress vs direct exposure, `trustedProxies` +
`trustedProxyHeader` examples, `externalTrafficPolicy: Local` / PROXY protocol caveat, pod-CIDR
trust caveat, first-login baseline limitation, cookie, retention, GeoIP download + mount), config reference,
RPC table, pt-BR.
**Depends on**: L16 — **Requirement**: NDL-14, NDL-18
**Done when**: mdbook builds en + pt-BR. Gate: full.
**Tests**: none — **Gate**: full

### L19: Verification
**Status**: Done (gateway; L17 webapp verified separately) — fix bcb7a643
**Results** (2026-11-30):
- Gate: fmt ok; workspace build ok and warning-free after bcb7a643 (removed
  test-only `TrustedProxies::is_empty`, the only dead_code warning); tests
  1382 passed / 0 failed / 2 ignored; postgres-only, standalone, federation
  builds ok.
- Schema (postgres:16): branch `up.sql` fresh install ok; develop `up.sql` +
  `20261129_01` + `20261130_01` applied twice (idempotent, NOTICEs only);
  `pg_dump -s` of both databases identical.
- Postgres-only smoke (GeoIP test DB, `trustedProxies = ["127.0.0.1/32"]`):
  first login → new, no email; same jar → known; new jar + XFF 81.2.69.142 →
  email (London, GB / Chrome / Windows / sign-in page), `alert_sent`; same jar
  + IP → known; new jar same UA + IP within window → new, deduped (no email);
  new jar other IP → email; known jar from SE (country change) → new, email;
  `trustedProxies = []` + XFF → peer IP; trusted peer + only `Forwarded` (XFF
  mode) → peer IP; multi-hop XFF → right-most untrusted hop;
  `trustedProxyHeader = "forwarded"` reads `Forwarded`, ignores XFF; DB holds
  only SHA-256 of the cookie; RPC + REST list only the caller's events, no
  digest/user agent; retention purged 181-day event and 401-day device, kept
  179/399-day rows; TOTP enrolment and challenge logins recorded (second one
  emailed).
- Standalone smoke: same first/known/new/dedup/country-change/Forwarded-ignored
  results, retention purge, RPC list (pagination 1-based, `page` 0 clamps to 1).
- Not run live: Telegram and federation-link recording (need per-tenant bot
  setup / a second peer instance); code paths reviewed, covered by wiring only.

**What**: full gates; UAT smoke in standalone and Postgres-only: first login (no email), same
browser again (no email), new cookie jar (email), spoofed XFF from untrusted peer (ignored),
trusted peer XFF (real IP shown), GeoIP on with test DB (country shown; country change alert),
retention purge, RPC list, Telegram if feasible.
**Depends on**: L16, L17, L18
**Done when**: all green; report to user.

---

## Validation

### Granularity

All tasks are one concept (L5/L6 are one storage adapter each; L11 is one capture flow across the
session layers that must change together to compile). ✅

### Diagram-Definition Cross-Check

| Task | Depends On | Diagram | Status |
|---|---|---|---|
| L1 | None | start | ✅ |
| L2 | None | start | ✅ |
| L3 | None | start | ✅ |
| L4 | L2 | L2 → L4 | ✅ |
| L5 | L4 | L4 → L5 | ✅ |
| L6 | L5 | L5 → L6 | ✅ |
| L7 | L4 | chain (after L6; L4 satisfied) | ✅ |
| L8 | L6 | chain | ✅ |
| L9 | L8 | L8 → L9 | ✅ |
| L10 | L9, L7 | chain | ✅ |
| L11 | L1, L10 | chain | ✅ |
| L12 | L11 | L11 → L12 | ✅ |
| L13 | L12 | L12 → L13 | ✅ |
| L14 | L6 | chain | ✅ |
| L15 | L6 | chain | ✅ |
| L16 | L11–L15 | chain | ✅ |
| L17 | L15 | L15 → L17 | ✅ |
| L18 | L16 | L16 → L18 | ✅ |
| L19 | L16, L17, L18 | → L19 | ✅ |

### Test Co-location

| Task | Layer | Convention | Task says | Status |
|---|---|---|---|---|
| L1 | ports pure fn + config | unit | unit | ✅ |
| L2, L3 | core dtos/models | unit | unit | ✅ |
| L4 | traits | none | none | ✅ |
| L5 | PG | none | none + migration applied | ✅ |
| L6 | SQLite | unit | unit | ✅ |
| L7 | adapter crate | unit | unit | ✅ |
| L8–L10, L12, L13, L15 | core use-cases | unit | unit | ✅ |
| L11 | core dto + sqlite + ports | unit | unit | ✅ |
| L14 | dispatcher logic | unit | unit | ✅ |
| L16 | wiring | none | none → L19 | ✅ |
| L17 | webapp | vitest | unit | ✅ |
| L18 | docs | none | none | ✅ |
