# New Device Login Alert Design

**Spec**: `.claude/specs/features/new-device-login-alert/spec.md`
**Context**: `context.md` (D1–D4 locked)
**Depends on**: `staff-totp-enforcement` (hosted login is the only native login; session stages)
**Status**: Draft

---

## Architecture Overview

The browser is guaranteed present only on the hosted-login pages. The device cookie is issued
there, the client context (device, IP, UA) is captured into the hosted-login session, and the
login is **recorded when the session is consumed** (token exchange or federation link), which is
the only moment a login actually succeeds.

```mermaid
sequenceDiagram
    participant B as Browser
    participant G as Gateway (hosted login)
    participant C as OAuth client (webapp/backend)
    participant DB as SQL
    B->>G: GET /authorize
    G-->>B: page + Set-Cookie myc_device (if absent)
    B->>G: POST /email (cookie myc_device)
    G->>G: resolve_trusted_client_ip + UA
    G->>DB: attach_email_code(.., client_context)
    B->>G: POST /code [→ /totp]
    G-->>B: 303 redirect_uri?code=..
    C->>G: POST /token
    G->>DB: consume_authorization_code → session (with client_context)
    G->>G: register_login (device novelty, GeoIP)
    G->>DB: upsert known_device, insert login_event
    G->>DB: queue email/new-device-login (if new and not first login)
    G-->>C: access_token
```

Telegram login has no browser cookie: its context comes from the request itself, and novelty is
decided by fingerprint + channel.

---

## Code Reuse Analysis

| Component | Location | How to Use |
|---|---|---|
| Forwarded parser | `ports/api/src/router/initialize_downstream_request.rs::parse_forwarded_for` | Move to its own file and reuse in the trusted resolver (router keeps its current untrusted behavior — out of scope) |
| Hosted-login cookie | `rest/hosted_login/hosted_login_session_cookie.rs` | Same attributes for `myc_device` (HttpOnly, Lax, Secure by scheme, path `HOSTED_LOGIN_PATH`) + `Max-Age` |
| Session JSON row | `HostedLoginSession` + `attach_email_code` | New `client_context` field (serde default) written by `attach_email_code`; no migration |
| Notification | `support::dispatch_notification` + `templates/{en-us,pt-br,es}/email/*` | New `email/new-device-login` |
| Retention tick | `ports/api/src/dispatchers/notification_dispatch_retention.rs` | Same hourly pattern for login events and stale devices, from the same dispatcher tick |
| New table template | `notification_dispatch` (commit `e8c44aef`) | Same layout: dto, entities, PG migration + `up.sql` fold, SQLite migration, models, repos in both adapters |
| Secret digest | `TotpSecretDigest` pattern (SHA-256 hex) | `DeviceIdDigest`: DB stores only the digest of the cookie value |
| Config section | `core/src/models/service_notifications_config.rs` | `LoginTrackingConfig` under `[core.loginTracking]` |

---

## Components

### 1. Trusted client IP (NDL-01/02)

- **Config**: `[api] trustedProxies = ["10.0.0.0/8", "fd00::/8"]` → `ApiConfig.trusted_proxies:
  TrustedProxies` (first-class collection of `ipnet::IpNet`; invalid CIDR fails config load;
  default empty) and `[api] trustedProxyHeader = "x-forwarded-for" | "forwarded"` (default
  `x-forwarded-for`). **Only the configured header is read** — choosing by presence would let a
  client inject a `Forwarded` header that most ingresses pass through untouched.
- **Location**: `ports/api/src/client_context/resolve_trusted_client_ip.rs`
  `fn resolve_trusted_client_ip(peer: Option<IpAddr>, headers: &HeaderMap, trusted: &TrustedProxies) -> Option<IpAddr>`
  - `trusted` empty or `peer` untrusted → `peer`.
  - Else hops = the configured header's chain (`X-Forwarded-For` or RFC 7239 `Forwarded: for=`); walk
    right-to-left, return the first hop not inside `trusted`; all trusted → left-most; malformed
    hop → stop, return the last valid hop seen (or `peer`).
