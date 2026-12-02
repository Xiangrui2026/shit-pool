use serde::Serialize;
use sqlx::{PgConnection, PgPool};

use crate::identity::Account;

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct Folder {
    id: i32,
    parent_id: Option<i32>,
    name: String,
    fixed: bool,
    saved: bool,
}

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct SavedQuestion {
    id: i32,
    source: Option<String>,
    stem: Option<String>,
}

pub(crate) enum Change {
    Done,
    NotFound,
    Fixed,
    NotEmpty,
}

pub(crate) async fn folders(
    pool: &PgPool,
    account: &Account,
    question: Option<i32>,
) -> Result<Vec<Folder>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    // A read only creates the fixed folder when the account first uses favorites.
    sqlx::query(
        "INSERT INTO favorite_folders (owner_issuer, owner_subject, name, fixed)
         SELECT $1, $2, '错题集', true
         WHERE NOT EXISTS (
             SELECT 1 FROM favorite_folders WHERE owner_issuer = $1 AND owner_subject = $2 AND fixed
         )
         ON CONFLICT DO NOTHING",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .execute(&mut *conn)
    .await?;
    sqlx::query_as(
        "SELECT f.id, f.parent_id, f.name, f.fixed, saved.question_id IS NOT NULL AS saved
         FROM favorite_folders AS f
         LEFT JOIN favorite_questions AS saved ON saved.folder_id = f.id AND saved.question_id = $3
         WHERE f.owner_issuer = $1 AND f.owner_subject = $2
         ORDER BY f.fixed DESC, f.name, f.id",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(question)
    .fetch_all(&mut *conn)
    .await
}

pub(crate) async fn create(
    pool: &PgPool,
    account: &Account,
    parent: Option<i32>,
    name: &str,
) -> Result<Option<Folder>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if let Some(parent) = parent
        && !lock_folder(&mut tx, account, parent).await?
    {
        return Ok(None);
    }
    let folder = sqlx::query_as(
        "INSERT INTO favorite_folders (owner_issuer, owner_subject, parent_id, name)
         VALUES ($1, $2, $3, $4) RETURNING id, parent_id, name, fixed, false AS saved",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(parent)
    .bind(name)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(folder))
}

pub(crate) async fn rename(
    pool: &PgPool,
    account: &Account,
    id: i32,
    name: &str,
) -> Result<Change, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let Some((fixed, parent)): Option<(bool, Option<i32>)> = sqlx::query_as(
        "SELECT fixed, parent_id FROM favorite_folders
         WHERE owner_issuer = $1 AND owner_subject = $2 AND id = $3 FOR UPDATE",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(Change::NotFound);
    };
    if fixed || (parent.is_none() && name == "错题集") {
        return Ok(Change::Fixed);
    }
    sqlx::query("UPDATE favorite_folders SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Change::Done)
}

pub(crate) async fn delete(
    pool: &PgPool,
    account: &Account,
    id: i32,
) -> Result<Change, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let Some(fixed): Option<bool> = sqlx::query_scalar(
        "SELECT fixed FROM favorite_folders
         WHERE owner_issuer = $1 AND owner_subject = $2 AND id = $3 FOR UPDATE",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(Change::NotFound);
    };
    if fixed {
        return Ok(Change::Fixed);
    }
    let result = sqlx::query(
        "DELETE FROM favorite_folders WHERE id = $3
           AND NOT EXISTS (SELECT 1 FROM favorite_folders
                           WHERE owner_issuer = $1 AND owner_subject = $2 AND parent_id = $3)
           AND NOT EXISTS (SELECT 1 FROM favorite_questions WHERE folder_id = $3)",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(if result.rows_affected() == 1 {
        Change::Done
    } else {
        Change::NotEmpty
    })
}

pub(crate) async fn questions(
    pool: &PgPool,
    account: &Account,
    folder: i32,
    offset: i64,
    limit: i64,
) -> Result<Option<Vec<SavedQuestion>>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if !lock_folder(&mut tx, account, folder).await? {
        return Ok(None);
    }
    let rows = sqlx::query_as(
        "SELECT saved.question_id AS id, q.source, q.stem
         FROM favorite_questions AS saved
         LEFT JOIN questions AS q ON q.id = saved.question_id AND q.deleted_at IS NULL
         WHERE saved.folder_id = $1 ORDER BY saved.question_id DESC LIMIT $2 OFFSET $3",
    )
    .bind(folder)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(rows))
}

pub(crate) async fn set_question(
    pool: &PgPool,
    account: &Account,
    folder: i32,
    question: i32,
    saved: bool,
) -> Result<Change, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if !lock_folder(&mut tx, account, folder).await? {
        return Ok(Change::NotFound);
    }
    if saved {
        let found: Option<i32> = sqlx::query_scalar(
            "INSERT INTO favorite_questions (folder_id, question_id)
             SELECT $1, id FROM questions WHERE id = $2 AND deleted_at IS NULL
             ON CONFLICT (folder_id, question_id) DO UPDATE SET question_id = EXCLUDED.question_id
             RETURNING question_id",
        )
        .bind(folder)
        .bind(question)
        .fetch_optional(&mut *tx)
        .await?;
        if found.is_none() {
            return Ok(Change::NotFound);
        }
    } else {
        sqlx::query("DELETE FROM favorite_questions WHERE folder_id = $1 AND question_id = $2")
            .bind(folder)
            .bind(question)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Change::Done)
}

async fn lock_folder(
    conn: &mut PgConnection,
    account: &Account,
    folder: i32,
) -> Result<bool, sqlx::Error> {
    let id: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM favorite_folders WHERE owner_issuer = $1 AND owner_subject = $2 AND id = $3 FOR KEY SHARE",
    )
    .bind(&account.issuer).bind(&account.subject).bind(folder)
    .fetch_optional(conn).await?;
    Ok(id.is_some())
}
