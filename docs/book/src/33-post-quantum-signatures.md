# Post-Quantum Signatures

A signature made with Ed25519, RSA or ECDSA can be forged by whoever holds a
large enough quantum computer. Unlike recorded traffic, a signature only has
to hold at the moment it is checked, so this is not urgent today; it becomes
urgent the day such a computer exists, and by then every verifier must
already know the new keys.

The gateway therefore can sign with two algorithms at once: Ed25519, as
before, and **ML-DSA-65** (FIPS 204). A verifier that requires both stays
safe as long as either holds. This chapter covers the three places where the
gateway deals with signatures:

| Signature | Who signs | What changed |
|---|---|---|
| Tokens of external identity providers | The provider | The gateway accepts whatever algorithm the provider's keys allow, including ML-DSA |
| Downstream profile | The gateway | Optional second signature, `x-mycelium-profile-signature-pq` |
| Instance federation | Each instance | Optional second signature on requests and assertions |

For the encryption of traffic, see
[Post-Quantum Key Exchange in TLS](./32-post-quantum-tls.md).

---

## One switch

```toml
[core.accountLifeCycle]
postQuantumSignatures = "off"   # or "dual"
```

- `off` (default): Ed25519 only. Headers, published keys and federation
  messages are byte for byte what they were before this feature.
- `dual`: one ML-DSA-65 key is derived from each entry of `hmacSecrets`
  (HKDF-SHA256, a label per purpose), published under the same `kid` as the
  Ed25519 key of that version, and used for a second signature over the same
  claims.

There is no key to provision and nothing new to rotate: the keys follow
[HMAC key rotation](./22-hmac-key-rotation.md), and every replica holding the
same secrets derives the same keys. A key that cannot be derived or fails its
self-test refuses the boot.

Cost of `dual`, measured on one core: about 0.1 ms and 4.6 KB of header per
forwarded request (Ed25519 alone: about 0.015 ms and 246 bytes). Whatever
sits between the gateway and a downstream service must accept a header line
of that size.

---

## Downstream profile

In `dual` the gateway sends, next to
[`x-mycelium-profile-signature`](./27-downstream-profile-signature.md):

```
x-mycelium-profile-signature-pq: <compact JWS, alg ML-DSA-65, kid <version>>
```

and the profile JWKS lists two keys per `kid`:

```json
{ "keys": [
  { "kty": "OKP", "crv": "Ed25519", "x": "...", "kid": "3", "use": "sig", "alg": "EdDSA" },
  { "kty": "AKP", "alg": "ML-DSA-65", "pub": "...", "kid": "3", "use": "sig" }
] }
```

Each verifier (the Python, JavaScript and Go SDKs and the Rust
`GatewayProfileData` extractor) decides what it requires:

| `MYC_PROFILE_SIGNATURE_POLICY` | Behaviour |
|---|---|
| `classical` (default) | Ed25519 required. The `-pq` header is never read |
| `dual` | Both required, each valid on its own. A missing second signature is refused with reason `missing_post_quantum_signature` |

Any other value stops the service at start. `dual` on a runtime that cannot
verify ML-DSA-65 is also a start-up error, never a silent fallback:

| SDK | Version | `dual` needs |
|---|---|---|
| Python (`mycelium-http-tools`) | 0.5.0 | `cryptography >= 48.0.0` (pulled by the `signature` extra) |
| JavaScript (`@lepistabioinformatics/mycelium-sdk`) | 3.0.0 | Node >= 24.6 built on OpenSSL >= 3.5 |
| Go (`mycelium-sdk-go`) | v0.2.0 | Go >= 1.25 (required by the module itself) |

### Rollout order

> **Order is mandatory.** SDK releases older than the ones above refuse the
> whole JWKS of a gateway in `dual` mode, and with it every request.

1. Upgrade every downstream service to an SDK release from the table. Leave
   the policy at its default. Nothing else changes.
