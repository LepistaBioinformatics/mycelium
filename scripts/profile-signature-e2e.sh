#!/usr/bin/env bash
#
# Downstream profile signature E2E (standalone mode).
#
# Real gateway binary -> real FastAPI / Express / Fastify / Go net/http /
# Rust actix-web consumers built on the LOCAL SDK checkouts (never the
# published packages). Proves, over HTTP:
#
#   1. signing on + verification on: consumers download the gateway key set
#      (GET /.well-known/mycelium-profile-jwks.json, MYCELIUM_JWKS_URL) and
#      the Protected route answers 200 with the caller's real account;
#   2. a forged inbound signature header is stripped and re-signed;
#   3. direct access to a consumer: unsigned / tampered profile -> 403 and the
#      handler never runs; a captured valid pair replayed inside the window
#      -> 200 (documented limitation); replay to another service -> 403
#      (audience is mandatory);
#   4. wrong rollout order (consumers verify, gateway does not sign) -> 403;
#      verifying consumers start without the gateway key set (it is fetched
#      on first use), fail closed meanwhile and pick it up, without a
#      restart, within seconds of the gateway publishing it;
#   5. legacy: nothing configured on either side -> 200; gateway signing with
#      verification off -> 200 and one warning per consumer;
#   6. rotation without touching any consumer: v2 published, then primary,
#      picked up through the unknown-kid refetch; retired v1 pairs -> 403
#      once the consumers refresh their key set;
#   7. the primary HMAC secret cannot be resolved -> gateway refuses to boot,
#      without printing any secret.
#
# The gateway has no signing configuration of its own: it derives one Ed25519
# key (HKDF-SHA256) from every entry of core.accountLifeCycle.hmacSecrets,
# keeps the entry version as the kid and signs with hmacPrimaryVersion.
# Version 0 cannot be a kid, so hmacPrimaryVersion = 0 is the gateway that
# does not sign (and publishes no key set).
#
# Standalone keeps a single HMAC secret as version 1 (whatever the file
# declares), so it always signs with kid 1: the scenarios that need a gateway
# that does not sign, a second key version or the signing boot failure (part
# of 4, 5, 6 and 7) run only in postgres-only and full modes. In standalone
# the consumers' cold start is exercised by starting the gateway late.
#
# Everything binds to 127.0.0.1 and lives in a temp dir; secrets are generated
# per run. Only processes started here are stopped. Tokens are never printed.
#
# Usage:
#   scripts/profile-signature-e2e.sh --api-bin <myc-api standalone binary> \
#       --python <python with SDK-py[fastapi,signature] installed> \
#       --node <node> --sdk-js-dir <built mycelium-sdk-js checkout> \
#       --go-bin <built test/profile-signature-consumers/go_app> \
#       --rust-bin <built test/profile-signature-consumers/rust_app> \
#       [--post-quantum <off|dual>] [--signature-policy <classical|dual>]
#
# --post-quantum dual: the gateway also signs with ML-DSA-65
# (postQuantumSignatures = "dual") and the verifying consumers run with
# MYC_PROFILE_SIGNATURE_POLICY=dual, unless --signature-policy says otherwise
# (see profile-signature-e2e-post-quantum-lib.sh). Default: off, policy unset.

set -euo pipefail
umask 077
MODE=standalone
EVIDENCE_DIR=""
RUN_ID="$(date -u +%Y%m%dt%H%M%S)-$RANDOM"
INFRA_STARTED=0
BENCHMARK=0
POST_QUANTUM=off
CONSUMER_POLICY=""

API_BIN=""
PYTHON_BIN="python"
NODE_BIN="node"
SDK_JS_DIR=""
GO_BIN=""
RUST_BIN=""

while [ $# -gt 0 ]; do
    case "$1" in
        --api-bin) API_BIN="$2"; shift 2 ;;
        --go-bin) GO_BIN="$2"; shift 2 ;;
        --rust-bin) RUST_BIN="$2"; shift 2 ;;
        --python) PYTHON_BIN="$2"; shift 2 ;;
        --node) NODE_BIN="$2"; shift 2 ;;
        --sdk-js-dir) SDK_JS_DIR="$2"; shift 2 ;;
        --mode) MODE="$2"; shift 2 ;;
        --evidence-dir) EVIDENCE_DIR="$2"; shift 2 ;;
        --benchmark) BENCHMARK=1; shift ;;
        --post-quantum) POST_QUANTUM="$2"; shift 2 ;;
        --signature-policy) CONSUMER_POLICY="$2"; shift 2 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CONSUMERS="$REPO_ROOT/test/profile-signature-consumers"

