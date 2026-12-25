#!/usr/bin/env bash
# End-to-end checks of `jsonRpc` routes against a running gateway and the test
# service: anonymous callers, a signed-in user, an access key, and (with a
# shared store) two instances and an older gateway on the same database.
#
# Build first, in the mode under test:
#   cargo build -p mycelium-api-test-svc
#   cargo build -p mycelium-api --no-default-features \
#       --features standalone,rate-limit
# Then run `test/json_rpc_e2e/run.sh`.
#
# MYC_E2E_MODE picks the build under test: standalone (default), postgres-only
# or full. Standalone needs nothing else. The others need DATABASE_URL pointing
# to a database with `adapters/diesel_postgres/sql/up.sql` applied, `psql`, and
# for full also MYC_E2E_REDIS_HOST, MYC_E2E_REDIS_PORT and
# MYC_E2E_REDIS_PASSWORD. No secret is written here: what the environment does
# not give is drawn at random for the run.
#
# Variables: MYC_API_BIN, MYC_TEST_SVC_BIN, MYC_E2E_OLD_API_BIN (a gateway of
# the previous version, for the shared database check),
# MYC_E2E_GATEWAY_PORT (8080; the three ports above it are used too),
# MYC_E2E_SVC_PORT (8787).

set -Eeuo pipefail
# A command that fails stops the run: say so, rather than end without a count.
trap 'echo "FAIL aborted at ${BASH_SOURCE[0]}:$LINENO" >&2' ERR

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
API_BIN="${MYC_API_BIN:-$ROOT/target/debug/myc-api}"
SVC_BIN="${MYC_TEST_SVC_BIN:-$ROOT/target/debug/myc-api-test-svc}"
GATEWAY_PORT="${MYC_E2E_GATEWAY_PORT:-8080}"
SVC_PORT="${MYC_E2E_SVC_PORT:-8787}"
HERE="$ROOT/test/json_rpc_e2e"
CHAPTER="$ROOT/docs/book/src/36-json-rpc-routes.md"
WORK="$(mktemp -d)"
FAILURES=0
PIDS=()
# The binaries read files by paths relative to the repository.
API_BIN="$(realpath "$API_BIN")"
SVC_BIN="$(realpath "$SVC_BIN")"
[[ -z "${MYC_E2E_OLD_API_BIN:-}" ]] ||
    MYC_E2E_OLD_API_BIN="$(realpath "$MYC_E2E_OLD_API_BIN")"
cd "$ROOT"

cleanup() {
    for pid in "${PIDS[@]}"; do kill "$pid" 2>/dev/null || true; done
    rm -rf "$WORK"
}
trap cleanup EXIT

MODE="${MYC_E2E_MODE:-standalone}"
# shellcheck source=mode_config.sh
source "$HERE/mode_config.sh"

# The route of the book chapter, copied from the file itself.
documented_route() {
    awk '/^```toml/ {inside=1; next} /^```/ {if (inside) exit} inside' \
        "$CHAPTER"
}

# $1: file to write; $2: route block
write_config() {
    {
        base_config
        cat <<TOML
[api.services]

[[service-01]]
host = "127.0.0.1:$SVC_PORT"
protocol = "http"
healthCheckPath = "/health"

$2

[[service-down]]
host = "127.0.0.1:9"
protocol = "http"
healthCheckPath = "/health"

[[service-down.path]]
group = "public"
path = "/rpc"
methods = ["POST"]
jsonRpc = { methods = [{ method = "system.ping" }] }

$(signed_in_routes)
TOML
    } >"$1"
}

start_gateway() {
    env -u DBUS_SESSION_BUS_ADDRESS SETTINGS_PATH="$1" "$API_BIN" \
        >"$WORK/gateway.log" 2>&1 &
    PIDS+=("$!")
}

wait_for() {
    for _ in $(seq 1 100); do
        curl -s -o /dev/null "$1" && return 0
        sleep 0.2
    done
    echo "nothing answered at $1" >&2
    tail -30 "$WORK/gateway.log" >&2 || true
    exit 1
}

report() {
    if [[ "$2" == "$3" ]]; then
        echo "ok   $1"
    else
        echo "FAIL $1: expected $3, got $2"
        FAILURES=$((FAILURES + 1))
    fi
}

# $1: body file; extra arguments go to curl. Prints the HTTP status.
call() {
    local body="$1"
    shift
    curl -s -o "$WORK/answer" -D "$WORK/headers" -w '%{http_code}' \
        -H 'content-type: application/json' --data-binary "@$body" "$@" \
        "http://127.0.0.1:$GATEWAY_PORT/${SERVICE:-service-01}/rpc"
}

body() {
    printf '%s' "$1" >"$WORK/body"
    echo "$WORK/body"
}

# The codes of the answer, one per call of a refused batch.
code_of_answer() {
    grep -o '"code":-[0-9]*' "$WORK/answer" | cut -d: -f2 | paste -sd' '
}

# $1: name; $2: status; $3: JSON-RPC code; $4: body; rest: curl arguments
refused() {
    local name="$1" status="$2" code="$3" file
    file="$(body "$4")"
    shift 4
    report "$name (status)" "$(call "$file" "$@")" "$status"
    report "$name (code)" "$(code_of_answer)" "$code"
}

# $1: name; $2: body. The service must receive the same bytes.
forwarded() {
    local file
    file="$(body "$2")"
    report "$1 (status)" "$(call "$file")" 200
    report "$1 (bytes)" "$(sha256sum <"$WORK/answer")" "$(sha256sum <"$file")"
}

