# Login Tracking and New-Device Alerts

Mycelium records every successful login it issues and emails the user when a login comes from
a device it has not seen for that user before. Users can review their own recent sign-ins over
JSON-RPC or REST.

This covers the logins the gateway issues itself: the hosted login (see
[Authentication Flows](./11-authentication-flows.md#hosted-login-email-code)), federation
account linking and Telegram login. Users of external OAuth2 providers sign in at the
provider, so the gateway never sees those logins.

---

## How detection works

### The device cookie

`GET /_adm/hosted-login/authorize` sets a `myc_device` cookie when the browser does not
already have a valid one. Its value is a random opaque id. The cookie is:

- `HttpOnly` and `SameSite=Lax`, scoped to the hosted-login path;
- always `Secure`, like the hosted-login session cookie (browsers still send it to
  `http://localhost`, but not to plain `http://` on any other host);
- kept for `deviceCookieLifetimeDays` (default 400) through `Max-Age`.

The database stores only the SHA-256 digest of the cookie value, so a leaked database does not
let anyone present themselves as a known device. A missing or malformed cookie is replaced by
a new one.

### When the login is recorded

1. `POST /_adm/hosted-login/email` captures the client context into the hosted-login session:
   the device cookie digest, the client IP (see [Client IP behind a proxy](#client-ip-behind-a-proxy))
   and the `User-Agent`.
2. The login is recorded when the session is consumed: at `POST /_adm/hosted-login/token`, or
   when a federation link accepts it. That is the only point where the login has actually
   succeeded. The context comes from the email step because `/token` may be called by a
   backend OAuth client, whose IP is not the user's.
3. Telegram login has no browser and no cookie. Its context comes from the login request
   itself and is recorded for the owner user of the personal account.

### What makes a device "new"

The fingerprint is the normalized **browser family + OS family** (for example `Firefox` on
`Linux`), never the raw `User-Agent`, which changes on every browser update.

- With a device cookie: the device is known when the cookie digest is on record for the user
  **and** the fingerprint matches.
- Without a cookie (Telegram): the device is known when the same fingerprint was seen for the
  user on the same channel.
- With GeoIP and `alertOnCountryChange` enabled, a known device that signs in from a different
  country than last time counts as new.

Device detection does not depend on the IP address: NAT, mobile networks and IPv6 address
rotation make it unstable. The IP and location are only shown in the email and in the
activity list.

### When the email is sent

A login from a new device sends the `new-device-login` email (English, Portuguese and Spanish
templates) with the time, IP, browser, OS, channel and, when GeoIP is on, the approximate
location. No email is sent when:

- this is the user's first recorded login (it becomes the baseline);
- `notifyNewDevice = false`;
- an alert was already **sent** for the same fingerprint and IP within
  `newDeviceAlertDedupMinutes` (default 60; `0` disables deduplication). Only sent alerts
  count: a silent first login or a login from a different IP never suppresses an alert. A
  login without a known IP is never deduplicated.

On an account with several addresses (see
[Account Email Addresses](./35-account-email-addresses.md)), known devices are the account's
and the alert goes to the principal address, naming the address that signed in when it is
another one.

The alert is decided before the device is marked as known, so a storage error afterwards
cannot swallow it. If the deduplication query fails, the alert is sent anyway. Recording and
notification errors are logged and never fail the login.

---

## Client IP behind a proxy

The IP shown to users comes from `[api] trustedProxies` and `[api] trustedProxyHeader`:

- `trustedProxies` empty (the default): the TCP peer address is the client IP and forwarded
  headers are ignored.
- Peer address not in `trustedProxies`: the peer address is the client IP, whatever headers the
  request carries.
- Peer address in `trustedProxies`: the gateway reads **only** the header named by
  `trustedProxyHeader` (`"x-forwarded-for"`, the default, or `"forwarded"` for RFC 7239
  `for=`), walks its hops right to left, skips the trusted ones and returns the first untrusted
  hop. If every hop is trusted, the left-most one wins.

Only the configured header is read. Picking whichever header happens to be present would let a
client inject a `Forwarded` header that most ingresses pass through untouched. Entries are CIDRs
or bare addresses (`10.0.0.5` is read as `/32`, an IPv6 address as `/128`); an invalid entry
stops the gateway at startup.

This setting only feeds login tracking. The `X-Forwarded-For` header the router sends to
downstream services is unchanged.

### Direct exposure

When clients connect straight to the gateway (no reverse proxy), leave `trustedProxies` empty:

```toml
[api]
# trustedProxies = []    # default: the peer address is the client IP
```

### Kubernetes with ingress-nginx

ingress-nginx appends the address it received the connection from to `X-Forwarded-For`, so
the defaults for the header fit. Trust only the ingress controller pods:

```toml
[api]
trustedProxies = ["10.244.3.17", "10.244.5.22"]   # ingress controller pod IPs
trustedProxyHeader = "x-forwarded-for"
```

Pod IPs change when the pods are rescheduled, so such a list has to be kept up to date. When
the ingress pods run in a dedicated node pool or subnet, trusting that stable range is easier:

```toml
[api]
trustedProxies = ["10.244.8.0/24"]
```

Do **not** trust the whole pod CIDR (for example `10.244.0.0/16`): every pod in that range
could then reach the gateway Service directly and forge `X-Forwarded-For`.

For a proxy that writes RFC 7239 headers instead (for example Envoy configured to emit
`Forwarded`), set `trustedProxyHeader = "forwarded"`.

### Keeping the client IP up to the ingress

With a `LoadBalancer` or `NodePort` Service in front of the ingress controller and the default
`externalTrafficPolicy: Cluster`, kube-proxy SNATs the connection: the ingress sees a node IP,
puts it in `X-Forwarded-For`, and the real client IP is lost before it reaches the gateway.
Either:

- set `externalTrafficPolicy: Local` on the ingress controller Service (traffic is only sent to
  nodes that run an ingress pod, and the source address is kept):

  ```yaml
  apiVersion: v1
  kind: Service
  metadata:
    name: ingress-nginx-controller
    namespace: ingress-nginx
  spec:
    type: LoadBalancer
    externalTrafficPolicy: Local
  ```

- or enable PROXY protocol between the load balancer and the ingress (on the cloud load
  balancer, usually through a Service annotation, and in ingress-nginx):

  ```yaml
  apiVersion: v1
  kind: ConfigMap
  metadata:
    name: ingress-nginx-controller
    namespace: ingress-nginx
  data:
    use-proxy-protocol: "true"
  ```

  Enable both sides together: ingress-nginx rejects plain connections once
  `use-proxy-protocol` is on.

If the client IP is lost, logins are still recorded and new devices are still detected; only
the IP and location shown are wrong.

---

## GeoIP (optional)

With `[core.loginTracking.geoIp]` set, the gateway looks up the country (and the city, with a
City database) of each login IP in a MaxMind-format `.mmdb` file. Private and loopback
addresses are never looked up. The gateway makes no network calls for this.

1. Create a MaxMind account, generate a license key and download **GeoLite2-Country** or
   **GeoLite2-City** (`.mmdb`). The database license is between you and MaxMind; the gateway
   does not ship one.
2. Make the file available to the gateway:

   - Docker:

     ```bash
     docker run -v /srv/geoip/GeoLite2-City.mmdb:/data/GeoLite2-City.mmdb:ro ...
     ```

   - Kubernetes: the databases are several MB (Country) to tens of MB (City), above the
     1 MiB limit of a `Secret` or `ConfigMap`. Keep the MaxMind account ID and license key in
     a `Secret`, and put the `.mmdb` in a volume: a `PersistentVolumeClaim` refreshed by a
     `CronJob`, or an `emptyDir` filled at pod start by an init container running MaxMind's
     `geoipupdate` image. Mount it read-only in the gateway:

     ```yaml
     volumes:
       - name: geoip
         emptyDir: {}
     initContainers:
       - name: geoipupdate
         image: ghcr.io/maxmind/geoipupdate:v7.1.0
         env:
           - name: GEOIPUPDATE_EDITION_IDS
             value: GeoLite2-City
           - name: GEOIPUPDATE_ACCOUNT_ID
             valueFrom:
               secretKeyRef: { name: maxmind, key: account-id }
           - name: GEOIPUPDATE_LICENSE_KEY
             valueFrom:
               secretKeyRef: { name: maxmind, key: license-key }
           - name: GEOIPUPDATE_DB_DIR
             value: /data
         volumeMounts:
           - name: geoip
             mountPath: /data
     containers:
       - name: mycelium
         volumeMounts:
           - name: geoip
             mountPath: /data
             readOnly: true
     ```

3. Point the config at it:

   ```toml
   [core.loginTracking.geoIp]
   databasePath = "/data/GeoLite2-City.mmdb"
   alertOnCountryChange = true
   ```

The file is read once at startup. A missing or unreadable file stops the gateway at boot.
Restart the gateway to load an updated database.

---

## Retention

Login events older than `eventRetentionDays` (default 180) and devices not seen for
`deviceCookieLifetimeDays` (default 400) are deleted. The background dispatcher runs the
purge at most once an hour.

---

## Privacy

Per user, the gateway stores:

- **Known devices**: the device cookie digest (or none, for Telegram), the fingerprint
  (browser and OS family), the channel, first and last seen times and the last country.
- **Login events**: time, channel, device cookie digest, fingerprint, IP, `User-Agent`
  (truncated to 512 bytes), country and city when GeoIP is on, whether the device was new and
  whether an alert was sent.

Both are deleted with the user and by the retention purge. The activity list returned to users
leaves out the device digest, the raw `User-Agent` and the alert flag.

---

## Recent activity

Users list their own logins, newest first. There is no user parameter: the list always belongs
to the authenticated user.

- JSON-RPC: `beginners.loginActivity.list` with `page?` (default 1) and `pageSize?`
  (default 10, at most 100). See [JSON-RPC Interface](./14-json-rpc.md#beginners--self-service--user-operations).
- REST: `GET /_adm/beginners/users/login-activity?page=1&pageSize=10` (`204` when the page is
  empty).

Each entry:

```json
{
  "createdAt": "2026-11-29T18:42:07Z",
  "channel": "hostedLogin",
  "browser": "firefox",
  "os": "linux",
  "ip": "203.0.113.24",
  "location": { "countryCode": "BR", "city": "Campinas" },
  "isNewDevice": true
}
```

`channel` is `hostedLogin`, `federationLink` or `telegram`; `ip` and `location` may be `null`.
`email` is the address used to sign in; it is absent for logins recorded before the gateway
stored it. The list covers every address of the account.

---

## Known limitations

- Right after this feature is deployed, every user has zero known devices. The next login,
  whoever makes it, becomes the silent baseline and sends no email.
- Logins without the cookie (private/incognito windows, cleared cookies, another browser
  profile) appear as new devices.
- Logins from sessions started before the upgrade (in flight at deploy time) are not recorded.
- Login tracking does not revoke sessions: JWTs are stateless and stay valid until they expire.
