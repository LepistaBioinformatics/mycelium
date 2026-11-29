# New Device Login Alert Specification

## Problem Statement

Users have no way to know that someone logged into their account. If an inbox is compromised (and
the email code of hosted login is the only factor for most users), an attacker's login is silent.
Google-style "new device signed in" emails and a visible login history let users detect account
takeover quickly. The gateway must do this correctly whether it runs behind a Kubernetes ingress
(or other reverse proxy) or is exposed directly to the internet.

## Goals

- [ ] A user receives an email when a login happens from a device not previously seen for their
      account, with time, IP, browser and OS.
- [ ] A user can see their recent logins in the webapp.
- [ ] The client IP recorded is not spoofable when the operator declares its trusted proxies, and
      safe by default when it does not.

## Out of Scope

| Feature | Reason |
|---|---|
| Bundling or auto-downloading a GeoIP database | Licensing (MaxMind EULA) stays with the operator; gateway only reads a file the operator mounts |
| City-level location / maps | Country (+ optional city name) is enough for the alert |
| Revoking a session / "sign out this device" | JWTs are stateless; needs server-side sessions |
| Alerts for external OIDC IdP logins | Gateway never sees a login event for them |
| Using `trustedProxies` in the router's `resolve_client_ip` / `log_served_request` | Separate hardening (ROADMAP "Forwarded Header Compliance"); the extractor is built to be reused later |
| Per-IP rate limiting | ROADMAP item, unrelated |
| "This wasn't me" action flows (forced logout, TOTP reset) | Depends on revocation |

---

## User Stories

### P1: Trusted client IP resolution ⭐ MVP

**User Story**: As an operator, I want to declare which proxies are trusted, so that the IP shown
to users is the real client IP behind my ingress and cannot be forged by clients.

**Acceptance Criteria**:

1. WHEN `trustedProxies` (CIDR list, under `[api]`) is absent or empty THEN the client IP SHALL be
   `peer_addr` and forwarded headers SHALL be ignored.
2. WHEN `peer_addr` is inside a trusted CIDR THEN the client IP SHALL be the right-most entry of
   the configured `trustedProxyHeader` (`X-Forwarded-For` default, or RFC 7239 `Forwarded`) that
   is not inside a trusted CIDR; the other header SHALL never be read.
3. WHEN `peer_addr` is NOT trusted THEN forwarded headers SHALL be ignored, even if present.
4. WHEN every forwarded hop is trusted THEN the left-most entry SHALL be used.
5. WHEN a forwarded entry is malformed THEN resolution SHALL stop there and use the last valid
   hop (never panic).
6. WHEN a CIDR in config is invalid THEN config loading SHALL fail with a clear error.
7. THEN example configs SHALL show a commented `trustedProxies` for a typical K8s pod CIDR.

**Independent Test**: unit tests over (peer, headers, cidrs) tuples, incl. spoofed XFF from an
untrusted peer.

---

### P1: Device identification ⭐ MVP

**User Story**: As a user, I want the gateway to recognize my usual browsers, so that I am only
alerted for genuinely new devices.

**Acceptance Criteria**:

1. WHEN the hosted-login authorize page (`GET /authorize`) is served without a valid device
   cookie THEN the gateway SHALL set a device cookie: random opaque id (≥128 bits), `HttpOnly`, `Secure`,
   `SameSite=Lax`, scoped to the hosted-login path, long-lived (configurable, default 400 days).
2. THEN the gateway SHALL compute a fingerprint = normalized browser family + OS family from
   `User-Agent` (no raw-UA comparison, no new dependency).
3. WHEN the device cookie is known for the user AND the fingerprint matches the stored one THEN the
   device SHALL be "known".
4. WHEN the device cookie is unknown for the user, OR known but with a different fingerprint THEN
   the device SHALL be "new".
5. WHEN the login has no browser cookie context (Telegram) THEN the device SHALL be "known" iff the
   fingerprint (+ login channel) matches a stored device for the user.
6. THEN device id (digest), IP and raw UA (truncated) SHALL be captured at `POST /email` onto the
   hosted-login session and the login SHALL be recorded only when the session is consumed
   (`/token` or federation link).

**Independent Test**: two logins with the same cookie → one device; clear cookie → new device;
same cookie + different browser family → new device.

---

### P1: New device email ⭐ MVP

**User Story**: As a user, I want an email when my account is accessed from a new device, so that I
can react to a takeover.

**Acceptance Criteria**:

1. WHEN a login is recorded from a "new" device AND the user already had at least one recorded
   device THEN the gateway SHALL send `email/new-device-login` (en-us, pt-br, es) with date/time
   (UTC), IP, browser, OS, login channel and location (only when GeoIP is enabled).
2. WHEN it is the user's first-ever recorded login THEN no email SHALL be sent.
3. WHEN an alert was already sent for the same fingerprint and IP within the dedup window THEN no
   second email SHALL be sent; a silent (first-ever) login SHALL never suppress an alert.
4. WHEN email dispatch fails THEN the login SHALL still succeed (alerting is best-effort; failure
   logged).
5. THEN the email SHALL NOT contain any link that authenticates the user.
6. WHEN `[core.loginTracking] notifyNewDevice = false` THEN emails SHALL not be sent (history still
   recorded). Default: true.

**Independent Test**: stub transport (`.eml` / terminal) shows the email on second-device login
only.

---

### P1: Login history storage ⭐ MVP

**Acceptance Criteria**:

