use sqlx::{PgPool, Postgres, Transaction};

use super::{Error, Moderation, PostDetail, PostFilter, PostInput, PostSummary, Reply, Tag};
use crate::identity::Account;

pub(crate) async fn author(
    pool: &PgPool,
    post: i32,
    reply: Option<i32>,
) -> Result<Option<(String, String)>, sqlx::Error> {
    const POST: &str = "SELECT p.author_issuer, p.author_subject
                       FROM forum_posts p WHERE p.id = $1 AND NOT p.hidden AND p.deleted_at IS NULL";
    const REPLY: &str = "SELECT r.author_issuer, r.author_subject
                        FROM forum_replies r JOIN forum_posts p ON p.id = r.post_id
                        WHERE p.id = $1 AND r.id = $2 AND NOT p.hidden AND p.deleted_at IS NULL";
    match reply {
        Some(reply) => {
            sqlx::query_as(REPLY)
                .bind(post)
                .bind(reply)
                .fetch_optional(pool)
                .await
        }
        None => sqlx::query_as(POST).bind(post).fetch_optional(pool).await,
    }
}

pub(crate) async fn posts(
    pool: &PgPool,
    filter: PostFilter,
) -> Result<Vec<PostSummary>, sqlx::Error> {
    let pattern = filter.keyword.as_deref().map(literal_pattern);
    sqlx::query_as(
        "WITH page AS (
             SELECT p.id, p.board_id, p.author, p.title, left(p.body, 220) AS excerpt,
                    p.tags, p.active_at, p.locked, p.hidden
             FROM forum_posts p
             WHERE p.deleted_at IS NULL AND ($1 OR NOT p.hidden)
               AND ($2::int IS NULL OR p.board_id = $2)
               AND ($3::int IS NULL OR EXISTS (
                   SELECT 1 FROM forum_post_questions pq WHERE pq.post_id = p.id AND pq.question_id = $3
               ))
               AND ($4::text IS NULL OR ($5 AND p.title ILIKE $4) OR ($6 AND p.body ILIKE $4))
               AND (cardinality($7::text[]) = 0 OR
                   CASE WHEN $8 THEN p.tags @> $7 ELSE p.tags && $7 END)
               AND ($9::bool IS NULL OR p.hidden = $9)
             ORDER BY p.active_at DESC, p.id DESC LIMIT $10 OFFSET $11
         )
         SELECT p.id, p.board_id, b.name AS board, p.author, p.title, p.excerpt, p.tags,
                (extract(epoch FROM p.active_at) * 1000)::bigint AS active_at_ms, p.locked, p.hidden,
                (SELECT count(*) FROM forum_replies r WHERE r.post_id = p.id) AS reply_count
         FROM page p JOIN forum_boards b ON b.id = p.board_id
         ORDER BY p.active_at DESC, p.id DESC",
    )
    .bind(filter.admin)
    .bind(filter.board_id)
    .bind(filter.question_id)
    .bind(pattern)
    .bind(filter.scope.title())
    .bind(filter.scope.body())
    .bind(filter.tags)
    .bind(filter.all_tags)
    .bind(filter.hidden)
    .bind(filter.limit)
    .bind(filter.offset)
    .fetch_all(pool)
    .await
}

