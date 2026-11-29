# New Device Login Alert — Context (user decisions, 2026-11-29)

## Decisions

| ID | Question | Decision |
|---|---|---|
| D1 | How a device is recognized as "new" | **Cookie + fingerprint.** A long-lived opaque device cookie is the primary identity; a coarse fingerprint (browser family + OS) is a second signal. |
| D2 | Scope of first delivery | **Email + login history.** Record every login and expose it via RPC + a "Recent activity" screen in the webapp. No session revocation (JWTs are stateless). |
| D3 | Ordering | Implemented **after** `staff-totp-enforcement`: both edit the hosted-login pages and `HostedLoginSession`, and that feature makes hosted login the only native login. |

## Reverse proxy / Kubernetes ingress analysis

- Behind an ingress, `peer_addr` is the ingress pod; the real client is in `X-Forwarded-For` /
  `Forwarded`. Today `resolve_client_ip` (router) and `log_served_request` trust those headers
  unconditionally, so any client can spoof its IP.
- Directly exposed, `peer_addr` is the client and forwarded headers must be ignored.
- Both are served by one rule: a `trustedProxies` CIDR list. Walk `X-Forwarded-For` right-to-left,
  skipping hops inside trusted CIDRs, only when `peer_addr` itself is trusted; empty list = use
  `peer_addr` (safe default for direct exposure).
- Device detection does **not** depend on the IP (NAT, mobile, IPv6 rotation make it unstable).
  IP is informational (email + history). This is why the feature works the same in both topologies.

## Refinements confirmed by the user (2026-11-29)

- **D4 — GeoIP is optional and operator-configured** (`[core.loginTracking.geoIp]`). Off by
  default. When enabled, the operator supplies a MaxMind-format `.mmdb` (license is theirs); the
  gateway enriches events with country (+ city if available) and, by default, treats a known device
  appearing from a new country as a new device. New dependency (an mmdb reader) is accepted by the
  user; Design picks the crate and decides on a cargo feature gate.
- The fingerprint is **normalized browser family + OS family**, not the raw UA string (the raw
  string changes on every browser update and would e-mail on every update). Normalized by a small
  hand-written parser — no new crate.

## Facts found during mapping

- No single use-case where all logins converge; tokens are minted with `encode_jwt` in handlers.
  After `staff-totp-enforcement`, the gateway-issued logins are: hosted login (`/code` → `/token`),
  staff bootstrap (now on hosted login) and Telegram (`POST /auth/telegram/login/{tenant_id}`,
  connection string, no `HttpRequest` today).
- Hosted login: the browser is guaranteed present at `/code`; `/token` may be called by a backend
  OAuth client. Device/IP/UA must be captured at `/code` and stored on `HostedLoginSession`
  (SQL-persisted), then the login is recorded when `/token` succeeds. **Design moved this:**
  cookie issued at `GET /authorize`, context captured at `POST /email`, recorded on session
  consumption (`/token` or federation link). Forwarded header is explicit config
  (`trustedProxyHeader`, default XFF); alert dedup only against sent alerts (fingerprint + IP).
- User-Agent is never read anywhere today.
- Notification pattern: `dispatch_notification` + `templates/{en-us,pt-br,es}/email/*.jinja`.
- Durable storage must be implemented in both `diesel_postgres` and `diesel_sqlite`; KV adapters
  are TTL caches, unsuitable. Retention purge pattern: `notification_dispatch_retention`.
- External OIDC users: the gateway validates their token per request and never sees a login event.