1. THEN each successful gateway-issued login (hosted login, bootstrap, Telegram) SHALL create a
   login event: user id, device id (nullable), fingerprint, IP, truncated UA, channel, new-device
   flag, timestamp.
2. THEN known devices SHALL be stored per user with first-seen and last-seen timestamps.
3. THEN storage SHALL exist in both Postgres (migration + `up.sql`) and SQLite.
4. THEN login events older than a configurable retention (default 180 days) SHALL be purged by a
   background task; known devices unused for longer than the cookie lifetime SHALL be purged.
5. WHEN recording fails THEN the login SHALL still succeed (logged).

---

### P2: Recent activity in the webapp

**User Story**: As a user, I want to see my recent logins, so that I can spot activity I do not
recognize.

**Acceptance Criteria**:

1. THEN a JSON-RPC method (beginners scope, own user only) SHALL return paginated login events of
   the authenticated user.
2. THEN the webapp SHALL show a "Recent activity" section (date, browser, OS, IP, channel, "new
   device" badge), i18n in en/pt-br/es.
3. WHEN a user asks for another user's events THEN it SHALL be impossible (no user-id parameter).

---

### P2: Optional GeoIP enrichment

**User Story**: As an operator, I want to optionally point the gateway at a GeoIP database, so that
alerts and history show where a login came from and a login from a new country is flagged.

**Acceptance Criteria**:

1. WHEN `[core.loginTracking.geoIp]` is absent THEN no GeoIP lookup SHALL happen and the feature
   SHALL behave exactly as without this story (default off).
2. WHEN `geoIp.databasePath` points to a MaxMind-format `.mmdb` file (GeoLite2-Country or
   GeoLite2-City, supplied and licensed by the operator) THEN each recorded login SHALL store the
   resolved country code (and city name when the DB provides it).
3. WHEN the configured file is missing or unreadable at boot THEN the gateway SHALL fail to start
   with a clear error (explicitly configured ≠ silently ignored).
4. WHEN the IP is private/loopback or not found in the DB THEN location SHALL be empty and the
   login SHALL proceed.
5. THEN the `new-device-login` email and the webapp history SHALL show the location when present
   and omit it otherwise.
6. WHEN `geoIp.alertOnCountryChange = true` (default `true` when GeoIP is enabled) AND a known
   device logs in from a country different from its last recorded country THEN the login SHALL be
   treated as "new device" (email sent).
7. WHEN the operator replaces the `.mmdb` file THEN a restart SHALL pick it up (hot reload out of
   scope).
8. THEN the GeoIP reader dependency SHALL be justified in the PR and, if Design decides so, gated
   behind a cargo feature; the docs book SHALL explain how to obtain and mount GeoLite2 (K8s
   volume / docker bind mount).

**Independent Test**: config with a test `.mmdb` (MaxMind publishes test DBs) → email shows
country; same cookie from an IP in another country → alert; no config → no location, no change.

---

## Edge Cases

- WHEN `User-Agent` is missing THEN fingerprint SHALL be `unknown/unknown` and the login proceeds.
- WHEN `User-Agent` is huge THEN it SHALL be truncated before storage (e.g. 512 bytes).
- WHEN the device cookie value is forged/unknown THEN it is treated as no cookie (new id issued).
- WHEN `/token` is called by a backend OAuth client THEN the IP/UA recorded SHALL be the browser's
  from `/code`, not the backend's.
- WHEN the same cookie is used by two different users on one browser THEN devices are per user.

---

## Requirement Traceability

| ID | Story | Phase | Status |
|---|---|---|---|
| NDL-01 | `trustedProxies` config, strict CIDR parsing, default empty | Design | Pending |
| NDL-02 | Right-to-left XFF/Forwarded resolution only from trusted peer | Design | Pending |
| NDL-03 | Device cookie issued at `GET /authorize` (attributes, lifetime config) | Design | Pending |
| NDL-04 | UA normalizer: browser family + OS family | Design | Pending |
| NDL-05 | Known/new decision (cookie + fingerprint; fingerprint-only for Telegram) | Design | Pending |
| NDL-06 | Capture at `POST /email` on HostedLoginSession, record on session consumption | Design | Pending |
| NDL-07 | `new-device-login` email (3 locales), no email on first login | Design | Pending |
| NDL-08 | Dedup + best-effort dispatch + `notifyNewDevice` toggle | Design | Pending |
| NDL-09 | Login event + known device storage (PG + up.sql + SQLite) | Design | Pending |
| NDL-10 | Retention purge (events + stale devices) | Design | Pending |
| NDL-11 | Bootstrap and Telegram flows record logins | Design | Pending |
| NDL-12 | RPC: list own login events | Design | Pending |
| NDL-13 | Webapp "Recent activity" | Design | Pending |
| NDL-14 | Docs book (proxy setup for K8s ingress / direct exposure) | Design | Pending |
| NDL-15 | Optional GeoIP config (`databasePath`), default off, fail-fast on bad file | Design | Pending |
| NDL-16 | Location stored on login events; shown in email + history when present | Design | Pending |
| NDL-17 | `alertOnCountryChange`: known device + new country → treated as new | Design | Pending |
| NDL-18 | GeoIP dependency justification + docs for obtaining/mounting GeoLite2 | Design | Pending |

**Coverage:** 18 total, 0 mapped to tasks.

---

## Success Criteria

- [ ] Behind an ingress with `trustedProxies` set, the email shows the real client IP; a client
      sending a forged `X-Forwarded-For` cannot change it.
- [ ] Logging in twice from the same browser sends zero emails; a new browser sends exactly one.
- [ ] Gate checks green on gateway and webapp.
