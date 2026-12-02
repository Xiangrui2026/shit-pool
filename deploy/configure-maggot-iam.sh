#!/usr/bin/env bash
set -euo pipefail
umask 077

deployment=/opt/shit-pool
realm=maggot-iam
client=shiku-web
origin=https://www.shitpool.click
issuer=https://iam.shitpool.click/identity/realms/$realm
env_file="$deployment/.env.production"
keycloak=$(docker ps -q --filter label=com.docker.compose.project=maggot-iam \
    --filter label=com.docker.compose.service=keycloak)
[[ -f $env_file && -n $keycloak && $keycloak != *$'\n'* ]]

exec 9>"$deployment/.deploy.lock"
flock -w 90 9

config=$(docker exec "$keycloak" mktemp /tmp/shiku-kcadm.XXXXXX)
staged=$(mktemp "$deployment/.oidc-env.XXXXXX")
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

clients=$(admin get clients -r "$realm" -q "clientId=$client")
id=$(jq -r --arg client "$client" '.[] | select(.clientId == $client) | .id' <<< "$clients")
if [[ -z $id ]]; then
    admin create clients -r "$realm" \
        -s "clientId=$client" -s 'name=SHIT-Pool 石库' -s protocol=openid-connect \
        -s enabled=true -s publicClient=false -s clientAuthenticatorType=client-secret \
        -s standardFlowEnabled=true -s implicitFlowEnabled=false \
        -s directAccessGrantsEnabled=false -s serviceAccountsEnabled=false \
        -s "redirectUris=[\"$origin/api/compose-auth/callback\"]" \
        -s 'attributes={"pkce.code.challenge.method":"S256"}'
    id=$(admin get clients -r "$realm" -q "clientId=$client" |
        jq -er --arg client "$client" '.[] | select(.clientId == $client) | .id')
else
    jq -e --arg callback "$origin/api/compose-auth/callback" --arg id "$id" '
        any(.[]; .id == $id and .enabled and .standardFlowEnabled and (.publicClient | not)
          and (.directAccessGrantsEnabled | not) and (.implicitFlowEnabled | not)
          and (.serviceAccountsEnabled | not) and .clientAuthenticatorType == "client-secret"
          and .redirectUris == [$callback] and .attributes["pkce.code.challenge.method"] == "S256")
    ' <<< "$clients" >/dev/null
fi

client_settings=$(admin get "clients/$id" -r "$realm")
if ! jq -e '
    ((.defaultClientScopes // []) + (.optionalClientScopes // [])) | index("profile") != null
' <<< "$client_settings" >/dev/null; then
    profile=$(admin get client-scopes -r "$realm" | jq -er '
        .[] | select(.name == "profile" and .protocol == "openid-connect") | .id
    ')
    [[ $profile =~ ^[0-9a-f-]{36}$ ]]
    admin update "clients/$id/optional-client-scopes/$profile" -r "$realm" -n
fi

secret=$(admin get "clients/$id/client-secret" -r "$realm" | jq -er '.value')
[[ $secret =~ ^[A-Za-z0-9_-]{16,}$ ]]
awk '!/^SHIT_POOL_(OIDC_ISSUER|OIDC_CLIENT_ID|OIDC_CLIENT_SECRET|WEB_ORIGIN)=/' "$env_file" > "$staged"
printf 'SHIT_POOL_OIDC_ISSUER=%s\nSHIT_POOL_OIDC_CLIENT_ID=%s\nSHIT_POOL_OIDC_CLIENT_SECRET=%s\nSHIT_POOL_WEB_ORIGIN=%s\n' \
    "$issuer" "$client" "$secret" "$origin" >> "$staged"
chown --reference="$env_file" "$staged"
mv -fT -- "$staged" "$env_file"
printf 'Configured %s for %s\n' "$client" "$origin"