2. Upgrade the gateway to this release. It still runs `off`.
3. Set `postQuantumSignatures = "dual"` on every gateway replica. Services
   keep verifying Ed25519 and ignore the new header.
4. Set `MYC_PROFILE_SIGNATURE_POLICY=dual` in each service, at its own pace.

Rollback is the same list backwards: policies to `classical` first, then the
gateway to `off`.

### What changed for verifiers (breaking)

- The JWKS is read **tolerantly**. An entry that is not exactly an Ed25519 or
  an ML-DSA-65 public key is skipped; a `kid` listed twice for the same
  algorithm is trusted for neither; the document is refused only when no
  usable key is left. Before, one unexpected entry refused the document.
- The verification functions of the three SDKs and of the Rust crate take the
  headers as one value (profile, signature, optional post-quantum signature)
  instead of two strings. Services that use the framework middleware are not
  affected.

---

## Instance federation

In `dual` an instance lists its ML-DSA-65 keys in the `keys` array of
`/.well-known/mycelium-instance`, signs every peer request a second time
(`x-mycelium-peer-signature-pq`) and adds `assertionPq` beside each assertion.

**Downgrade protection.** Once an instance holds an ML-DSA-65 key for a peer,
every request and assertion of that peer must carry a valid second signature
whose claims equal the first. A peer with Ed25519 keys only is verified as
before.

Operator notes:

- **Apply the migration on every instance before deploying**, including the
  ones that stay `off`:
  `adapters/diesel_postgres/sql/migrations/20261204_01_federation_peer_key_post_quantum.sql`.
  An `off` instance stores the ML-DSA keys of a peer in `dual` mode; without
  the migration that peer's handshake fails. Fresh installs get it from
  `up.sql`.
- An instance of the previous major cannot read the self-description of an
  instance in `dual` mode. Keep `off` until every peer is upgraded;
  `off` ↔ previous major federation keeps working.
- A peer that goes from `dual` back to `off` is refused until the next
  handshake replaces its stored keys.
- A link authorised on a replica of the previous release and completed on a
  new one fails during a rolling deploy; the user starts the link again.
- The signed state of a link redirect stays Ed25519: it lives for minutes and
  would have to be forged within that window.

`myc-cli federation peer list` shows each stored `kid` with its algorithm.

---

## Identity provider tokens

Google, Microsoft Entra, Auth0 and others will change their signing
algorithms on their own schedule. The gateway does not need to be told:

1. The token only names a key (`kid`) and claims an algorithm.
2. The key **published by the provider** decides which algorithms may verify
   it: its type, its curve or parameter set, and its `alg` when declared.
3. The claimed algorithm must be on the gateway's fixed list (RSA PKCS#1 and
   PSS, ECDSA P-256/P-384, EdDSA, ML-DSA-44/65/87), fit that key, and be
   allowed for the provider.

`none` and the symmetric `HS*` family are never accepted, and a token cannot
make an RSA key verify an HMAC or an EC key verify an RSA signature. When a
provider rotates its keys, a token naming an unknown `kid` makes the gateway
fetch the key set again, at most once a minute per provider.

To pin a provider to specific algorithms, for instance to require
post-quantum signatures once it offers them:

```toml
[[auth.external.define]]
issuer = "https://accounts.google.com"
jwksUri = "https://www.googleapis.com/oauth2/v3/certs"
userInfoUrl = "https://www.googleapis.com/oauth2/v3/userinfo"
audience = "your-google-client-id"
allowedAlgorithms = ["ML-DSA-65"]
```

The algorithm that verified a token is recorded on the request span
(`myc.router.token_alg`), and the first token of each algorithm per provider
logs `identity.provider_algorithm_changed`, so a provider's migration is
visible without watching its announcements.

---

## References

- FIPS 204, *Module-Lattice-Based Digital Signature Standard* (ML-DSA)
- RFC 9964, ML-DSA for JOSE and COSE (`kty: AKP`)
- NIST IR 8547, *Transition to Post-Quantum Cryptography Standards*
