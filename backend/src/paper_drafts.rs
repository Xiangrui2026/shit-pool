use serde::Serialize;
use sqlx::{PgConnection, PgExecutor};

use crate::{identity::Account, render_jobs::MAX_QUESTIONS};

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct Summary {
    pub id: i32,
    pub title: String,
    pub question_count: i32,
}

#[derive(sqlx::FromRow)]
pub(crate) struct Row {
    pub id: i32,
    pub title: String,
    pub question_ids: Vec<i32>,
    pub version: i32,
}

impl Row {
    pub(crate) fn summary(&self) -> Summary {
        Summary {
            id: self.id,
            title: self.title.clone(),
            question_count: self.question_ids.len() as i32,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Draft {
    pub id: i32,
    pub title: String,
    pub version: i32,
    pub items: Vec<Item>,
}

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct Item {
    id: i32,
    source: Option<String>,
    stem: Option<String>,
}

pub(crate) async fn list<'e>(
    db: impl PgExecutor<'e>,
    account: &Account,
) -> Result<Vec<Summary>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, cardinality(question_ids) AS question_count FROM paper_drafts
         WHERE owner_issuer = $1 AND owner_subject = $2 ORDER BY updated_at DESC, id DESC",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .fetch_all(db)
    .await
}

pub(crate) async fn create(
    conn: &mut PgConnection,
    account: &Account,
    title: &str,
    ids: &[i32],
) -> Result<Summary, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO paper_drafts (owner_issuer, owner_subject, title, question_ids)
         VALUES ($1, $2, $3, $4) RETURNING id, title, cardinality(question_ids) AS question_count",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(title)
    .bind(ids)
    .fetch_one(conn)
    .await
}

pub(crate) async fn get(
    conn: &mut PgConnection,
    account: &Account,
    id: i32,
    lock: bool,
) -> Result<Option<Row>, sqlx::Error> {
    let query = if lock {
        "SELECT id, title, question_ids, version FROM paper_drafts WHERE owner_issuer = $1 AND owner_subject = $2 AND id = $3 FOR UPDATE"
    } else {
        "SELECT id, title, question_ids, version FROM paper_drafts WHERE owner_issuer = $1 AND owner_subject = $2 AND id = $3"
    };
    sqlx::query_as(query)
        .bind(&account.issuer)
        .bind(&account.subject)
        .bind(id)
        .fetch_optional(conn)
        .await
}

pub(crate) async fn detail(conn: &mut PgConnection, draft: Row) -> Result<Draft, sqlx::Error> {
    let items = sqlx::query_as(
        "SELECT choice.id, q.source, q.stem FROM unnest($1::integer[]) WITH ORDINALITY AS choice(id, position)
         LEFT JOIN questions AS q ON q.id = choice.id AND q.deleted_at IS NULL ORDER BY choice.position",
    ).bind(&draft.question_ids).fetch_all(conn).await?;
    Ok(Draft {
        id: draft.id,
        title: draft.title,
        version: draft.version,
        items,
    })
}

pub(crate) async fn update(
    conn: &mut PgConnection,
    draft: &Row,
    title: &str,
    ids: &[i32],
) -> Result<Row, sqlx::Error> {
    sqlx::query_as(
        "UPDATE paper_drafts SET title = $2, question_ids = $3, version = version + 1, updated_at = now()
         WHERE id = $1 RETURNING id, title, question_ids, version",
    ).bind(draft.id).bind(title).bind(ids).fetch_one(conn).await
}

pub(crate) async fn delete(conn: &mut PgConnection, draft: &Row) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM paper_drafts WHERE id = $1")
        .bind(draft.id)
        .execute(conn)
        .await?;
    Ok(())
}

pub(crate) async fn available(conn: &mut PgConnection, ids: &[i32]) -> Result<bool, sqlx::Error> {
    if ids.is_empty() {
        return Ok(true);
    }
    let found: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM questions WHERE deleted_at IS NULL AND id = ANY($1)",
    )
    .bind(ids)
    .fetch_one(conn)
    .await?;
    Ok(found == ids.len() as i64)
}

pub(crate) fn merge(existing: &[i32], added: &[i32], whole_paper: bool) -> Option<Vec<i32>> {
    let merged = if whole_paper {
        existing
            .iter()
            .filter(|id| !added.contains(id))
            .chain(added)
            .copied()
            .collect::<Vec<_>>()
    } else {
        existing
            .iter()
            .chain(added.iter().filter(|id| !existing.contains(id)))
            .copied()
            .collect()
    };
    (merged.len() <= MAX_QUESTIONS).then_some(merged)
}
