# Hosted login (OAuth 2.0 authorization code + PKCE S256) for e2e scripts.
#
# Source this file, then:
#
#   hosted_login_jwt <gateway-base-url> <email> <client-id> <redirect-uri> <code-reader>
#
# prints the session JWT issued by POST /_adm/hosted-login/token. The gateway
# config must list the client under [auth.hostedLogin.define] and the gateway
# origin in api.allowedOrigins. Accounts that need a TOTP step are refused
# (the helper only drives the email-code flow).
#
# <code-reader> is a shell function called as:
#   <code-reader> mark                  -> prints a marker taken before the email is sent
#   <code-reader> read <email> <marker> -> prints the code sent after <marker> ("" if none yet)
#
# Needs curl, openssl and $PYTHON_BIN (default python3); $HOSTED_LOGIN_EXTRACT
# points to test/profile-signature-consumers/extract_login_code.py.

HOSTED_LOGIN_EXTRACT="${HOSTED_LOGIN_EXTRACT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/test/profile-signature-consumers/extract_login_code.py}"

hosted_login_fail() { printf 'hosted login: %s\n' "$1" >&2; return 1; }

hosted_login_input() { "${PYTHON_BIN:-python3}" "$HOSTED_LOGIN_EXTRACT" --input "$1"; }

hosted_login_jwt() {
    local base="$1" email="$2" client_id="$3" redirect_uri="$4" reader="$5"
    local dir jar verifier challenge state csrf marker code result status location auth_code
    dir="$(mktemp -d)"
    jar="$dir/jar"
    verifier="$(openssl rand -hex 32)"
    challenge="$(printf %s "$verifier" | openssl dgst -sha256 -binary | base64 | tr '+/' '-_' | tr -d '=')"
    state="$(openssl rand -hex 8)"

    curl -fsS -c "$jar" -b "$jar" -o "$dir/authorize.html" -G "$base/_adm/hosted-login/authorize" \
        --data-urlencode response_type=code --data-urlencode "client_id=$client_id" \
        --data-urlencode "redirect_uri=$redirect_uri" --data-urlencode "state=$state" \
        --data-urlencode "code_challenge=$challenge" --data-urlencode code_challenge_method=S256 \
        || { rm -rf "$dir"; hosted_login_fail "GET authorize failed"; return 1; }
    csrf="$(hosted_login_input csrf_token <"$dir/authorize.html")"
    [ -n "$csrf" ] || { rm -rf "$dir"; hosted_login_fail "no csrf_token on the email page"; return 1; }

    marker="$("$reader" mark)"
    curl -fsS -c "$jar" -b "$jar" -o "$dir/email.html" -H "Origin: $base" \
        --data-urlencode "csrf_token=$csrf" --data-urlencode "email=$email" \
        "$base/_adm/hosted-login/email" \
        || { rm -rf "$dir"; hosted_login_fail "POST email failed"; return 1; }
    csrf="$(hosted_login_input csrf_token <"$dir/email.html")"
    [ -n "$csrf" ] || { rm -rf "$dir"; hosted_login_fail "no csrf_token on the code page"; return 1; }

    # The email dispatcher polls its queue on an interval, so the code shows
    # up some time after the request returns.
    code=""
    for _ in $(seq 1 40); do
        code="$("$reader" read "$email" "$marker")"
        [ -n "$code" ] && break
        sleep 0.5
    done
    [ -n "$code" ] || { rm -rf "$dir"; hosted_login_fail "no sign-in code delivered to $email"; return 1; }

    result="$(curl -sS -c "$jar" -b "$jar" -o /dev/null -w '%{http_code} %{redirect_url}' \
        -H "Origin: $base" --data-urlencode "csrf_token=$csrf" --data-urlencode "code=$code" \
        "$base/_adm/hosted-login/code")" \
        || { rm -rf "$dir"; hosted_login_fail "POST code failed"; return 1; }
    status="${result%% *}"
    location="${result#* }"
    [ "$status" = 303 ] || { rm -rf "$dir"; hosted_login_fail "POST code returned $status, expected 303"; return 1; }
    case "$location" in
        */_adm/hosted-login/totp*) rm -rf "$dir"; hosted_login_fail "$email needs a TOTP step (not supported by this helper)"; return 1 ;;
        "$redirect_uri"\?*) ;;
        *) rm -rf "$dir"; hosted_login_fail "unexpected redirect after the code: $location"; return 1 ;;
    esac
    auth_code="$("${PYTHON_BIN:-python3}" -c '
import sys
from urllib.parse import parse_qs, urlsplit
query = parse_qs(urlsplit(sys.argv[1]).query)
print(query["code"][0] if query.get("state") == [sys.argv[2]] else "")
' "$location" "$state")"
    [ -n "$auth_code" ] || { rm -rf "$dir"; hosted_login_fail "no authorization code (or state mismatch) in the redirect"; return 1; }

    curl -fsS -o "$dir/token.json" -H "Origin: $base" \
        --data-urlencode grant_type=authorization_code --data-urlencode "code=$auth_code" \
        --data-urlencode "redirect_uri=$redirect_uri" --data-urlencode "client_id=$client_id" \
        --data-urlencode "code_verifier=$verifier" "$base/_adm/hosted-login/token" \
        || { rm -rf "$dir"; hosted_login_fail "POST token failed"; return 1; }
    "${PYTHON_BIN:-python3}" -c 'import json,sys; print(json.load(sys.stdin)["access_token"])' <"$dir/token.json"
    rm -rf "$dir"
}
