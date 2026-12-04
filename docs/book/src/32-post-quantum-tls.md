# Post-Quantum Key Exchange in TLS

Traffic recorded today can be decrypted later by whoever holds a large enough
quantum computer, if its TLS session keys were agreed with a classical key
exchange (X25519, P-256). The defence is a **hybrid** key exchange,
`X25519MLKEM768`: X25519 combined with ML-KEM-768 (FIPS 203), so the session
stays secret unless both are broken.

The gateway negotiates the hybrid group wherever it is one end of the TLS
connection, and falls back to a classical group when the other end does not
offer it. What it cannot do is configure whatever sits in front of it. This
chapter says what is automatic, what you have to check, and how to check it.

> **Scope.** This covers the key exchange only; for signatures see
> [Post-Quantum Signatures](./33-post-quantum-signatures.md). Server certificates stay RSA
> or ECDSA until public certificate authorities issue post-quantum ones.

---

## What the gateway does by itself

| Connection | Behaviour |
|---|---|
| Listener (`[api.tls.define]`) | TLS 1.2 and 1.3. Hybrid group preferred when the client offers it |
| Outbound HTTPS (downstream services, identity providers, webhooks, federation peers) | Hybrid group offered first |
| Telemetry export over gRPC with TLS | Hybrid group offered first |

All of it depends on one thing: the OpenSSL the binary is linked against must
be **3.5.6 or newer**. The official images are built on Debian `trixie`, which
satisfies this. A binary you build yourself links the OpenSSL of the build
host; on Debian `bookworm` or Ubuntu 22.04 that is OpenSSL 3.0, which has no
ML-KEM, and every connection silently stays classical.

At start-up the gateway logs which library it runs with:

```text
event="tls.startup" tls_library="OpenSSL 3.5.10 ..." hybrid_key_exchange_available=true
```

`hybrid_key_exchange_available=false` comes with a warning. Rebuild on a newer
base before relying on anything else in this chapter.

---

## When something else terminates TLS

If an ingress controller, a reverse proxy or a load balancer terminates TLS,
the client's key exchange happens there and the gateway never sees it. The
gateway does not try to enforce it: it cannot observe that handshake, and a
header reporting it would be forgeable.

| In front of the gateway | What to check |
|---|---|
| Traefik | Version 3.5 or newer. The hybrid group is on by default; a custom `curvePreferences` list replaces the defaults, so include `X25519MLKEM768` if you set one |
| NGINX (and NGINX-based ingress controllers) | Built against OpenSSL 3.5 or newer, with `ssl_ecdh_curve` left at `auto` or listing `X25519MLKEM768` first |
| Managed load balancers | Often opt-in per listener or per TLS policy. Check the provider's documentation, then verify with the command below |
| Anything else | Verify with the command below |

The hop between that component and the gateway is a separate connection. If it
crosses a network you do not control, give the gateway its own certificate
(`[api.tls.define]`) so that hop is TLS too.

---

## PostgreSQL

The gateway's PostgreSQL client takes its groups from OpenSSL as well, but
here the **server** decides, and its default is conservative.

- **PostgreSQL 18 or newer** — the default is `ssl_groups = 'X25519:prime256v1'`.
  Set `ssl_groups = 'X25519MLKEM768:X25519:prime256v1'` in `postgresql.conf`.
  The server also needs OpenSSL 3.5 or newer.
- **Earlier versions** use `ssl_ecdh_curve`, which takes a single curve.

---

## Verifying an endpoint

`myc-cli` probes an endpoint from the outside and reports what it negotiates,
whatever terminates TLS there:

```bash
myc-cli tls check-key-exchange https://myc-01.example.com
# myc-01.example.com:443: hybrid post-quantum key exchange (X25519MLKEM768) negotiated over TLSv1.3
```

| Output | Meaning | Exit status |
|---|---|---|
| `hybrid post-quantum key exchange ... negotiated` | A client offering only the hybrid group completed the handshake | 0 |
| `classical key exchange only` | TLS works, but the hybrid group was refused | 1 |
| `TLS handshake failed` | No handshake completes, even with default settings | 1 |
| `unreachable` | No TCP connection | 1 |
| `cannot probe` | The OpenSSL linked into `myc-cli` predates 3.5 | 1 |

The probe does not validate the certificate, so it also works against
endpoints behind a private certificate authority. Run it from a network
position that matches your clients: from inside the cluster it reaches the
gateway, from outside it reaches the proxy.

The same check with OpenSSL 3.5 or newer:

```bash
openssl s_client -connect myc-01.example.com:443 -groups X25519MLKEM768 </dev/null
```

---

## References

- OpenSSL 3.5 release notes (default groups): <https://openssl-library.org/news/openssl-3.5-notes>
- OpenSSL advisory CVE-2026-2673 (fixed in 3.5.6): <https://openssl-library.org/news/vulnerabilities/>
- Traefik 3.5.0 release: <https://github.com/traefik/traefik/releases/tag/v3.5.0>
- NGINX `ssl_ecdh_curve`: <https://nginx.org/en/docs/http/ngx_http_ssl_module.html#ssl_ecdh_curve>
- PostgreSQL `ssl_groups`: <https://www.postgresql.org/docs/18/runtime-config-connection.html>