case "$MODE" in standalone|postgres-only|full) ;; *) echo 'invalid mode' >&2; exit 2 ;; esac
case "$POST_QUANTUM" in off|dual) ;; *) echo 'invalid --post-quantum' >&2; exit 2 ;; esac
[ -n "$CONSUMER_POLICY" ] || [ "$POST_QUANTUM" = off ] || CONSUMER_POLICY=dual
case "$CONSUMER_POLICY" in ""|classical|dual) ;; *) echo 'invalid --signature-policy' >&2; exit 2 ;; esac
source "$REPO_ROOT/scripts/profile-signature-e2e-lib.sh"
source "$REPO_ROOT/scripts/profile-signature-e2e-post-quantum-lib.sh"
source "$REPO_ROOT/scripts/hosted-login-lib.sh"
read -r API_PORT PY_PORT EXPRESS_PORT FASTIFY_PORT GO_PORT RUST_PORT < <("$PYTHON_BIN" - <<'PY'
import socket
sockets = [socket.socket() for _ in range(6)]
for sock in sockets: sock.bind(('127.0.0.1', 0))
print(*(sock.getsockname()[1] for sock in sockets))
for sock in sockets: sock.close()
PY
)
EMAIL="psig-e2e@localhost"
export PSIG_RUN_ID="$RUN_ID" PSIG_CONTROL_TOKEN="$(openssl rand -hex 24)"

WORKDIR="$(mktemp -d)"
API_PID=""
PY_PID=""
EXPRESS_PID=""
FASTIFY_PID=""
GO_PID=""
RUST_PID=""
PASSED=0

log() { printf '==> %s\n' "$1"; }

STANDALONE_LIMIT="standalone keeps a single HMAC secret as version 1"

# only_multi_version <group>: true where the gateway honours the whole HMAC
# set (postgres-only, full). In standalone, log the skipped group and why.
only_multi_version() {
    [ "$MODE" = standalone ] || return 0
    log "SKIPPED in standalone ($STANDALONE_LIMIT): $1"
    return 1
}
pass() { PASSED=$((PASSED + 1)); record_result "$1"; printf '  PASS %s\n' "$1"; }
fail() { printf 'FAIL: %s\n' "$1" >&2; exit 1; }

stop_pid() {
    local pid="$1"
    [ -n "$pid" ] || return 0
    local winpid=""
    [ -r "/proc/$pid/winpid" ] && winpid="$(cat "/proc/$pid/winpid")"
    kill "$pid" 2>/dev/null || true
    for _ in $(seq 1 20); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    kill -9 "$pid" 2>/dev/null || true
    [ -n "$winpid" ] && taskkill //F //T //PID "$winpid" >/dev/null 2>&1 || true
    wait "$pid" 2>/dev/null || true
}

stop_consumers() {
    stop_pid "$PY_PID"; stop_pid "$EXPRESS_PID"; stop_pid "$FASTIFY_PID"
    stop_pid "$GO_PID"; stop_pid "$RUST_PID"
    PY_PID=""; EXPRESS_PID=""; FASTIFY_PID=""; GO_PID=""; RUST_PID=""
}