ping() {
    printf '{"jsonrpc":"2.0","id":%s,"method":"system.ping"}' "$1"
}

batch_of() {
    local calls=()
    for id in $(seq 1 "$1"); do calls+=("$(ping "$id")"); done
    local IFS=,
    printf '[%s]' "${calls[*]}"
}

SERVICE_PORT="$SVC_PORT" "$SVC_BIN" >"$WORK/service.log" 2>&1 &
PIDS+=("$!")
wait_for "http://127.0.0.1:$SVC_PORT/health"

write_config "$WORK/config.toml" "$(documented_route)"
start_gateway "$WORK/config.toml"
wait_for "http://127.0.0.1:$GATEWAY_PORT/health"

# ? Allowed requests arrive byte for byte
forwarded "public call" \
    '{ "method":"system.ping",  "id":"\u0041", "jsonrpc":"2.0" }'
forwarded "public batch" "$(batch_of 3)"
file="$(body "$(ping 7)")"
report "chunked (status)" \
    "$(call "$file" -H 'transfer-encoding: chunked')" 200
report "chunked (bytes)" "$(sha256sum <"$WORK/answer")" "$(sha256sum <"$file")"
report "browser preflight" "$(curl -s -o /dev/null -w '%{http_code}' \
    -X OPTIONS "http://127.0.0.1:$GATEWAY_PORT/service-01/rpc" \
    -H 'origin: http://localhost:8080' \
    -H 'access-control-request-method: POST')" 200

# ? Each refusal an anonymous caller can get
refused "not JSON" 400 -32700 '{nope'
refused "not a call" 400 -32600 '{"method":"system.ping"}'
refused "wrong content type" 415 -32600 "$(ping 1)" \
    -H 'content-type: text/plain'
refused "compressed" 415 -32600 "$(ping 1)" -H 'content-encoding: gzip'
printf '{"jsonrpc":"2.0","id":1,"method":"system.ping","params":["%s"]}' \
    "$(head -c 600000 /dev/zero | tr '\0' x)" >"$WORK/large"
report "too large (status)" "$(call "$WORK/large")" 413
refused "protected method" 401 -32001 \
    '{"jsonrpc":"2.0","id":1,"method":"user.get"}'
refused "unknown method" 401 -32001 \
    '{"jsonrpc":"2.0","id":1,"method":"nothing.here"}'
SERVICE=service-down refused "service down" 502 -32603 "$(ping 1)"
report "GET is refused" "$(curl -s -o /dev/null -w '%{http_code}' \
    "http://127.0.0.1:$GATEWAY_PORT/service-01/rpc")" 405

# ? A batch spends one unit per call: burst 100, 4 spent above
report "batch within quota" "$(call "$(body "$(batch_of 50)")")" 200
report "batch over quota" "$(call "$(body "$(batch_of 50)")")" 429
report "batch over quota (code)" \
    "$(code_of_answer | tr ' ' '\n' | sort -u)" -32029
report "batch over quota (retry-after)" \
    "$(grep -ic '^retry-after:' "$WORK/headers")" 1

# shellcheck source=sign_in.sh
source "$HERE/sign_in.sh"
# shellcheck source=signed_in_checks.sh
source "$HERE/signed_in_checks.sh"
# shellcheck source=shared_store_checks.sh
source "$HERE/shared_store_checks.sh"

# ? Each configuration mistake keeps the gateway down
kill "${PIDS[@]:1}"
wait "${PIDS[@]:1}" 2>/dev/null || true
mistake() {
    write_config "$WORK/wrong.toml" "[[service-01.path]]
path = \"/rpc\"
group = \"public\"
$2"
    local status=0
    env -u DBUS_SESSION_BUS_ADDRESS SETTINGS_PATH="$WORK/wrong.toml" \
        timeout 20 "$API_BIN" >"$WORK/wrong.log" 2>&1 || status=$?
    local outcome=refused
    [[ "$status" == 0 || "$status" == 124 ]] && outcome="started ($status)"
    report "boot refuses $1" "$outcome" refused
}
mistake "GET" 'methods = ["GET"]
jsonRpc = { methods = [{ method = "a" }] }'
mistake "no rules" 'methods = ["POST"]
jsonRpc = { methods = [] }'
mistake "misplaced wildcard" 'methods = ["POST"]
jsonRpc = { methods = [{ method = "a*" }] }'
mistake "repeated rule" 'methods = ["POST"]
jsonRpc = { methods = [{ method = "a" }, { method = "a" }] }'
mistake "batch above burst" 'methods = ["POST"]
rateLimit = { requests = 10, periodSecs = 60 }
jsonRpc = { methods = [{ method = "a" }] }'
mistake "empty role list" 'methods = ["POST"]
jsonRpc = { methods = [{ method = "a", group = { protectedByRoles = [] } }] }'
mistake "unknown field" 'methods = ["POST"]
jsonRpc = { methods = [{ method = "a" }], other = 1 }'
mistake "misspelled block" 'methods = ["POST"]
jsonRcp = { methods = [{ method = "a" }] }'
mistake "block as a table" 'methods = ["POST"]
[service-01.path.jsonRpc]
methods = [{ method = "a" }]'
mistake "identity source" 'methods = ["POST"]
identitySource = "telegram"
jsonRpc = { methods = [{ method = "a" }] }'

echo
echo "$FAILURES failure(s)"
exit $((FAILURES > 0))
