# The gateway config of the mode under test, up to its services.

random_secret() {
    head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n'
}

standalone_config() {
    sed -n '/^\[api.services\]/q;p' \
        "$ROOT/settings/config.standalone.example.toml" |
        sed -e "s|\./data/mycelium.db|$WORK/mycelium.db|" \
            -e 's|^# consumeIntervalInSecs = 15|consumeIntervalInSecs = 1|'
    cat <<TOML
[localEmail.define]
dir = "$WORK/emails"

[auth.hostedLogin.define]
clients = [{ clientId = "e2e", redirectUris = ["$REDIRECT_URI"] }]

[api.cache]
profileTtl = 1

TOML
}

postgres_config() {
    sed -n '/^\[api.services\]/q;p' \
        "$ROOT/settings/config.postgres-only.example.toml" |
        sed -e 's|^profileTtl = .*|profileTtl = 1|'
    [[ "$MODE" == full ]] || return 0
    cat <<TOML
[redis]
protocol = "redis"
hostname = "$MYC_E2E_REDIS_HOST"
port = $MYC_E2E_REDIS_PORT
password = { env = "MYC_E2E_REDIS_PASSWORD" }

TOML
}

mode_config() {
    if [[ "$MODE" == standalone ]]; then standalone_config; return; fi
    postgres_config
}

base_config() {
    mode_config |
        sed "s|^\(# \)\{0,1\}servicePort = .*|servicePort = $GATEWAY_PORT|"
}

# Secrets of the run, for the modes that read them from the environment.
if [[ "$MODE" != standalone ]]; then
    : "${DATABASE_URL:?point it to a disposable database}"
    for name in MYC_TOKEN_SECRET MYC_HMAC_SECRET_V1 MYC_JWT_SECRET; do
        [[ -n "${!name:-}" ]] || export "$name=$(random_secret)"
    done
    export SMTP_USERNAME="${SMTP_USERNAME:-unused}"
    export SMTP_PASSWORD="${SMTP_PASSWORD:-unused}"
fi
REDIRECT_URI="http://localhost:9/callback"

# Services only the signed-in and shared store checks call.
signed_in_routes() {
    cat <<TOML
[[service-roles]]
host = "127.0.0.1:$SVC_PORT"
protocol = "http"
healthCheckPath = "/health"

[[service-roles.path]]
group = "authenticated"
path = "/rpc"
methods = ["POST"]
jsonRpc = { methods = [
  { method = "a.*", group = { protectedByRoles = [{ slug = "e2e-role-a" }] } },
  { method = "b.*", group = { protectedByRoles = [{ slug = "e2e-role-b" }] } },
] }

[[service-quota]]
host = "127.0.0.1:$SVC_PORT"
protocol = "http"
healthCheckPath = "/health"

[[service-quota.path]]
group = "public"
path = "/rpc"
methods = ["POST"]
rateLimit = { requests = 100, periodSecs = 3600, burst = 100 }
jsonRpc = { maxBatchSize = 100, methods = [{ method = "system.ping" }] }
TOML
}