- `parse_forwarded_for` moves to `ports/api/src/client_context/parse_forwarded_for.rs` (router
  imports it from there).

### 2. Client context capture (NDL-03/04/06)

- **DTOs** (`core/src/domain/dtos/login_tracking/`):
  - `DeviceId` (opaque, 32 random bytes base64url) + `DeviceIdDigest` (SHA-256 hex).
  - `UserAgentText` (truncated to 512 bytes on construction).
  - `DeviceFingerprint { browser_family, os_family }` with
    `DeviceFingerprint::from_user_agent(Option<&UserAgentText>)` — hand-written normalizer
    (`normalize_user_agent.rs`): browser ∈ {Edge, Opera, Samsung Internet, Firefox, Chrome,
    Safari, Other} (order matters: Edge/Opera/Samsung before Chrome, Chrome before Safari), OS ∈
    {Windows, macOS, iOS, Android, Linux, ChromeOS, Other}; missing UA → `unknown/unknown`.
  - `LoginClientContext { device_id_digest: Option<DeviceIdDigest>, ip: Option<IpAddr>, user_agent: Option<UserAgentText> }`.
  - `LoginChannel { HostedLogin, FederationLink, Telegram }`.
- **Device cookie** `ports/api/src/rest/hosted_login/device_cookie.rs`: `myc_device`, set on the
  `GET /authorize` response when absent or malformed; `Max-Age = deviceCookieLifetimeDays`.
- **Capture**: `submit_email_url` builds `LoginClientContext` (cookie → digest, IP via §1, UA
  header) through `ports/api/src/client_context/build_login_client_context.rs` and passes it to
  `send_hosted_login_code` → `attach_email_code(.., client_context)`; stored in
  `HostedLoginSession.client_context` (`#[serde(default)]`).
- **Read back**: `exchange_hosted_login_code` returns `HostedLoginExchange { user, client_context }`
  (consumed session); `exchange_token_url` and federation `link_callback` use it.
  `client_context` is `None` only for sessions created before this feature (in flight at the
  upgrade): those logins are **not recorded** (debug log), since an empty context would be
  reported as a new device and could email the user.
- **Location resolver**: built once at boot (`myc_geoip::build_location_resolver`, fails on an
  unreadable configured database) and registered as `web::Data<dyn LoginLocationResolving>`;
  the port helper `ports/api/src/login_tracking/record_login.rs` wraps `register_login`
  best-effort for every caller.

### 3. Recording and novelty (NDL-05/07/08/09/11, NDL-15..17)

- **Use-case** `core/src/use_cases/role_scoped/beginner/login_tracking/register_login.rs`:
  `register_login(user: &User, context: LoginClientContext, channel, config, location_resolving, device repos, event repo, message + tenant repos) -> Result<LoginEvent, MappedErrors>`
  1. `fingerprint = DeviceFingerprint::from_user_agent`, `location = resolver.resolve(ip)`.
  2. `decide_device_novelty` (own file): with digest → `find_by_device_digest(user, digest)`;
     without → `find_by_fingerprint(user, fingerprint, channel)`. Known iff found AND fingerprint
     equal (cookie path) AND NOT (`alertOnCountryChange` && both countries known && differ).
     Returns `DeviceNovelty { New, Known }` plus `had_devices_before`.
  3. `New && had_devices_before && notifyNewDevice && !recent_alert(user, fingerprint, ip, dedup window)`
     → `notify_new_device_login`; the event is stored with `alert_sent = true` only when the email
     was queued. Dedup matches **only events whose alert was sent** with the same fingerprint AND
     IP (a silent first login or a different IP never suppresses an alert — browser/OS families
     are shared by many users) (own file; `dispatch_notification("email/new-device-login", ..)`
     with date UTC, IP, browser, OS, channel, location).
  4. Upsert `known_device` (first/last seen, last country), insert `login_event`.
  - **Order** (security review): novelty → alert decision → notify → upsert → event insert. The
    device is marked known only after the alert went out, so a later storage error cannot
    swallow it; a failed dedup query is logged and treated as "not deduplicated" (alert sent,
    fail closed). An upsert/insert error after the alert is returned as an error (the alert was
    already delivered — acceptable).