cleanup() {
    local result=$?
    trap - EXIT
    set +e
    if [ -n "$EVIDENCE_DIR" ]; then
        "$PYTHON_BIN" "$CONSUMERS/collect_evidence.py" "$WORKDIR" "$EVIDENCE_DIR" "$MODE" "$RUN_ID" "$result" "$BENCHMARK"
    fi
    stop_pid "$API_PID"
    stop_consumers
    if [ "$INFRA_STARTED" = 1 ]; then
        compose down --volumes --remove-orphans --timeout 5 >"$WORKDIR/cleanup.log" 2>&1 || result=1
    fi
    if [ -n "$EVIDENCE_DIR" ]; then
        "$PYTHON_BIN" "$CONSUMERS/collect_evidence.py" "$WORKDIR" "$EVIDENCE_DIR" "$MODE" "$RUN_ID" "$result" "$BENCHMARK"
    fi
    [ -n "${KEEP_WORKDIR:-}" ] || rm -rf "$WORKDIR"
    exit "$result"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

[ -n "$API_BIN" ] && [ -x "$API_BIN" ] || fail "--api-bin must point to the selected mode myc-api binary"
[ -n "$SDK_JS_DIR" ] && [ -f "$SDK_JS_DIR/dist/express/index.js" ] || fail "--sdk-js-dir must be a built mycelium-sdk-js checkout"
# Node's createRequire (javascript_app.mjs) only accepts absolute paths.
SDK_JS_DIR="$(cd "$SDK_JS_DIR" && pwd)"
[ -n "$GO_BIN" ] && [ -x "$GO_BIN" ] || fail "--go-bin must point to the built Go consumer (go_app)"
[ -n "$RUST_BIN" ] && [ -x "$RUST_BIN" ] || fail "--rust-bin must point to the built Rust consumer (rust_app)"

wait_http() {
    local url="$1" what="$2" log_file="$3"
    for _ in $(seq 1 80); do
        if curl -fsS "$url" >"$WORKDIR/readiness.json" 2>/dev/null; then
            if [ "$what" = gateway ]; then
                kill -0 "$API_PID" 2>/dev/null && return 0
            elif [ "$what" = Mailpit ]; then
                return 0
            elif "$PYTHON_BIN" -c 'import json,sys; assert json.load(open(sys.argv[1]))["runId"] == sys.argv[2]' "$WORKDIR/readiness.json" "$RUN_ID" 2>/dev/null; then
                return 0
            fi
        fi
        sleep 0.25
    done
    fail "$what never became ready (see $log_file)"
}

# Status code of a request; never prints the body.
status_of() { curl -s -o /dev/null -w '%{http_code}' "$@"; }

json_field() { "$PYTHON_BIN" -c 'import json,sys; print(json.load(sys.stdin)[sys.argv[1]])' "$1"; }

handler_calls() { curl -fsS "http://127.0.0.1:$1/stats" | json_field whoami; }

# Explicit env resolvers: standalone would otherwise generate and persist
# these secrets in the OS keyring of the machine running the test.
export MYC_E2E_TOKEN_SECRET="$(openssl rand -hex 32)"
export MYC_E2E_JWT_SECRET="$(openssl rand -hex 32)"

# ? ---------------------------------------------------------------------------
# ? HMAC secrets and the signing keys derived from them (per run, TEST ONLY)
# ? ---------------------------------------------------------------------------

# One distinct secret per HMAC version. Version 0 only backs the gateway
# that does not sign; 1 and 2 are the versions the scenarios rotate.
export MYC_E2E_HMAC_SECRET_0="$(openssl rand -hex 32)"
export MYC_E2E_HMAC_SECRET_1="$(openssl rand -hex 32)"
export MYC_E2E_HMAC_SECRET_2="$(openssl rand -hex 32)"

# The same derivation the gateway runs at boot. The scenarios that verify a
# gateway signature against public-v1.pem prove both sides derive one key.
for version in 1 2; do
    "$PYTHON_BIN" "$CONSUMERS/derive_profile_signing_key.py" "MYC_E2E_HMAC_SECRET_$version" \
        "$WORKDIR/private-v$version.pem" "$WORKDIR/public-v$version.pem" \
        || fail "could not derive the profile signing key of version $version"
done
log "derived temporary key pairs v1 and v2 from the HMAC secrets"

# ? ---------------------------------------------------------------------------
# ? Consumers
# ? ---------------------------------------------------------------------------

JWKS_URL_PATH="/.well-known/mycelium-profile-jwks.json"

# launch_consumers <jwks|empty>: spawn the five consumers. With "jwks", each
# one verifies with the key set the gateway publishes (plain HTTP on
# loopback, so the development switch is set) and its own audience.
launch_consumers() {
    local jwks_env=()
    if [ "$1" = jwks ]; then
        jwks_env=("MYCELIUM_JWKS_URL=http://127.0.0.1:$API_PORT$JWKS_URL_PATH"
            "MYCELIUM_JWKS_ALLOW_INSECURE_HTTP=true")
        [ -z "$CONSUMER_POLICY" ] || jwks_env+=("MYC_PROFILE_SIGNATURE_POLICY=$CONSUMER_POLICY")
    fi

    env "${jwks_env[@]}" MYC_PROFILE_SIGNATURE_AUDIENCE=py-svc ENVIRONMENT=production \
        "$PYTHON_BIN" "$CONSUMERS/python_app.py" "$PY_PORT" >"$WORKDIR/py.log" 2>&1 &
    PY_PID=$!
    env "${jwks_env[@]}" MYC_PROFILE_SIGNATURE_AUDIENCE=express-svc MYC_SDK_JS_DIR="$SDK_JS_DIR" NODE_ENV=production \
        "$NODE_BIN" "$CONSUMERS/javascript_app.mjs" express "$EXPRESS_PORT" >"$WORKDIR/express.log" 2>&1 &
    EXPRESS_PID=$!
    env "${jwks_env[@]}" MYC_PROFILE_SIGNATURE_AUDIENCE=fastify-svc MYC_SDK_JS_DIR="$SDK_JS_DIR" \
        "$NODE_BIN" "$CONSUMERS/javascript_app.mjs" fastify "$FASTIFY_PORT" >"$WORKDIR/fastify.log" 2>&1 &
    FASTIFY_PID=$!
    start_compiled_consumers
}

# start_consumers <jwks|empty>: launch and wait until every consumer serves.
# Never needs the gateway: with "jwks" the key set is fetched on first use.
start_consumers() {
    launch_consumers "$1"
    wait_http "http://127.0.0.1:$PY_PORT/health" "FastAPI consumer" "$WORKDIR/py.log"
    wait_http "http://127.0.0.1:$EXPRESS_PORT/health" "Express consumer" "$WORKDIR/express.log"
    wait_http "http://127.0.0.1:$FASTIFY_PORT/health" "Fastify consumer" "$WORKDIR/fastify.log"
    wait_http "http://127.0.0.1:$GO_PORT/health" "Go consumer" "$WORKDIR/go.log"
    wait_http "http://127.0.0.1:$RUST_PORT/health" "Rust consumer" "$WORKDIR/rust.log"
    CONSUMERS_STARTED="$(date +%s)"
}

# ? ---------------------------------------------------------------------------
# ? Gateway
# ? ---------------------------------------------------------------------------

# write_config <signing_block output; empty = gateway that does not sign>
write_config() {
    local hmac_block="${1:-$(signing_block 0 "0")}"
    [ "$MODE" != standalone ] || [ "$hmac_block" = "$(signing_block 1 "1")" ] \
        || fail "$STANDALONE_LIMIT: this HMAC configuration cannot be expressed in standalone"
    cat >"$WORKDIR/config.toml" <<EOF
vault = "disabled"
[core.accountLifeCycle]
domainName = "Mycelium (profile signature e2e)"
domainUrl = "http://127.0.0.1:$API_PORT"
tokenExpiration = 3600
noreplyName = "Mycelium"
noreplyEmail = "noreply@localhost"
supportName = "Mycelium"
supportEmail = "support@localhost"
locale = "en-us"
tokenSecret = { env = "MYC_E2E_TOKEN_SECRET" }
$([ "$POST_QUANTUM" = off ] || printf 'postQuantumSignatures = "%s"' "$POST_QUANTUM")
$hmac_block

[core.webhook]
acceptInvalidCertificates = true
consumeIntervalInSecs = 30
consumeBatchSize = 25
maxAttempts = 5

[sqlite]
path = "$WORKDIR/data/mycelium.db"

[queue]
emailQueueName = "emails"
consumeIntervalInSecs = 1

[auth.internal.define]
jwtExpiresIn = 43200
jwtSecret = { env = "MYC_E2E_JWT_SECRET" }

[auth.hostedLogin.define]
clients = [
  { clientId = "psig-e2e", redirectUris = ["http://127.0.0.1:$API_PORT/e2e-callback"] },
]

[api]
serviceIp = "127.0.0.1"
servicePort = $API_PORT
serviceWorkers = 1
gatewayTimeout = 60
allowedOrigins = ["http://127.0.0.1:$API_PORT"]
tls = "disabled"

[api.logging]
level = "${PSIG_LOG_LEVEL:-myc_api=info,myc_api::middleware::recovery_profile_from_storage_engines=debug,myc_http_tools=info,myc_notifier=info}"
format = "ansi"
target = "stdout"

[api.services]
EOF
    for service in "py-svc:$PY_PORT" "express-svc:$EXPRESS_PORT" "fastify-svc:$FASTIFY_PORT" \
        "go-svc:$GO_PORT" "rust-svc:$RUST_PORT"; do
        local name="${service%%:*}" port="${service##*:}"
        cat >>"$WORKDIR/config.toml" <<EOF

[[$name]]
host = "127.0.0.1:$port"
protocol = "http"
healthCheckPath = "/health"
openapiPath = "/openapi.json"

[[$name.routes]]
path = "/whoami"
methods = ["GET"]
securityGroup = "protected"

[[$name.routes]]
path = "/capture"
methods = ["GET"]
securityGroup = "protected"

[[$name.routes]]
path = "/public"
methods = ["GET"]
securityGroup = "public"

[[$name.routes]]
path = "/authenticated"
methods = ["GET"]
securityGroup = "authenticated"

[[$name.routes]]
path = "/roles"
methods = ["GET"]
securityGroup = { protectedByRoles = [{ slug = "missing-psig-role", permission = "read" }] }
EOF
    done
    append_infra_config
}

# signing_block <primary> "<versions>": the HMAC settings of
# [core.accountLifeCycle]. The gateway signs profiles with the key derived
# from <primary> and publishes the key of every listed version (0 is never
# signed with nor published).
signing_block() {
    local primary="$1" versions="$2" block
    block="hmacPrimaryVersion = $primary"
    for version in $versions; do
        block="$block

[[core.accountLifeCycle.hmacSecrets]]
version = $version
secret = { env = \"MYC_E2E_HMAC_SECRET_$version\" }"
    done
    printf '%s' "$block"
}

start_gateway() {
    "$PYTHON_BIN" -c 'import socket,sys; s=socket.socket(); s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); s.bind(("127.0.0.1",int(sys.argv[1]))); s.close()' "$API_PORT"
    SETTINGS_PATH="$WORKDIR/config.toml" "$API_BIN" >>"$WORKDIR/api.log" 2>&1 &
    API_PID=$!
    wait_http "http://127.0.0.1:$API_PORT/health" "gateway" "$WORKDIR/api.log"
}

restart_gateway() {
    stop_pid "$API_PID"; API_PID=""
    write_config "$1"
    start_gateway
}

# ? ---------------------------------------------------------------------------
# ? Identity: hosted login -> JWT -> account -> profile
# ? ---------------------------------------------------------------------------

# Standalone: the stub transport prints each email to api.log (the sign-in
# code is in the subject). Full/postgres-only: the private Mailpit API.
login_code_reader() {
    case "$1:$MODE" in
        mark:standalone) wc -c <"$WORKDIR/api.log" ;;
        read:standalone) "$PYTHON_BIN" "$CONSUMERS/extract_login_code.py" "$WORKDIR/api.log" --to "$2" --offset "$3" ;;
        mark:*) "$PYTHON_BIN" "$CONSUMERS/read_test_mail.py" --latest-id ;;
        read:*) "$PYTHON_BIN" "$CONSUMERS/read_test_mail.py" "$2" "$3" ;;
    esac
}

