use serde::Serialize;
use sqlx::{FromRow, PgPool, types::Json};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
};

use crate::{
    images::{ImageStore, PreparedImage},
    questions,
};

use super::{
    MAX_UPLOAD,
    format::{Draft, DraftQuestion},
};

const CHUNK_BYTES: usize = 4 * 1024 * 1024;

#[derive(Serialize, FromRow)]
pub(crate) struct Summary {
    id: String,
    status: String,
    question_count: i32,
    published_ids: Vec<i32>,
    error: Option<String>,
    created_at_ms: i64,
}

const SUMMARY: &str = "id, status, question_count, published_ids, error,
     (extract(epoch FROM created_at) * 1000)::bigint AS created_at_ms";

#[derive(Serialize, FromRow)]
pub(crate) struct Review {
    id: String,
    questions: Json<Vec<DraftQuestion>>,
}

#[derive(FromRow)]
pub(super) struct Job {
    pub id: String,
    archive: Vec<u8>,
    pub attempt: i16,
}

impl Job {
    pub(super) async fn read_archive(&self, pool: &PgPool) -> Result<std::fs::File, sqlx::Error> {
        let mut file = File::from_std(tempfile::tempfile()?);
        if self.archive.is_empty() {
            let mut total = 0;
            for index in 0..MAX_UPLOAD.div_ceil(CHUNK_BYTES) as i32 {
                let data: Option<Vec<u8>> = sqlx::query_scalar(
                    "SELECT data FROM question_submission_archive_chunks WHERE submission_id = $1 AND chunk_index = $2",
                ).bind(&self.id).bind(index).fetch_optional(pool).await?;
                let Some(data) = data else {
                    break;
                };
                total += data.len();
                if total > MAX_UPLOAD {
                    return Err(sqlx::Error::Protocol(
                        "Submission archive exceeds size limit".into(),
                    ));
                }
                file.write_all(&data).await?;
            }
        } else {
            file.write_all(&self.archive).await?;
        }
        file.flush().await?;
        file.rewind().await?;
        Ok(file.into_std().await)
    }
}

#[derive(Debug)]
pub(crate) enum PublishError {
    Database(sqlx::Error),
    NotReviewable,
    Duplicate,
    ImageStorage,
}

impl From<sqlx::Error> for PublishError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

pub(crate) async fn enqueue(
    pool: &PgPool,
    mut archive: File,
) -> Result<Option<Summary>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(841700, 1)")
        .execute(&mut *tx)
        .await?;
    let capacity: bool = sqlx::query_scalar(
        "SELECT count(*) FILTER (WHERE status IN ('queued', 'processing')) < 6
            AND count(*) FILTER (WHERE status IN ('queued', 'processing', 'review')) < 20
            AND count(*) FILTER (WHERE created_at > now() - interval '1 day') < 60
         FROM question_submissions
         WHERE status IN ('queued', 'processing', 'review') OR created_at > now() - interval '1 day'",
    ).fetch_one(&mut *tx).await?;
    if !capacity {
        return Ok(None);
    }
    let query = format!(
        "INSERT INTO question_submissions (archive) VALUES (''::bytea) RETURNING {SUMMARY}"
    );
    let result: Summary = sqlx::query_as(&query).fetch_one(&mut *tx).await?;
    let mut data = Vec::with_capacity(CHUNK_BYTES);
    for index in 0i32.. {
        data.clear();
        (&mut archive)
            .take(CHUNK_BYTES as u64)
            .read_to_end(&mut data)
            .await?;
        if data.is_empty() {
            break;
        }
        sqlx::query(
            "INSERT INTO question_submission_archive_chunks (submission_id, chunk_index, data) VALUES ($1, $2, $3)",
        ).bind(&result.id).bind(index).bind(&data[..]).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(Some(result))
}

pub(crate) async fn status(pool: &PgPool, id: &str) -> Result<Option<Summary>, sqlx::Error> {
    let query = format!("SELECT {SUMMARY} FROM question_submissions WHERE id = $1");
    sqlx::query_as(&query).bind(id).fetch_optional(pool).await
}

pub(crate) async fn list(
    pool: &PgPool,
    all: bool,
    offset: i64,
    limit: i64,
) -> Result<Vec<Summary>, sqlx::Error> {
    let query = format!(
        "SELECT {SUMMARY} FROM question_submissions
         WHERE $1 OR status = 'review' ORDER BY created_at DESC, id DESC LIMIT $2 OFFSET $3"
    );
    sqlx::query_as(&query)
        .bind(all)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await
}

pub(super) async fn claim(pool: &PgPool) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query(
        "WITH exhausted AS (
          UPDATE question_submissions SET status = 'failed', error = 'archive_processing_failed',
            archive = NULL, lease_until = NULL, updated_at = now()
          WHERE status = 'processing' AND lease_until < now() AND attempt >= 3 RETURNING id
         )
         DELETE FROM question_submission_archive_chunks WHERE submission_id IN (SELECT id FROM exhausted)",
    )
    .execute(pool)
    .await?;
    sqlx::query_as(
        "UPDATE question_submissions SET status = 'processing', attempt = attempt + 1,
            lease_until = now() + interval '5 minutes', updated_at = now()
         WHERE id = (
             SELECT id FROM question_submissions
             WHERE status = 'queued' OR (status = 'processing' AND lease_until < now() AND attempt < 3)
             ORDER BY created_at, id LIMIT 1 FOR UPDATE SKIP LOCKED
         )
         RETURNING id, archive, attempt",
    ).fetch_optional(pool).await
}

