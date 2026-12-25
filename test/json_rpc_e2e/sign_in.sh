# A signed-in user of the run: $EMAIL gets a user, an account and $TOKEN.

GATEWAY="http://127.0.0.1:$GATEWAY_PORT"
EMAIL="e2e-$(random_secret | head -c 8)@example.com"

sql() {
    if [[ "$MODE" != standalone ]]; then
        psql "$DATABASE_URL" -qtA -v ON_ERROR_STOP=1 -c "$1"
        return
    fi
    python3 -I -c '
import sqlite3, sys
db = sqlite3.connect(sys.argv[1], timeout=20)
for row in db.execute(sys.argv[2]):
    print("|".join(str(value) for value in row))
db.commit()
' "$WORK/mycelium.db" "$1"
}

base64url() {
    openssl base64 -A | tr '+/' '-_' | tr -d '='
}

# The hosted login with the emailed code, as a browser does it. Standalone
# mode writes the email to a file.
sign_in_by_email_code() {
    local jar="$WORK/cookies" verifier challenge csrf code location
    verifier="$(random_secret)"
    challenge="$(printf '%s' "$verifier" |
        openssl dgst -sha256 -binary | base64url)"
    csrf="$(curl -s -c "$jar" -b "$jar" -G \
        "$GATEWAY/_adm/hosted-login/authorize" \
        -d response_type=code -d client_id=e2e -d state=e2e \
        --data-urlencode "redirect_uri=$REDIRECT_URI" \
        -d "code_challenge=$challenge" -d code_challenge_method=S256 |
        grep -o 'name="csrf_token" value="[^"]*"' | cut -d'"' -f4)"
    curl -s -o /dev/null -c "$jar" -b "$jar" "$GATEWAY/_adm/hosted-login/email" \
        --data-urlencode "csrf_token=$csrf" --data-urlencode "email=$EMAIL"
    code="$(emailed_code)"
    location="$(curl -s -o /dev/null -D - -c "$jar" -b "$jar" \
        "$GATEWAY/_adm/hosted-login/code" \
        --data-urlencode "csrf_token=$csrf" -d "code=$code" |
        tr -d '\r' | sed -n 's/^location: //Ip')"
    curl -s "$GATEWAY/_adm/hosted-login/token" \
        -d grant_type=authorization_code -d client_id=e2e \
        -d "code=$(sed 's/.*[?&]code=\([^&]*\).*/\1/' <<<"$location")" \
        --data-urlencode "redirect_uri=$REDIRECT_URI" \
        -d "code_verifier=$verifier" |
        grep -o '"access_token":"[^"]*"' | cut -d'"' -f4
}

emailed_code() {
    for _ in $(seq 1 100); do
        compgen -G "$WORK/emails/*.eml" >/dev/null && break
        sleep 0.2
    done
    python3 -I -c '
import email, glob, re, sys
for name in glob.glob(sys.argv[1] + "/*.eml"):
    message = email.message_from_bytes(open(name, "rb").read())
    for part in message.walk():
        body = part.get_payload(decode=True)
        if body is None:
            continue
        text = re.sub(r"<style.*?</style>|<[^>]+>", " ", body.decode(), flags=re.S)
        found = re.search(r"(?<![\w#])\d{6,8}(?!\w)", text)
        if found:
            print(found.group())
            sys.exit()
sys.exit("no code in the emails")
' "$WORK/emails"
}

# The other modes send email over SMTP only: sign the same session token the
# gateway would, with the secret of this run. Creating the account then
# registers the user.
sign_in_with_run_secret() {
    local now header claims signature
    now="$(date +%s)"
    header="$(printf '{"alg":"HS512","typ":"JWT"}' | base64url)"
    claims="$(printf '{"sub":"%s","email":"%s","aud":"%s","iss":"mycelium",' \
        "$(cat /proc/sys/kernel/random/uuid)" "$EMAIL" \
        "http://localhost:8080"
        printf '"iat":%s,"exp":%s}' "$now" $((now + 900)))"
    claims="$(printf '%s' "$claims" | base64url)"
    signature="$(printf '%s.%s' "$header" "$claims" |
        openssl dgst -sha512 -hmac "$MYC_JWT_SECRET" -binary | base64url)"
    printf '%s.%s.%s' "$header" "$claims" "$signature"
}

# $1: method; $2: params. Prints the answer of the gateway's own JSON-RPC.
admin_rpc() {
    printf '{"jsonrpc":"2.0","id":1,"method":"%s","params":%s}' "$1" "$2" |
        curl -s "$GATEWAY/_adm/rpc" -H 'content-type: application/json' \
            -H "authorization: Bearer $TOKEN" --data-binary @-
}

if [[ "$MODE" == standalone ]]; then
    TOKEN="$(sign_in_by_email_code)"
else
    TOKEN="$(sign_in_with_run_secret)"
fi
report "signed in" "${TOKEN:+yes}" yes
ACCOUNT="$(admin_rpc beginners.accounts.create "{\"name\":\"$EMAIL\"}")"
report "account created" \
    "$(grep -c '"result"' <<<"$ACCOUNT")" 1
