#!/usr/bin/env bash
# Imported by the E2E runner. No actions at import time.
#
# Post-quantum (ML-DSA-65) second signature: --post-quantum dual makes the
# gateway sign twice (core.accountLifeCycle.postQuantumSignatures = "dual");
# --signature-policy sets MYC_PROFILE_SIGNATURE_POLICY of the verifying
# consumers (default: dual when the gateway is dual, otherwise unset).

PQ_HEADER="x-mycelium-profile-signature-pq"

# pq_signature_of <capture json>: the captured second signature, "-" if none.
pq_signature_of() {
    "$PYTHON_BIN" -c 'import json,sys; print(json.load(open(sys.argv[1])).get("signaturePq") or "-")' "$1"
}

# A JWS of the same length whose last eight signature characters all differ.
tampered_pq() {
    "$PYTHON_BIN" -c 'import sys; jws = sys.argv[1]; print(jws[:-8] + "".join("B" if c == "A" else "A" for c in jws[-8:]))' "$1"
}

# With "off" the gateway must look exactly as before: Ed25519 keys only and
# no second header.
expect_classical_only_gateway() {
    curl -fsS "http://127.0.0.1:$API_PORT$JWKS_URL_PATH" | "$PYTHON_BIN" -c '
import json, sys
keys = json.load(sys.stdin)["keys"]
assert keys and all(k["kty"] == "OKP" for k in keys), [k["kty"] for k in keys]' \
        || fail "gateway (postQuantumSignatures off) publishes a key that is not Ed25519"
    [ "$PAIR_SIGNATURE_PQ" = "-" ] || fail "gateway (postQuantumSignatures off) sent $PQ_HEADER"
    pass "gateway off: JWKS lists only OKP keys and no $PQ_HEADER is sent"
}

# The JWKS lists one Ed25519 and one ML-DSA-65 key under the same kid.
expect_dual_key_set() {
    curl -fsS "http://127.0.0.1:$API_PORT$JWKS_URL_PATH" | "$PYTHON_BIN" -c '
import json, sys
keys = json.load(sys.stdin)["keys"]
okp = {k["kid"] for k in keys if k["kty"] == "OKP" and k.get("crv") == "Ed25519"}
akp = {k["kid"] for k in keys if k["kty"] == "AKP" and k.get("alg") == "ML-DSA-65" and k.get("pub")}
assert okp and okp == akp, (sorted(okp), sorted(akp))
assert len(keys) == 2 * len(okp), len(keys)' \
        || fail "JWKS does not list an OKP and an AKP/ML-DSA-65 key under each kid"
    pass "gateway dual: JWKS lists OKP/Ed25519 and AKP/ML-DSA-65 under the same kid"
}

# expect_pq_header <service> <value>: present, ML-DSA-65, same kid as the
# classical JWS, and inside the documented size window.
expect_pq_header() {
    local service="$1" pq="$2" classical="$3"
    [ "$pq" != "-" ] || fail "gateway dual did not send $PQ_HEADER to $service"
    [ "${#pq}" -gt 4096 ] && [ "${#pq}" -lt 8192 ] \
        || fail "$PQ_HEADER for $service has ${#pq} bytes (expected 4097..8191)"
    "$PYTHON_BIN" -c '
import base64, json, sys
head = lambda jws: json.loads(base64.urlsafe_b64decode(jws.split(".")[0] + "=="))
pq, classical = head(sys.argv[1]), head(sys.argv[2])
assert pq["alg"] == "ML-DSA-65" and classical["alg"] == "EdDSA", (pq["alg"], classical["alg"])
assert pq["kid"] == classical["kid"], (pq["kid"], classical["kid"])
assert sys.argv[1].split(".")[1] == sys.argv[2].split(".")[1], "claims differ"' "$pq" "$classical" \
        || fail "$PQ_HEADER for $service is not an ML-DSA-65 JWS over the classical claims and kid"
    pass "gateway dual: $PQ_HEADER sent to $service (ML-DSA-65, same kid and claims), ${#pq} bytes"
}

# Every consumer: own gateway-issued triple, then the second signature
# removed, tampered, replaced. Expected status depends on the policy.
expect_post_quantum_enforcement() {
    local without=200 note="ignored under policy classical"
    if [ "$CONSUMER_POLICY" = dual ]; then without=403; note="refused under policy dual"; fi
    local entry name port prefix profile signature pq
    for entry in "FastAPI:$PY_PORT:PQ_py" "Express:$EXPRESS_PORT:PQ_express" \
        "Fastify:$FASTIFY_PORT:PQ_fastify" "Go:$GO_PORT:PQ_go" "Rust:$RUST_PORT:PQ_rust"; do
        IFS=: read -r name port prefix <<<"$entry"
        profile="${prefix}_PAIR_PROFILE"; signature="${prefix}_PAIR_SIGNATURE"; pq="${prefix}_PAIR_SIGNATURE_PQ"
        profile="${!profile}"; signature="${!signature}"; pq="${!pq}"
        expect_direct "$port" 200 "$name: own classical + post-quantum pair -> 200" "$profile" "$signature" "$pq"
        expect_direct "$port" "$without" "$name: valid classical pair without $PQ_HEADER -> $without ($note)" \
            "$profile" "$signature" -
        expect_direct "$port" "$without" "$name: tampered post-quantum signature -> $without ($note)" \
            "$profile" "$signature" "$(tampered_pq "$pq")"
        expect_direct "$port" "$without" "$name: classical JWS replayed as post-quantum signature -> $without ($note)" \
            "$profile" "$signature" "$signature"
        if [ "$name" != FastAPI ]; then
            expect_direct "$port" "$without" "$name: post-quantum signature issued for py-svc -> $without ($note)" \
                "$profile" "$signature" "$PQ_py_PAIR_SIGNATURE_PQ"
        fi
        expect_direct "$port" 403 "$name: tampered profile with both signatures -> 403" "${profile}A" "$signature" "$pq"
        expect_direct "$port" 403 "$name: post-quantum signature alone -> 403" "$profile" - "$pq"
    done
}

# 1b. everything specific to a gateway that signs twice.
run_post_quantum_scenarios() {
    local service
    log "1b. post-quantum second signature (gateway dual, consumer policy $CONSUMER_POLICY)"
    expect_dual_key_set
    for service in py-svc express-svc fastify-svc go-svc rust-svc; do
        capture_pair "$service" "PQ_${service%%-svc}"
        local pq="PQ_${service%%-svc}_PAIR_SIGNATURE_PQ" classical="PQ_${service%%-svc}_PAIR_SIGNATURE"
        expect_pq_header "$service" "${!pq}" "${!classical}"
    done
    for service in py-svc express-svc fastify-svc go-svc rust-svc; do
        expect_gateway_ok "$service" "$service: forged inbound $PQ_HEADER is stripped and re-signed -> 200" \
            -H "$PQ_HEADER: forged.by.client"
        expect_gateway_ok "$service" "$service: forged inbound classical and post-quantum signatures -> 200" \
            -H "x-mycelium-profile-signature: forged.by.client" -H "$PQ_HEADER: forged.by.client"
    done
    expect_post_quantum_enforcement
}