pub(crate) async fn tags(pool: &PgPool) -> Result<Vec<Tag>, sqlx::Error> {
    sqlx::query_as(
        "SELECT name, count(*) AS post_count
         FROM forum_posts p CROSS JOIN LATERAL unnest(p.tags) AS tag(name)
         WHERE NOT p.hidden AND p.deleted_at IS NULL
         GROUP BY name ORDER BY post_count DESC, name LIMIT 500",
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn detail(
    pool: &PgPool,
    id: i32,
    account: Option<&Account>,
    include_hidden: bool,
) -> Result<Option<PostDetail>, sqlx::Error> {
    sqlx::query_as(
        "SELECT p.id, p.board_id, b.name AS board, b.archived, p.author, p.title, p.body, p.tags,
                (extract(epoch FROM p.created_at) * 1000)::bigint AS created_at_ms, p.locked,
                COALESCE(p.author_issuer = $2 AND p.author_subject = $3, false) AS can_edit,
                COALESCE((
                    SELECT json_agg(json_build_object('id', pq.question_id, 'source', q.source,
                                                    'original_number', q.original_number) ORDER BY pq.position)
                    FROM forum_post_questions pq
                    LEFT JOIN questions q ON q.id = pq.question_id AND q.deleted_at IS NULL
                    WHERE pq.post_id = p.id
                ), '[]'::json) AS questions
         FROM forum_posts p JOIN forum_boards b ON b.id = p.board_id
         WHERE p.id = $1 AND ($4 OR NOT p.hidden) AND p.deleted_at IS NULL",
    )
    .bind(id)
    .bind(account.map(|user| &user.issuer))
    .bind(account.map(|user| &user.subject))
    .bind(include_hidden)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn save_post(
    pool: &PgPool,
    id: Option<i32>,
    account: &Account,
    input: PostInput,
) -> Result<i32, Error> {
    let mut tx = pool.begin().await?;
    if let Some(id) = id {
        let post = open_post(&mut tx, id).await?;
        if post.issuer != account.issuer || post.subject != account.subject {
            return Err(Error::Missing);
        }
        open_board(&mut tx, post.board_id).await?;
        if post.board_id != input.board_id {
            open_board(&mut tx, input.board_id).await?;
        }
    } else {
        open_board(&mut tx, input.board_id).await?;
    }
    let valid: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM questions q
         WHERE q.id = ANY($1) AND (q.deleted_at IS NULL OR EXISTS (
             SELECT 1 FROM forum_post_questions pq WHERE pq.post_id = $2 AND pq.question_id = q.id
         ))",
    )
    .bind(&input.question_ids)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if valid as usize != input.question_ids.len() {
        return Err(Error::InvalidQuestions);
    }

    let id = if let Some(id) = id {
        sqlx::query(
            "UPDATE forum_posts SET board_id = $1, title = $2, body = $3, tags = $4 WHERE id = $5",
        )
        .bind(input.board_id)
        .bind(input.title)
        .bind(input.body)
        .bind(input.tags)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM forum_post_questions WHERE post_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        id
    } else {
        sqlx::query_scalar(
            "INSERT INTO forum_posts (board_id, title, body, tags, author_issuer, author_subject, author)
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
        )
        .bind(input.board_id)
        .bind(input.title)
        .bind(input.body)
        .bind(input.tags)
        .bind(&account.issuer)
        .bind(&account.subject)
        .bind(display_name(account))
        .fetch_one(&mut *tx)
        .await?
    };
    sqlx::query(
        "INSERT INTO forum_post_questions (post_id, question_id, position)
         SELECT $1, q.id, q.position FROM unnest($2::int[]) WITH ORDINALITY AS q(id, position)",
    )
    .bind(id)
    .bind(input.question_ids)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

pub(crate) async fn delete_post(
    pool: &PgPool,
    id: i32,
    account: &Account,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE forum_posts SET deleted_at = now()
         WHERE id = $1 AND author_issuer = $2 AND author_subject = $3 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(&account.issuer)
    .bind(&account.subject)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub(crate) async fn replies(
    pool: &PgPool,
    id: i32,
    offset: i64,
    limit: i64,
) -> Result<Vec<Reply>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.id, r.author, r.body, (extract(epoch FROM r.created_at) * 1000)::bigint AS created_at_ms
         FROM forum_replies r JOIN forum_posts p ON p.id = r.post_id
         WHERE p.id = $1 AND NOT p.hidden AND p.deleted_at IS NULL
         ORDER BY r.id LIMIT $2 OFFSET $3",
    )
    .bind(id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

pub(crate) async fn reply(
    pool: &PgPool,
    id: i32,
    account: &Account,
    body: String,
) -> Result<Reply, Error> {
    let mut tx = pool.begin().await?;
    let post = open_post(&mut tx, id).await?;
    if post.locked {
        return Err(Error::RepliesClosed);
    }
    open_board(&mut tx, post.board_id).await?;
    let reply = sqlx::query_as(
        "INSERT INTO forum_replies (post_id, author, author_issuer, author_subject, body)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, author, body, (extract(epoch FROM created_at) * 1000)::bigint AS created_at_ms",
    )
    .bind(id)
    .bind(display_name(account))
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(body)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE forum_posts SET active_at = GREATEST(active_at, clock_timestamp()) WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(reply)
}

pub(crate) async fn moderate_post(pool: &PgPool, id: i32, input: Moderation) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    if let Some(board_id) = input.board_id {
        sqlx::query_scalar::<_, i32>(
            "SELECT id FROM forum_posts WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Missing)?;
        open_board(&mut tx, board_id).await?;
    }
    let result = sqlx::query(
        "UPDATE forum_posts SET board_id = COALESCE($1, board_id), hidden = COALESCE($2, hidden),
                                locked = COALESCE($3, locked)
         WHERE id = $4 AND deleted_at IS NULL",
    )
    .bind(input.board_id)
    .bind(input.hidden)
    .bind(input.locked)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(Error::Missing);
    }
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct LockedPost {
    board_id: i32,
    locked: bool,
    issuer: String,
    subject: String,
}

async fn open_post(tx: &mut Transaction<'_, Postgres>, id: i32) -> Result<LockedPost, Error> {
    sqlx::query_as(
        "SELECT board_id, locked, author_issuer AS issuer, author_subject AS subject
         FROM forum_posts WHERE id = $1 AND NOT hidden AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Error::Missing)
}

async fn open_board(tx: &mut Transaction<'_, Postgres>, id: i32) -> Result<(), Error> {
    let archived: Option<bool> =
        sqlx::query_scalar("SELECT archived FROM forum_boards WHERE id = $1 FOR SHARE")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    match archived {
        Some(false) => Ok(()),
        Some(true) => Err(Error::BoardClosed),
        None => Err(Error::Missing),
    }
}

fn display_name(account: &Account) -> &str {
    account.username.as_deref().unwrap_or("石库用户")
}

fn literal_pattern(keyword: &str) -> String {
    let mut pattern = String::from("%");
    for ch in keyword.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern.push('%');
    pattern
}
