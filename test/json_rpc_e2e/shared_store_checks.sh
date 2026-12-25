# What two processes on the same store share. Standalone keeps its counters in
# memory and its database belongs to one process, so it is skipped there.

# $1: gateway port; $2: config to write
start_on_port() {
    sed "s|^servicePort = .*|servicePort = $1|" "$2" >"$2.$1"
    start_gateway "$2.$1"
    wait_for "http://127.0.0.1:$1/health"
}

# $1: port; $2: calls in the batch
quota_batch() {
    GATEWAY_PORT="$1" SERVICE=service-quota call "$(body "$(batch_of "$2")")"
}

check_two_instances() {
    local second=$((GATEWAY_PORT + 1))
    start_on_port "$second" "$WORK/config.toml"
    report "first instance takes 60 of 100" \
        "$(quota_batch "$GATEWAY_PORT" 60)" 200
    report "second instance shares the quota" \
        "$(quota_batch "$second" 60)" 429
    report "what is left still passes there" \
        "$(quota_batch "$second" 40)" 200
}

# The previous version does not know `jsonRpc`: both run one plain route.
check_old_and_new_version() {
    local old=$((GATEWAY_PORT + 2)) statuses="" config="$WORK/shared.toml"
    {
        base_config
        cat <<TOML
[api.services]

[[service-shared]]
host = "127.0.0.1:$SVC_PORT"
protocol = "http"
healthCheckPath = "/health"

[[service-shared.path]]
group = "public"
path = "/rpc"
methods = ["POST"]
rateLimit = { requests = 20, periodSecs = 3600, burst = 20 }
TOML
    } >"$config"
    # The new gateway moves to this config, on a port of its own
    start_on_port "$((GATEWAY_PORT + 3))" "$config"
    API_BIN="$MYC_E2E_OLD_API_BIN" start_on_port "$old" "$config"
    for _ in $(seq 1 10); do
        for port in "$old" "$((GATEWAY_PORT + 3))"; do
            statuses+="$(GATEWAY_PORT="$port" SERVICE=service-shared \
                call "$(body "$(ping 1)")") "
        done
    done
    report "old and new share 20 requests" \
        "$(tr ' ' '\n' <<<"$statuses" | grep -c '^200$')" 20
    for port in "$old" "$((GATEWAY_PORT + 3))"; do
        report "then $port refuses" "$(GATEWAY_PORT="$port" \
            SERVICE=service-shared call "$(body "$(ping 1)")")" 429
    done
}

if [[ "$MODE" != standalone ]]; then
    check_two_instances
    [[ -z "${MYC_E2E_OLD_API_BIN:-}" ]] || check_old_and_new_version
fi