pub(super) async fn finish(
    pool: &PgPool,
    id: &str,
    attempt: i16,
    outcome: Result<Draft, String>,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let accepted = match outcome {
        Ok(draft) => {
            let result = sqlx::query(
                "UPDATE question_submissions SET status = 'review', draft = $3, question_count = $4,
                    archive = NULL, lease_until = NULL, updated_at = now()
                 WHERE id = $1 AND status = 'processing' AND attempt = $2",
            ).bind(id).bind(attempt).bind(Json(&draft.questions)).bind(draft.questions.len() as i32)
                .execute(&mut *tx).await?;
            if result.rows_affected() == 1 {
                let mut images = File::from_std(draft.image_file);
                for (name, range) in draft.images {
                    images.seek(std::io::SeekFrom::Start(range.offset)).await?;
                    let mut data = vec![0; range.length];
                    images.read_exact(&mut data).await?;
                    sqlx::query("INSERT INTO question_submission_images (submission_id, name, data) VALUES ($1, $2, $3)")
                        .bind(id).bind(name).bind(data).execute(&mut *tx).await?;
                }
            }
            result.rows_affected() == 1
        }
        Err(message) => {
            let message: String = message.chars().take(400).collect();
            sqlx::query(
                "UPDATE question_submissions SET status = 'failed', error = $3,
                    archive = NULL, lease_until = NULL, updated_at = now()
                 WHERE id = $1 AND status = 'processing' AND attempt = $2",
            )
            .bind(id)
            .bind(attempt)
            .bind(message)
            .execute(&mut *tx)
            .await?
            .rows_affected()
                == 1
        }
    };
    if accepted {
        sqlx::query("DELETE FROM question_submission_archive_chunks WHERE submission_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

pub(crate) async fn review(pool: &PgPool, id: &str) -> Result<Option<Review>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, draft AS questions FROM question_submissions WHERE id = $1 AND status = 'review'",
    ).bind(id).fetch_optional(pool).await
}

pub(crate) async fn image(
    pool: &PgPool,
    id: &str,
    name: &str,
) -> Result<Option<Vec<u8>>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT data FROM question_submission_images WHERE submission_id = $1 AND name = $2",
    )
    .bind(id)
    .bind(name)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn publish(
    pool: &PgPool,
    id: &str,
    store: ImageStore,
) -> Result<Vec<i32>, PublishError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(841700, 2)")
        .execute(&mut *tx)
        .await?;
    let Json(questions): Json<Vec<DraftQuestion>> = sqlx::query_scalar(
        "SELECT draft FROM question_submissions WHERE id = $1 AND status = 'review' FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(PublishError::NotReviewable)?;
    let sources: Vec<_> = questions.iter().map(|item| &item.question.source).collect();
    let numbers: Vec<_> = questions
        .iter()
        .map(|item| item.question.original_number.unwrap())
        .collect();
    let collision: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM unnest($1::text[], $2::int[]) AS item(source, number)
            JOIN question_papers AS q ON q.original_number = item.number
                AND (q.source = item.source OR q.paper_source = item.source)
         )",
    )
    .bind(&sources)
    .bind(&numbers)
    .fetch_one(&mut *tx)
    .await?;
    if collision {
        return Err(PublishError::Duplicate);
    }
    let names: Vec<String> =
        sqlx::query_scalar("SELECT name FROM question_submission_images WHERE submission_id = $1")
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
    for name in names {
        let data = sqlx::query_scalar(
            "SELECT data FROM question_submission_images WHERE submission_id = $1 AND name = $2",
        )
        .bind(id)
        .bind(&name)
        .fetch_one(&mut *tx)
        .await?;
        let store = store.clone();
        tokio::task::spawn_blocking(move || store.save_public(PreparedImage { name, data }))
            .await
            .map_err(|_| PublishError::ImageStorage)?
            .map_err(|_| PublishError::ImageStorage)?;
    }
    let mut ids = Vec::with_capacity(questions.len());
    for item in questions {
        let question_id = questions::insert_in(&mut tx, item.question).await?;
        for solution in item.solutions {
            questions::insert_solution_in(&mut tx, question_id, solution).await?;
        }
        ids.push(question_id);
    }
    sqlx::query(
        "UPDATE question_submissions SET status = 'published', draft = NULL,
            published_ids = $2, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM question_submission_images WHERE submission_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ids)
}

pub(crate) async fn reject(pool: &PgPool, id: &str) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let changed = sqlx::query(
        "UPDATE question_submissions SET status = 'rejected', draft = NULL, updated_at = now()
         WHERE id = $1 AND status = 'review'",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if changed {
        sqlx::query("DELETE FROM question_submission_images WHERE submission_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(changed)
}

pub(super) async fn cleanup(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM question_submissions WHERE created_at < now() - interval '30 days'")
        .execute(pool)
        .await?;
    Ok(())
}