authenticate() {
    local base="http://127.0.0.1:$API_PORT/_adm/beginners"
    JWT="$(hosted_login_jwt "http://127.0.0.1:$API_PORT" "$EMAIL" psig-e2e \
        "http://127.0.0.1:$API_PORT/e2e-callback" login_code_reader)" || fail "hosted login failed"
    [ -n "$JWT" ] || fail "no JWT issued"

    local created
    created="$(status_of -X POST "$base/accounts" -H "Authorization: Bearer $JWT" \
        -H 'Content-Type: application/json' -d '{"name":"Profile Signature E2E"}')"
    case "$created" in 200|201) ;; *) fail "account creation returned $created" ;; esac

    ACC_ID="$(curl -fsS "$base/profile" -H "Authorization: Bearer $JWT" | json_field accId)"
    [ -n "$ACC_ID" ] || fail "profile has no accId after account creation"
}

whoami_via_gateway() {
    curl -s -o "$WORKDIR/body.json" -w '%{http_code}' \
        -H "Authorization: Bearer $JWT" "$@" "http://127.0.0.1:$API_PORT/$SERVICE/whoami"
}

expect_gateway_ok() {
    local started="$(date +%s%N)"
    local service="$1" label="$2" status
    SERVICE="$service"; shift 2
    status="$(whoami_via_gateway "$@")"
    [ "$status" = "200" ] || fail "$label: expected 200, got $status"
    [ "$(json_field accId <"$WORKDIR/body.json")" = "$ACC_ID" ] || fail "$label: wrong account"
    SCENARIO_STARTED="$started" OBSERVED_STATUS="$status" EXPECTED_STATUS=200 pass "$label"
}

