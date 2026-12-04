# Profile signature contract vectors

`vectors.json` is the cross-language contract for `x-mycelium-profile-signature`. It is produced
by the gateway itself — the real `compress_and_encode_profile_to_base64` and
`sign_profile_payload` — in `lib/http_tools/tests/profile_signature_contract.rs`, with a fixed
clock and the RFC 8032 §7.1 test keys 1 and 2 (**TEST ONLY**, public material).

Each vector carries the exact profile header, the signature header, the key versions the
consumer trusts, the verifier clock, the tolerance, an optional expected audience and the expected
outcome (`valid` or a rejection reason). The file also lists the reason precedence every verifier
must follow.

Ed25519 signatures are deterministic, so regenerating produces identical bytes. The Rust test
fails if the committed file drifts from what the code produces.

## Regenerate and distribute

From `modules/mycelium-api-gateway`:

```bash
MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES=1 \
    cargo test -p mycelium-http-tools --test profile_signature_contract --locked
```

Copy the file byte for byte to the SDKs (their test suites compare the SHA-256 with this file
when the monorepo layout is available):

```bash
cp lib/http_tools/test/mock/profile-signature/vectors.json \
    ../mycelium-sdk-py/src/tests/mock/profile-signature/vectors.json
cp lib/http_tools/test/mock/profile-signature/vectors.json \
    ../mycelium-sdk-js/src/testdata/profile-signature/vectors.json
cp lib/http_tools/test/mock/profile-signature/vectors.json \
    ../mycelium-sdk-go/testdata/profile-signature/vectors.json
```

The Rust downstream verifier (`GatewayProfileData`) runs the same corpus in
`lib/http_tools/tests/profile_signature_verifier_contract.rs`.

Never hand-edit the file, and never generate signatures with Python/JS code and present them as
gateway output.

The current corpus has 46 cases: the original 45 plus
`valid_rust_permissions_and_null_status`, covering real Rust `read`/`write`
permission strings, a nil tenant and `verboseStatus: null`.

## JWKS vectors

`jwks-vectors.json` is the cross-language contract for the profile JWKS that the gateway publishes
at `/.well-known/mycelium-profile-jwks.json` and that verifiers read from `MYCELIUM_JWKS_URL`. It
is produced by `lib/http_tools/tests/profile_jwks_contract.rs` from the real publisher
(`PublishedProfileKeys`), with the same TEST ONLY Ed25519 keys as `vectors.json` and ML-DSA-65 keys
derived from a TEST ONLY secret.

It carries:

- `published`: the exact body the gateway serves for keys 1 and 2 (Ed25519 only);
- `publishedDual`: the exact body a gateway with `postQuantumSignatures = "dual"` serves — the same
  two Ed25519 keys plus one ML-DSA-65 key (RFC 9964, `kty: AKP`) per `kid`;
- `vectors`: documents with the keys a verifier must trust from each: `expectedKids` (Ed25519) and
  `expectedPostQuantumKids` (ML-DSA-65). One `kid` names up to two keys, told apart by `alg`. A
  verifier **skips** every entry that is not exactly one of the two key forms (private member,
  other `kty`/`crv`/parameter set, wrong key length, non-canonical `kid`, `use` other than `sig`,
  unknown key type), drops a `kid` listed twice for the same algorithm, and refuses the document
  (`invalid_jwks`) only when it is not a key set or no usable key is left. Before gateway 11 a
  single bad entry refused the whole document; SDKs older than that contract refuse `publishedDual`;
- `cacheControl`: the cache lifetime derived from a `Cache-Control` value (`max-age` clamped to
  60..86400 seconds, 43200 when absent);
- `contract`: path, variables, fetch timeout, body limit and refetch cooldown.

Regenerate with the same variable, then copy it next to `vectors.json` in each SDK:

```bash
MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES=1 \
    cargo test -p mycelium-http-tools --test profile_jwks_contract --locked
```

## Dual signature vectors

`dual-vectors.json` is the cross-language contract for the second signature header,
`x-mycelium-profile-signature-pq` (compact JWS, `alg: ML-DSA-65`, same `{iat, ph, aud}` claims),
and for the verifier policy `MYC_PROFILE_SIGNATURE_POLICY` (`classical`, the default, or `dual`).
It is produced by `lib/http_tools/tests/profile_dual_signature_contract.rs` from the real signers.

Each vector names the policy, the key set the verifier trusts (`keySets`, JWKS documents), the
profile header, both signature headers (`postQuantumSignature` is `null` when the header is absent)
and the expected outcome. `contract.rules` states the precedence: the Ed25519 header is verified
first and its reason wins; under `classical` the post-quantum header is never read.

ML-DSA signing is randomized, so regenerating changes the ML-DSA signatures (never their
validity) and the committed file cannot be compared byte for byte with a fresh run. The Rust test
checks instead that the committed file carries the catalog and that the verifier reports the
expected outcome for every committed case. Regenerate only when the catalog changes, then copy the
file next to `vectors.json` in each SDK:

```bash
MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES=1 \
    cargo test -p mycelium-http-tools --test profile_dual_signature_contract --locked
```
