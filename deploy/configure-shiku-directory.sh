#!/usr/bin/env bash
set -euo pipefail
umask 077

deployment=/opt/shit-pool
realm=maggot-iam
issuer=https://iam.shitpool.click/identity/realms/$realm
client=shiku-authz-check
env_file="$deployment/.env.production"
keycloak=$(docker ps -q --filter label=com.docker.compose.project=maggot-iam --filter label=com.docker.compose.service=keycloak)
database=$(docker ps -q --filter label=com.docker.compose.project=maggot-iam --filter label=com.docker.compose.service=postgres)
[[ -f $env_file && -n $keycloak && $keycloak != *$'\n'* && -n $database && $database != *$'\n'* ]]

exec 9>"$deployment/.deploy.lock"
flock -w 90 9
config=$(docker exec "$keycloak" mktemp /tmp/shiku-directory.XXXXXX)
staged=$(mktemp "$deployment/.directory-env.XXXXXX")
cleanup() {
    rm -f -- "$staged"
    docker exec "$keycloak" rm -f -- "$config"
}
trap cleanup EXIT

admin() {
    docker exec -e JAVA_OPTS='-Xms16m -Xmx96m -XX:ActiveProcessorCount=1' "$keycloak" \
        /opt/keycloak/bin/kcadm.sh "$@" --config "$config"
}

docker exec -e JAVA_OPTS='-Xms16m -Xmx96m -XX:ActiveProcessorCount=1' "$keycloak" sh -ec '
    /opt/keycloak/bin/kcadm.sh config credentials --config "$1" \
        --server http://127.0.0.1:8080/identity --realm master \
        --user "$KC_BOOTSTRAP_ADMIN_USERNAME" --password "$KC_BOOTSTRAP_ADMIN_PASSWORD"
' _ "$config"

client_id=$(admin get clients -r "$realm" -q "clientId=$client" | jq -er --arg client "$client" '
    .[] | select(.clientId == $client and .enabled and .serviceAccountsEnabled
        and (.publicClient | not) and (.standardFlowEnabled | not)
        and (.directAccessGrantsEnabled | not) and (.implicitFlowEnabled | not) and (.fullScopeAllowed | not)) | .id
')
[[ $client_id =~ ^[0-9a-f-]{36}$ ]]
scopes=$(admin get client-scopes -r "$realm")
check_scope=$(jq -er '.[] | select(.name == "authz.check" and .protocol == "openid-connect") | .id' <<< "$scopes")
avatar_scope=$(jq -r '.[] | select(.name == "authz.avatar.read" and .protocol == "openid-connect") | .id' <<< "$scopes")
if [[ -z $avatar_scope ]]; then
    avatar_scope=$(admin create client-scopes -r "$realm" -i \
        -s name=authz.avatar.read -s protocol=openid-connect -s 'attributes={"include.in.token.scope":"true"}')
fi
[[ $check_scope =~ ^[0-9a-f-]{36}$ && $avatar_scope =~ ^[0-9a-f-]{36}$ ]]
client_settings=$(admin get "clients/$client_id" -r "$realm")
for scope in "$check_scope:authz.check" "$avatar_scope:authz.avatar.read"; do
    scope_id=${scope%%:*}
    scope_name=${scope#*:}
    if ! jq -e --arg name "$scope_name" '
        ((.defaultClientScopes // []) + (.optionalClientScopes // [])) | index($name) != null
    ' <<< "$client_settings" >/dev/null; then
        admin update "clients/$client_id/optional-client-scopes/$scope_id" -r "$realm" -n
    fi
done

subject=$(admin get "clients/$client_id/service-account-user" -r "$realm" | jq -er '.id')
secret=$(admin get "clients/$client_id/client-secret" -r "$realm" | jq -er '.value')
[[ $subject =~ ^[0-9a-f-]{36}$ && $secret =~ ^[A-Za-z0-9_-]{16,}$ ]]
docker exec -i "$database" psql -qX -v ON_ERROR_STOP=1 -U maggot_postgres -d maggot_iam \
    -v "issuer=$issuer" -v "subject=$subject" -v "client=$client" <<'SQL'
BEGIN;
WITH added AS (
    INSERT INTO attribute_definitions (app_id, source, key, value_type)
    VALUES ('shiku', 'subject', 'shitpool_admin', 'boolean') ON CONFLICT DO NOTHING
    RETURNING app_id, key
)
INSERT INTO audit_events (actor_issuer, actor_subject, action, details)
SELECT 'urn:maggot-iam:server-maintenance', 'production-deploy', 'put_attribute',
       jsonb_build_object('appId', app_id, 'key', key, 'source', 'subject', 'valueType', 'boolean') FROM added;
WITH added AS (
    INSERT INTO query_clients (issuer, client_id, subject, app_id, enabled, uses_abac)
    VALUES (:'issuer', :'client', :'subject', 'shiku', true, true) ON CONFLICT DO NOTHING
    RETURNING app_id, client_id
)
INSERT INTO audit_events (actor_issuer, actor_subject, action, details)
SELECT 'urn:maggot-iam:server-maintenance', 'production-deploy', 'put_query_client',
       jsonb_build_object('appId', app_id, 'clientId', client_id, 'usesAbac', true) FROM added;
SELECT EXISTS (
    SELECT 1 FROM attribute_definitions
    WHERE app_id = 'shiku' AND source = 'subject' AND key = 'shitpool_admin' AND value_type = 'boolean'
) AND EXISTS (
    SELECT 1 FROM query_clients WHERE issuer = :'issuer' AND client_id = :'client'
      AND subject = :'subject' AND app_id = 'shiku' AND enabled AND uses_abac
) AS ready \gset
\if :ready
COMMIT;
\else
ROLLBACK;
SELECT 1 / 0;
\endif
SQL

awk '!/^SHIT_POOL_IAM_AUTHZ_CLIENT_SECRET=/' "$env_file" > "$staged"
printf 'SHIT_POOL_IAM_AUTHZ_CLIENT_SECRET=%s\n' "$secret" >> "$staged"
chown --reference="$env_file" "$staged"
mv -fT -- "$staged" "$env_file"
printf 'Configured Shiku IAM directory access.\n'