expect_gateway_status() {
    local started="$(date +%s%N)"
    local service="$1" expected="$2" label="$3" port="$4" before after status
    SERVICE="$service"
    before="$(handler_calls "$port")"
    status="$(whoami_via_gateway)"
    after="$(handler_calls "$port")"
    [ "$status" = "$expected" ] || fail "$label: expected $expected, got $status"
    [ "$expected" = "200" ] || [ "$before" = "$after" ] || fail "$label: handler ran on rejection"
    SCENARIO_STARTED="$started" OBSERVED_STATUS="$status" EXPECTED_STATUS="$expected" HANDLER_BEFORE="$before" HANDLER_AFTER="$after" pass "$label"
}

# expect_direct <port> <expected status> <label> <profile|-> <signature|-> [<post-quantum signature|->]
expect_direct() {
    local started="$(date +%s%N)"
    local port="$1" expected="$2" label="$3" profile="$4" signature="$5" pq="${6:--}" args=() before after status
    [ "$profile" = "-" ] || args+=(-H "x-mycelium-profile: $profile")
    [ "$signature" = "-" ] || args+=(-H "x-mycelium-profile-signature: $signature")
    [ "$pq" = "-" ] || args+=(-H "$PQ_HEADER: $pq")
    before="$(handler_calls "$port")"
    status="$(status_of "${args[@]}" "http://127.0.0.1:$port/whoami")"
    after="$(handler_calls "$port")"
    [ "$status" = "$expected" ] || fail "$label: expected $expected, got $status"
    [ "$expected" = "200" ] || [ "$before" = "$after" ] || fail "$label: handler ran on rejection"
    SCENARIO_STARTED="$started" OBSERVED_STATUS="$status" EXPECTED_STATUS="$expected" HANDLER_BEFORE="$before" HANDLER_AFTER="$after" pass "$label"
}

