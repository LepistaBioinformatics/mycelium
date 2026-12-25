# The signed-in user against method rules, before and after being invited to
# the roles, and an access key limited to one of them.

new_id() {
    cat /proc/sys/kernel/random/uuid
}

# $1: role slug. The user becomes a guest of that role on $SHARED_ACCOUNT.
invite() {
    local role guest
    role="$(sql "SELECT id FROM guest_role WHERE slug = '$1' LIMIT 1")"
    guest="$(new_id)"
    sql "INSERT INTO guest_user (id, email, guest_role_id, was_verified,
        created) VALUES ('$guest', '$EMAIL', '$role', TRUE, '$CREATED')" >/dev/null
    sql "INSERT INTO guest_user_on_account (guest_user_id, account_id,
        created) VALUES ('$guest', '$SHARED_ACCOUNT', '$CREATED')" >/dev/null
}

# $1: method
one() {
    printf '{"jsonrpc":"2.0","id":1,"method":"%s"}' "$1"
}

signed() {
    call "$(body "$1")" -H "authorization: Bearer $TOKEN"
}

# $1: name; $2: status; $3: JSON-RPC code, empty for none; $4: body
answers() {
    report "$1 (status)" "$(signed "$4")" "$2"
    report "$1 (code)" "$(code_of_answer || true)" "$3"
}

# Without offset: it is how the SQLite adapter writes and reads it.
CREATED="2026-01-01T00:00:00"
TENANT="$(new_id)"
SHARED_ACCOUNT="$(new_id)"
sql "INSERT INTO tenant (id, name, created)
    VALUES ('$TENANT', '$TENANT', '$CREATED')" >/dev/null
sql "INSERT INTO account (id, name, slug, account_type, tenant_id, created)
    VALUES ('$SHARED_ACCOUNT', '$TENANT', '$TENANT',
    '{\"subscription\":{\"tenantId\":\"$TENANT\"}}', '$TENANT',
    '$CREATED')" >/dev/null

for role in user-manager e2e-role-a e2e-role-b; do
    report "boot creates the role $role, named only by a method" \
        "$(sql "SELECT count(*) > 0 FROM guest_role WHERE slug = '$role'" |
            sed 's/^t$/1/')" 1
done

# ? Before the invitations
answers "inherited level" 200 "" "$(one user.get)"
answers "authenticated method" 200 "" "$(one tools/list)"
answers "unknown method, signed in" 404 -32601 "$(one nothing.here)"
answers "role not held" 403 -32003 "$(one user.delete)"
SERVICE=service-roles answers "role A not yet given" 403 -32003 "$(one a.read)"

invite e2e-role-a
invite e2e-role-b
sleep 2
SERVICE=service-roles answers "role A given" 200 "" "$(one a.read)"
SERVICE=service-roles answers "role B given" 200 "" "$(one b.read)"
SERVICE=service-roles answers "both roles in a batch" 200 "" \
    "[$(one a.read),$(one b.read)]"
answers "one refused call refuses the batch" 403 "-32005 -32003" \
    "[$(one user.get),$(one user.delete)]"

# ? An access key of this user, limited to role A
KEY="$(admin_rpc beginners.tokens.create "{\"name\":\"e2e\",\"expiration\":600,
    \"tenantId\":\"$TENANT\",\"serviceAccountId\":\"$SHARED_ACCOUNT\",
    \"roles\":[{\"name\":\"e2e-role-a\",\"permission\":0}]}" |
    grep -o '"connectionString":"[^"]*"' | cut -d'"' -f4)"
report "access key issued" "${KEY:+yes}" yes

# $1: name; $2: status; $3: JSON-RPC code; $4: body
with_key() {
    local file
    file="$(body "$4")"
    report "$1 (status)" "$(SERVICE=service-roles call "$file" \
        -H "x-mycelium-connection-string: $KEY")" "$2"
    report "$1 (code)" "$(code_of_answer || true)" "$3"
}

with_key "key of role A, method of A" 200 "" "$(one a.read)"
with_key "key of role A, method of B" 403 -32003 "$(one b.read)"
with_key "key of role A, batch with B" 403 "-32005 -32003" "[$(one a.read),$(one b.read)]"