- **Callers** wrap it best-effort: errors are logged with `warn!`, never fail the login (NDL-08
  AC4, NDL-09 AC5).
  - `exchange_token_url` after the JWT is minted (channel `HostedLogin`).
  - federation `link_callback` after the link is accepted (channel `FederationLink`).
  - Telegram login handler: context from the request (no cookie), user = the personal account's
    owner user(s) via account owners; channel `Telegram`. If the account has no resolvable owner
    user, skip recording (logged).
- `bootstrap_complete` issues no session anymore → not a login.

### 4. GeoIP (NDL-15..18)

- **Port** `core/src/domain/entities/login_tracking/login_location_resolving.rs`:
  `fn resolve(&self, ip: IpAddr) -> Option<LoginLocation>` (`LoginLocation { country_code, city }`).
- **Adapter crate** `adapters/geoip` (sibling crate, per adapter-separation rule):
  `MaxMindLocationResolver` (reads `.mmdb` once at boot with `maxminddb::Reader::open_readfile`;
  City or Country DB) and `DisabledLocationResolver` (always `None`). Private/loopback IPs →
  `None` without lookup.
- **Config** `[core.loginTracking.geoIp] databasePath`, `alertOnCountryChange` (default `true`).
  Missing/unreadable file when configured → boot error.
- **Dependency justification**: `maxminddb` (ISC, pure Rust, maintained by a MaxMind engineer,
  the de facto Rust reader; no network access, reads a local file). Not gated by a cargo feature:
  small, no native deps, inert unless configured. The operator downloads and licenses GeoLite2.

### 5. Storage (NDL-09/10)

- **Tables** (PG migration `2026MMDD_01_login_tracking.sql` + `up.sql` fold; SQLite migration):
  - `known_device(id UUID PK, user_id FK user ON DELETE CASCADE, device_id_digest TEXT NULL,
    fingerprint TEXT NOT NULL, channel TEXT NOT NULL, first_seen_at, last_seen_at,
    last_country_code TEXT NULL)`; unique `(user_id, device_id_digest)` where digest not null;
    index `(user_id, fingerprint, channel)`.
  - `login_event(id UUID PK, user_id FK CASCADE, device_id_digest TEXT NULL, fingerprint TEXT,
    ip TEXT NULL, user_agent TEXT NULL, channel TEXT, country_code TEXT NULL, city TEXT NULL,
    is_new_device BOOL, alert_sent BOOL, created_at)`; index `(user_id, created_at DESC)`.
- **Ports** (`core/src/domain/entities/login_tracking/`): `KnownDeviceFetching`
  (`find_by_device_digest`, `find_by_fingerprint`, `count_by_user`), `KnownDeviceRegistration`
  (`upsert`, `purge_unseen_since`), `LoginEventRegistration` (`create`, `purge_older_than`),
  `LoginEventFetching` (`list_by_user(page)`, `exists_sent_alert_since(user, fingerprint, ip, since)`).
- **Retention**: `ports/api/src/dispatchers/login_tracking_retention.rs` (hourly, from the email
  dispatcher tick like `NotificationDispatchRetention`): events older than `eventRetentionDays`
  (default 180), devices unseen for `deviceCookieLifetimeDays` (default 400).

### 6. Config (`[core.loginTracking]`)