# ? ---------------------------------------------------------------------------
# ? Scenarios
# ? ---------------------------------------------------------------------------

log "isolated run $RUN_ID ($MODE), gateway postQuantumSignatures $POST_QUANTUM, consumer policy ${CONSUMER_POLICY:-unset (classical)}"
start_infra
# Cold start: verifying consumers come up before the gateway exists (the key
# set is fetched on first use), then the gateway boots and reads their
# OpenAPI documents. Neither side waits for the other.
start_consumers jwks
pass "verifying consumers start before the gateway exists"
write_config "$(signing_block 1 "1")"
start_gateway
authenticate
log "authenticated synthetic user with a real account"

if [ "$BENCHMARK" = 1 ]; then
    source "$REPO_ROOT/scripts/profile-signature-benchmark-lib.sh"
    export PSIG_LOG_LEVEL='myc_api=error,myc_http_tools=error,myc_notifier=error'
    run_benchmark_matrix
    exit 0
fi

log "1. gateway signs (v1), consumers verify (v1)"
expect_gateway_ok py-svc "FastAPI via gateway -> 200 with the caller's account"
expect_gateway_ok express-svc "Express via gateway (audience express-svc) -> 200"
expect_gateway_ok fastify-svc "Fastify via gateway -> 200"
expect_gateway_ok go-svc "Go net/http via gateway (audience go-svc) -> 200"
expect_gateway_ok rust-svc "Rust actix-web via gateway (audience rust-svc) -> 200"
expect_gateway_ok py-svc "forged inbound signature is stripped and re-signed -> 200" \
    -H "x-mycelium-profile-signature: forged.by.client"
expect_gateway_ok go-svc "Go: forged inbound signature is stripped and re-signed -> 200" \
    -H "x-mycelium-profile-signature: forged.by.client"
expect_gateway_ok rust-svc "Rust: forged inbound signature is stripped and re-signed -> 200" \
    -H "x-mycelium-profile-signature: forged.by.client"

SERVICE=py-svc
curl -fsS -H "Authorization: Bearer $JWT" -H "x-psig-control: $PSIG_CONTROL_TOKEN" "http://127.0.0.1:$API_PORT/py-svc/capture" >"$WORKDIR/pair.json"
PAIR_PROFILE="$(json_field profile <"$WORKDIR/pair.json")"
PAIR_SIGNATURE="$(json_field signature <"$WORKDIR/pair.json")"
PAIR_SIGNATURE_PQ="$(pq_signature_of "$WORKDIR/pair.json")"
[ -n "$PAIR_SIGNATURE" ] && [ "$PAIR_SIGNATURE" != "None" ] || fail "gateway did not send a signature"
pass "gateway-issued pair captured (aud=py-svc), signature ${#PAIR_SIGNATURE} bytes"
capture_pair go-svc GO
capture_pair rust-svc RUST

if [ "$POST_QUANTUM" = dual ]; then run_post_quantum_scenarios; else expect_classical_only_gateway; fi

if [ "$CONSUMER_POLICY" = dual ]; then
    log "SKIPPED under consumer policy dual (extended_scenarios.py signs its own JWS with the derived Ed25519 key only: every direct case would be refused for the missing second signature and prove nothing): extended scenarios"
else
    JWT="$JWT" ACC_ID="$ACC_ID" API_PORT="$API_PORT" PY_PORT="$PY_PORT" EXPRESS_PORT="$EXPRESS_PORT" FASTIFY_PORT="$FASTIFY_PORT" \
        GO_PORT="$GO_PORT" RUST_PORT="$RUST_PORT" \
        "$PYTHON_BIN" "$CONSUMERS/extended_scenarios.py" "$WORKDIR" "$MODE"
