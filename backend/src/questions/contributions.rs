use serde::Serialize;
use sqlx::{FromRow, PgPool, Postgres, Transaction};

use crate::identity::Account;

#[derive(Serialize, FromRow)]
pub(crate) struct Contribution {
    id: i32,
    question_id: i32,
    source: String,
    title: String,
    body: String,
    contributor: String,
    contributed_at_ms: i64,
}

pub(crate) async fn publish(
    transaction: &mut Transaction<'_, Postgres>,
    question: i32,
    account: &Account,
    title: &str,
    body: &str,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO question_solutions
            (question_id, title, body, contributor_issuer, contributor_subject, contributor_name, contributed_at)
         VALUES ($1, $2, $3, $4, $5, $6, now()) RETURNING id",
    )
    .bind(question)
    .bind(title)
    .bind(body)
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(account.username.as_deref().unwrap_or("石库用户"))
    .fetch_one(&mut **transaction)
    .await
}

pub(crate) fn validate_title(title: String) -> Option<String> {
    super::validate(title, 120, false)
}

pub(crate) async fn owned(
    pool: &PgPool,
    question: i32,
    account: &Account,
) -> Result<Vec<i32>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT s.id FROM question_solutions s JOIN questions q ON q.id = s.question_id
         WHERE q.id = $1 AND s.contributor_issuer = $2 AND s.contributor_subject = $3
           AND q.deleted_at IS NULL AND s.deleted_at IS NULL ORDER BY s.id",
    )
    .bind(question)
    .bind(&account.issuer)
    .bind(&account.subject)
    .fetch_all(pool)
    .await
}

pub(crate) async fn remove(
    pool: &PgPool,
    question: i32,
    id: i32,
    account: &Account,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !super::lock_question(&mut transaction, question).await? {
        return Ok(false);
    }
    let result = sqlx::query(
        "UPDATE question_solutions SET deleted_at = now()
         WHERE question_id = $1 AND id = $2 AND contributor_issuer = $3
           AND contributor_subject = $4 AND deleted_at IS NULL",
    )
    .bind(question)
    .bind(id)
    .bind(&account.issuer)
    .bind(&account.subject)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(result.rows_affected() == 1)
}

pub(crate) async fn recent(
    pool: &PgPool,
    offset: i64,
    limit: i64,
) -> Result<Vec<Contribution>, sqlx::Error> {
    sqlx::query_as(
        "SELECT s.id, s.question_id, q.source, s.title, s.body, s.contributor_name AS contributor,
                (extract(epoch FROM s.contributed_at) * 1000)::bigint AS contributed_at_ms
         FROM question_solutions s JOIN questions q ON q.id = s.question_id
         WHERE s.contributor_subject IS NOT NULL AND s.deleted_at IS NULL AND q.deleted_at IS NULL
         ORDER BY s.id DESC LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}