```toml
[core.loginTracking]
notifyNewDevice = true            # default true
deviceCookieLifetimeDays = 400    # default 400
eventRetentionDays = 180          # default 180
newDeviceAlertDedupMinutes = 60   # default 60

# [core.loginTracking.geoIp]      # optional, off when absent
# databasePath = "/data/GeoLite2-City.mmdb"
# alertOnCountryChange = true
```

`core/src/models/login_tracking_config.rs` (+ `login_tracking_geo_ip_config.rs`), validated raw
struct + defaults like `service_notifications_config.rs`; `#[serde(default)]` on `CoreConfig`.

### 7. Recent activity (NDL-12/13)

- **Use-case** `list_own_login_events(profile/user, page)` → paginated `LoginEvent` (no user-id
  param; user from the authenticated credential, same pattern as T13 `authenticated_email`).
- **RPC** `beginners.loginActivity.list { page?, pageSize? }` + OpenRPC + schema.json; REST mirror
  only if beginners scope mirrors RPC (follow existing convention).
- **Webapp**: section "Recent activity" in the Dashboard profile screen: date, browser, OS, IP,
  location (when present), channel, "new device" badge; i18n en/pt-br/es; typed RPC wrapper.

### 8. Docs (NDL-14/18)

Must state the Kubernetes caveats: with a `LoadBalancer`/`NodePort` ingress Service on the
default `externalTrafficPolicy: Cluster`, kube-proxy SNATs the connection and the client IP is
lost before the ingress — use `externalTrafficPolicy: Local` or PROXY protocol between the LB and
the ingress; trusting the whole pod CIDR lets any pod forge XFF (prefer the ingress pods' CIDR or
IPs). Device detection does not depend on the IP; only the IP/location shown does. Known
limitation: right after deploy every user has zero known devices, so the first login (whoever
makes it) becomes the silent baseline.


Book: new chapter section "Login tracking" (proxy setup for K8s ingress vs direct exposure with
examples, cookie, retention, GeoIP with GeoLite2 download/mount via K8s volume or docker bind
mount); config reference; pt-BR.

---

## Error Handling Strategy

| Error Scenario | Handling | User Impact |
|---|---|---|
| Recording/notification fails | `warn!`, login continues | None |
| GeoIP DB missing at boot (configured) | Boot fails | Operator fixes path |
| IP not in DB / private | Location `None` | Email without location |
| Invalid `trustedProxies` CIDR | Config load fails | Operator fixes config |
| Malformed device cookie | Treated as absent; new cookie issued | One "new device" email at most |
| Missing UA | Fingerprint `unknown/unknown` | Login proceeds |

---

## Tech Decisions

| ID | Decision | Choice | Rationale |
|---|---|---|---|
| D-1 | Where the cookie is issued | `GET /authorize` | First browser page; every later POST carries it |
| D-2 | Where context is captured | `POST /email` into the session | Browser present; avoids touching the code/TOTP repo methods; IP seconds apart from completion |
| D-3 | When the login is recorded | When the session is consumed (`/token`, federation link) | Only point where the login succeeded; `/token` may be a backend call so its IP is not the user's |
| D-4 | Device id at rest | SHA-256 digest only | DB leak does not let anyone present as a known device |
| D-5 | UA parsing | Hand-written family normalizer | Spec: no new crate; families are stable across browser updates |
| D-6 | CIDR type | `ipnet` (already in the lockfile via reqwest) | Avoids hand-rolled CIDR math; no new download |
| D-7 | GeoIP | `adapters/geoip` crate with `maxminddb`, runtime-optional, no cargo gate | Adapter separation rule; inert unless configured |
| D-9 | Forwarded header choice | Explicit `trustedProxyHeader`, default XFF | Presence-based choice is spoofable |
| D-10 | Alert dedup | Only sent alerts, same fingerprint + IP | Fingerprint families are shared; a silent baseline must not suppress an attacker alert |
| D-8 | Router `resolve_client_ip` | Unchanged | Out of scope (ROADMAP "Forwarded Header Compliance"); parser shared |