fi

log "2. direct access to consumers (bypassing the gateway)"
expect_direct "$PY_PORT" 403 "FastAPI: forged unsigned profile -> 403" "$PAIR_PROFILE" -
expect_direct "$PY_PORT" 403 "FastAPI: tampered profile with valid signature -> 403" "${PAIR_PROFILE}A" "$PAIR_SIGNATURE" "$PAIR_SIGNATURE_PQ"
expect_direct "$PY_PORT" 200 "FastAPI: replay of a valid pair inside the window -> 200 (documented limit)" "$PAIR_PROFILE" "$PAIR_SIGNATURE" "$PAIR_SIGNATURE_PQ"
expect_direct "$EXPRESS_PORT" 403 "Express: pair signed for py-svc rejected by audience -> 403" "$PAIR_PROFILE" "$PAIR_SIGNATURE" "$PAIR_SIGNATURE_PQ"
expect_direct "$EXPRESS_PORT" 403 "Express: forged unsigned profile -> 403" "$PAIR_PROFILE" -
expect_direct "$FASTIFY_PORT" 403 "Fastify: tampered profile -> 403" "${PAIR_PROFILE}A" "$PAIR_SIGNATURE" "$PAIR_SIGNATURE_PQ"
expect_direct "$FASTIFY_PORT" 403 "Fastify: pair signed for py-svc rejected by audience -> 403" "$PAIR_PROFILE" "$PAIR_SIGNATURE" "$PAIR_SIGNATURE_PQ"
expect_compiled_direct Go "$GO_PORT" "$GO_PAIR_PROFILE" "$GO_PAIR_SIGNATURE" "$GO_PAIR_SIGNATURE_PQ"
expect_compiled_direct Rust "$RUST_PORT" "$RUST_PAIR_PROFILE" "$RUST_PAIR_SIGNATURE" "$RUST_PAIR_SIGNATURE_PQ"

if only_multi_version "3. wrong rollout order: consumers verify, gateway does not sign"; then
    log "3. wrong rollout order: consumers verify, gateway does not sign"
    restart_gateway ""
    expect_gateway_status py-svc 403 "FastAPI rejects unsigned gateway traffic" "$PY_PORT"
    expect_gateway_status express-svc 403 "Express rejects unsigned gateway traffic" "$EXPRESS_PORT"
    expect_gateway_status fastify-svc 403 "Fastify rejects unsigned gateway traffic" "$FASTIFY_PORT"
    expect_gateway_status go-svc 403 "Go rejects unsigned gateway traffic" "$GO_PORT"
    expect_gateway_status rust-svc 403 "Rust rejects unsigned gateway traffic" "$RUST_PORT"
fi

log "3a. consumers start without the gateway key set, fail closed, then recover"
stop_consumers
if [ "$MODE" = standalone ]; then
    # No gateway that does not sign here: the key set is unavailable because
    # the gateway is down, and appears when it boots (same signing settings).
    stop_pid "$API_PID"; API_PID=""
    expect_consumers_start_without_keys
    start_gateway
else
    expect_consumers_start_without_keys
    restart_gateway "$(signing_block 1 "1")"
fi
expect_consumers_recover_key_set

if only_multi_version "4. legacy: no signing, no verification"; then
    restart_gateway ""
    stop_consumers
    log "4. legacy: no signing, no verification"
    start_consumers ""
    expect_gateway_ok py-svc "FastAPI legacy path -> 200"
    expect_gateway_ok express-svc "Express legacy path -> 200"
    expect_gateway_ok fastify-svc "Fastify legacy path -> 200"
    expect_gateway_ok go-svc "Go legacy path -> 200"
    expect_gateway_ok rust-svc "Rust legacy path -> 200"
    restart_gateway "$(signing_block 1 "1")"
else
    stop_consumers
    start_consumers ""
fi

log "4a. gateway signs, verification off: accepted, one warning per consumer"
for service in py-svc express-svc fastify-svc go-svc rust-svc; do
    expect_gateway_ok "$service" "$service unverified signed profile -> 200 (legacy)"
    expect_gateway_ok "$service" "$service second unverified signed profile -> 200"
done
expect_single_unverified_warning

