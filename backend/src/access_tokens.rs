use serde::Serialize;
use sqlx::{FromRow, PgPool};

use crate::identity::{self, Account};

const PREFIX: &str = "spat_";

pub(crate) fn is_access_token(token: &str) -> bool {
    token.starts_with(PREFIX)
}
const PROJECTION: &str =
    "id, name, (extract(epoch FROM created_at) * 1000)::bigint AS created_at_ms,
                          (extract(epoch FROM expires_at) * 1000)::bigint AS expires_at_ms,
                          expires_at <= now() AS expired, revoked_at IS NOT NULL AS revoked";

#[derive(Serialize, FromRow)]
pub(crate) struct AccessToken {
    id: i32,
    name: String,
    created_at_ms: i64,
    expires_at_ms: i64,
    expired: bool,
    revoked: bool,
}

#[derive(Serialize)]
pub(crate) struct IssuedToken {
    #[serde(flatten)]
    record: AccessToken,
    token: String,
}

pub(crate) async fn issue(
    pool: &PgPool,
    owner: &Account,
    name: &str,
    days: i32,
    token: String,
) -> Result<IssuedToken, sqlx::Error> {
    let token = format!("{PREFIX}{token}");
    let record = sqlx::query_as(&format!(
        "INSERT INTO cli_access_tokens (owner_issuer, owner_subject, name, token_hash, expires_at)
         VALUES ($1, $2, $3, $4, now() + make_interval(days => $5)) RETURNING {PROJECTION}",
    ))
    .bind(&owner.issuer)
    .bind(&owner.subject)
    .bind(name)
    .bind(identity::digest(&token).as_slice())
    .bind(days)
    .fetch_one(pool)
    .await?;
    Ok(IssuedToken { record, token })
}

pub(crate) async fn list(
    pool: &PgPool,
    owner: &Account,
    offset: i64,
    limit: i64,
) -> Result<Vec<AccessToken>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {PROJECTION} FROM cli_access_tokens
         WHERE owner_issuer = $1 AND owner_subject = $2 ORDER BY id DESC LIMIT $3 OFFSET $4",
    ))
    .bind(&owner.issuer)
    .bind(&owner.subject)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

pub(crate) async fn revoke(pool: &PgPool, owner: &Account, id: i32) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE cli_access_tokens SET revoked_at = COALESCE(revoked_at, now())
         WHERE owner_issuer = $1 AND owner_subject = $2 AND id = $3",
    )
    .bind(&owner.issuer)
    .bind(&owner.subject)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub(crate) async fn authenticate(
    pool: &PgPool,
    token: &str,
) -> Result<Option<Account>, sqlx::Error> {
    if !token.strip_prefix(PREFIX).is_some_and(|suffix| {
        suffix.len() == 64 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    }) {
        return Ok(None);
    }
    sqlx::query_as(
        "SELECT owner_issuer AS issuer, owner_subject AS subject, NULL::text AS username
         FROM cli_access_tokens WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(identity::digest(token).as_slice())
    .fetch_optional(pool)
    .await
}
