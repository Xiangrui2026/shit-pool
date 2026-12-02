use serde::Serialize;
use sqlx::{PgConnection, PgPool, Postgres, Transaction, types::Json};

use super::Snapshot;
use crate::identity::Account;

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct JobStatus {
    pub id: String,
    pub title: String,
    pub status: String,
    pub has_answers: bool,
    pub error: Option<String>,
    pub created_at_ms: i64,
    pub download_until_ms: Option<i64>,
}

pub(crate) enum RetryResult {
    Ready(JobStatus),
    NotFound,
    NotReady,
    QueueFull,
}

#[derive(sqlx::FromRow)]
pub(super) struct ClaimedJob {
    pub id: String,
    pub snapshot: Json<Snapshot>,
}

pub(crate) async fn enqueue(
    pool: &PgPool,
    id: &str,
    snapshot: Snapshot,
    account: &Account,
) -> Result<Option<JobStatus>, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let job = enqueue_in(&mut transaction, id, snapshot, account).await?;
    transaction.commit().await?;
    Ok(job)
}

pub(crate) async fn enqueue_in(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    snapshot: Snapshot,
    account: &Account,
) -> Result<Option<JobStatus>, sqlx::Error> {
    let conn = &mut **tx;
    lock_queue(conn).await?;
    if !queue_has_capacity(conn).await? {
        return Ok(None);
    }
    let has_answers = snapshot.has_answers();
    sqlx::query(
        "INSERT INTO render_jobs (id, title, snapshot, has_answers, owner_issuer, owner_subject)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(&snapshot.title)
    .bind(Json(&snapshot))
    .bind(has_answers)
    .bind(&account.issuer)
    .bind(&account.subject)
    .execute(&mut *conn)
    .await?;
    job_for(conn, id, account).await
}

async fn lock_queue(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(102938471, 1)")
        .execute(conn)
        .await?;
    Ok(())
}

async fn queue_has_capacity(conn: &mut PgConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM render_jobs WHERE status IN ('queued', 'running')) < 12
          AND (SELECT count(*) FROM render_jobs WHERE created_at > now() - interval '24 hours') < 60",
    )
    .fetch_one(conn).await
}

pub(crate) async fn history(
    pool: &PgPool,
    account: &Account,
    offset: i64,
    limit: i64,
) -> Result<Vec<JobStatus>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM render_job_history WHERE owner_issuer = $1 AND owner_subject = $2
         ORDER BY created_at DESC, id DESC LIMIT $3 OFFSET $4",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

pub(crate) async fn retry(
    pool: &PgPool,
    original: &str,
    new_id: &str,
    account: &Account,
) -> Result<RetryResult, sqlx::Error> {
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let Some(job) = job_for(&mut tx, original, account).await? else {
        return Ok(RetryResult::NotFound);
    };
    if job.status != "expired" && job.status != "failed" {
        return Ok(RetryResult::NotReady);
    }
    let existing = sqlx::query_as(
        "SELECT history.* FROM render_jobs AS jobs
         JOIN render_job_history AS history USING (id)
         WHERE jobs.retry_of = $1 AND history.owner_issuer = $2 AND history.owner_subject = $3
           AND history.status IN ('queued', 'running', 'completed')
         ORDER BY history.created_at DESC, history.id DESC LIMIT 1",
    )
    .bind(original)
    .bind(&account.issuer)
    .bind(&account.subject)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(existing) = existing {
        tx.commit().await?;
        return Ok(RetryResult::Ready(existing));
    }
    if !queue_has_capacity(&mut tx).await? {
        return Ok(RetryResult::QueueFull);
    }
    sqlx::query(
        "INSERT INTO render_jobs (id, title, snapshot, has_answers, owner_issuer, owner_subject, retry_of)
         SELECT $2, title, snapshot, has_answers, owner_issuer, owner_subject, id
         FROM render_jobs WHERE id = $1",
    )
    .bind(original).bind(new_id).execute(&mut *tx).await?;
    let result = job_for(&mut tx, new_id, account)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    tx.commit().await?;
    Ok(RetryResult::Ready(result))
}

pub(crate) async fn status(
    pool: &PgPool,
    id: &str,
    account: &Account,
) -> Result<Option<JobStatus>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    job_for(&mut conn, id, account).await
}

async fn job_for(
    conn: &mut PgConnection,
    id: &str,
    account: &Account,
) -> Result<Option<JobStatus>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM render_job_history WHERE id = $1 AND owner_issuer = $2 AND owner_subject = $3",
    )
    .bind(id)
    .bind(&account.issuer)
    .bind(&account.subject)
    .fetch_optional(conn)
    .await
}

pub(super) async fn claim(pool: &PgPool) -> Result<Option<ClaimedJob>, sqlx::Error> {
    sqlx::query_as(
        "WITH next AS (
             SELECT id FROM render_jobs
             WHERE status = 'queued' AND created_at > now() - interval '30 minutes'
             ORDER BY created_at, id LIMIT 1 FOR UPDATE SKIP LOCKED
         )
         UPDATE render_jobs AS jobs SET status = 'running', started_at = now()
         FROM next WHERE jobs.id = next.id RETURNING jobs.id, jobs.snapshot",
    )
    .fetch_optional(pool)
    .await
}

pub(super) async fn finish(
    pool: &PgPool,
    id: &str,
    error: Option<&'static str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE render_jobs SET status = $2, error = $3, finished_at = now()
         WHERE id = $1 AND status = 'running'",
    )
    .bind(id)
    .bind(if error.is_some() {
        "failed"
    } else {
        "completed"
    })
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn expire(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query(
        "UPDATE render_jobs SET status = 'failed', finished_at = now(),
             error = CASE WHEN status = 'queued' THEN 'queue_timeout' ELSE 'render_interrupted' END
         WHERE (status = 'queued' AND created_at <= now() - interval '30 minutes')
            OR (status = 'running' AND started_at <= now() - interval '5 minutes')",
    )
    .execute(pool)
    .await?;
    sqlx::query_scalar(
        "SELECT id FROM render_jobs WHERE artifacts_removed_at IS NULL AND finished_at IS NOT NULL
           AND (finished_at <= now() - interval '1 hour' OR (status = 'failed' AND finished_at IS NOT NULL))
         ORDER BY finished_at, id LIMIT 32",
    )
    .fetch_all(pool)
    .await
}

pub(super) async fn mark_artifacts_removed(pool: &PgPool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE render_jobs SET artifacts_removed_at = now() WHERE id = $1 AND artifacts_removed_at IS NULL",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}