if only_multi_version "5. rotation without touching the consumers (v2 published, primary switched, v1 retired)"; then
    log "5. rotation without touching the consumers"
    stop_consumers
    start_consumers jwks
    remember_consumer_pids
    for service in py-svc express-svc fastify-svc go-svc rust-svc; do
        expect_gateway_ok "$service" "$service verifies kid 1 from the downloaded key set -> 200"
    done

    log "5a. gateway publishes v2 while still signing with v1"
    restart_gateway "$(signing_block 1 "1 2")"
    expect_published_kids "1 2"
    expect_gateway_ok py-svc "FastAPI still verifies kid 1 -> 200"
    wait_refetch_cooldown
    for service in py-svc express-svc fastify-svc go-svc rust-svc; do
        capture_pair "$service" "V1_${service%%-svc}"
    done

    log "5b. primary switched to v2: consumers fetch it on the unknown kid"
    restart_gateway "$(signing_block 2 "1 2")"
    expect_gateway_ok py-svc "FastAPI accepts kid 2 without restart -> 200"
    expect_gateway_ok express-svc "Express accepts kid 2 without restart -> 200"
    expect_gateway_ok fastify-svc "Fastify accepts kid 2 without restart -> 200"
    expect_gateway_ok go-svc "Go accepts kid 2 without restart -> 200"
    expect_gateway_ok rust-svc "Rust accepts kid 2 without restart -> 200"
    expect_consumers_not_restarted rotation

    log "5c. v1 retired at the gateway"
    restart_gateway "$(signing_block 2 "2")"
    expect_published_kids "2"
    expect_gateway_ok py-svc "FastAPI keeps verifying kid 2 -> 200"
    # A restart stands in for the cache expiry (12 h).
    stop_consumers
    start_consumers jwks
    expect_direct "$PY_PORT" 403 "FastAPI refuses a retired v1 pair" "$V1_py_PAIR_PROFILE" "$V1_py_PAIR_SIGNATURE"
    expect_direct "$EXPRESS_PORT" 403 "Express refuses a retired v1 pair" "$V1_express_PAIR_PROFILE" "$V1_express_PAIR_SIGNATURE"
    expect_direct "$FASTIFY_PORT" 403 "Fastify refuses a retired v1 pair" "$V1_fastify_PAIR_PROFILE" "$V1_fastify_PAIR_SIGNATURE"
    expect_direct "$GO_PORT" 403 "Go refuses a retired v1 pair" "$V1_go_PAIR_PROFILE" "$V1_go_PAIR_SIGNATURE"
    expect_direct "$RUST_PORT" 403 "Rust refuses a retired v1 pair" "$V1_rust_PAIR_PROFILE" "$V1_rust_PAIR_SIGNATURE"
    for service in py-svc express-svc fastify-svc go-svc rust-svc; do
        expect_gateway_ok "$service" "$service verifies kid 2 after retiring v1 -> 200"
    done
fi

if only_multi_version "6. unresolvable primary HMAC secret aborts the boot with the sanitized signing error"; then
    log "6. unresolvable primary HMAC secret aborts the boot"
    stop_pid "$API_PID"; API_PID=""
    write_config "$(signing_block 1 "1 2")"
    : >"$WORKDIR/boot-fail.log"
    set +e
    env -u MYC_E2E_HMAC_SECRET_1 SETTINGS_PATH="$WORKDIR/config.toml" "$API_BIN" >"$WORKDIR/boot-fail.log" 2>&1 &
    BOOT_PID=$!
    for _ in $(seq 1 240); do
        kill -0 "$BOOT_PID" 2>/dev/null || break
        sleep 0.25
    done
    if kill -0 "$BOOT_PID" 2>/dev/null; then
        stop_pid "$BOOT_PID"
        fail "gateway kept running without its primary HMAC secret"
    fi
    wait "$BOOT_PID"
    BOOT_STATUS=$?
    set -e
    [ "$BOOT_STATUS" -ne 0 ] || fail "gateway did not refuse to boot (status $BOOT_STATUS)"
    grep -q "profile_signing_key_invalid: version 1, step resolution_failed" "$WORKDIR/boot-fail.log" \
        || fail "boot failure does not name the key version and the failing step"
    # The other secrets were resolvable in that boot: none may reach the log.
    for secret in "$MYC_E2E_HMAC_SECRET_2" "$MYC_E2E_TOKEN_SECRET" "$MYC_E2E_JWT_SECRET"; do
        ! grep -qF -- "$secret" "$WORKDIR/boot-fail.log" || fail "boot failure leaked a configured secret"
    done
    curl -fsS "http://127.0.0.1:$API_PORT/health" >/dev/null 2>&1 && fail "gateway is serving after a failed boot"
    pass "boot refused (exit $BOOT_STATUS), sanitized error, nothing listening"
fi

echo
echo "ALL $PASSED CHECKS PASSED ($MODE)"
