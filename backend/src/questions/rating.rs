use crate::identity::Account;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, QueryBuilder};

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Vote {
    Star,
    Dislike,
}

impl Vote {
    fn value(self) -> i16 {
        match self {
            Self::Star => 1,
            Self::Dislike => -1,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct QuestionScore {
    pub id: i32,
    pub score: i64,
    pub vote: Option<Vote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RankOrder {
    Good,
    Bad,
}

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct RankedQuestion {
    pub id: i32,
    pub category: String,
    pub source: String,
    pub stem: String,
    pub score: i64,
}

pub(crate) async fn rate(
    pool: &PgPool,
    id: i32,
    vote: Option<Vote>,
    account: &Account,
) -> Result<Option<QuestionScore>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let Some(score): Option<i64> = sqlx::query_scalar(
        "SELECT score FROM questions WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(None);
    };
    let previous: Option<i16> = sqlx::query_scalar(
        "SELECT vote FROM question_votes WHERE owner_issuer = $1 AND owner_subject = $2 AND question_id = $3",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let value = vote.map(Vote::value);
    let score = if previous == value {
        score
    } else {
        if let Some(value) = value {
            sqlx::query(
                "INSERT INTO question_votes (owner_issuer, owner_subject, question_id, vote)
                 VALUES ($1, $2, $3, $4)
                 ON CONFLICT (owner_issuer, owner_subject, question_id) DO UPDATE SET vote = EXCLUDED.vote",
            )
            .bind(&account.issuer).bind(&account.subject).bind(id).bind(value)
            .execute(&mut *tx).await?;
        } else {
            sqlx::query(
                "DELETE FROM question_votes WHERE owner_issuer = $1 AND owner_subject = $2 AND question_id = $3",
            )
            .bind(&account.issuer).bind(&account.subject).bind(id)
            .execute(&mut *tx).await?;
        }
        let delta = i64::from(value.unwrap_or(0) - previous.unwrap_or(0));
        sqlx::query_scalar("UPDATE questions SET score = score + $2 WHERE id = $1 RETURNING score")
            .bind(id)
            .bind(delta)
            .fetch_one(&mut *tx)
            .await?
    };
    tx.commit().await?;
    Ok(Some(QuestionScore { id, score, vote }))
}

pub(crate) async fn votes(
    pool: &PgPool,
    ids: &[i32],
    account: &Account,
) -> Result<std::collections::BTreeMap<i32, Vote>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (i32, i16)>(
        "SELECT question_id, vote FROM question_votes
         WHERE owner_issuer = $1 AND owner_subject = $2 AND question_id = ANY($3)",
    )
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, value)| {
            (
                id,
                if value == 1 {
                    Vote::Star
                } else {
                    Vote::Dislike
                },
            )
        })
        .collect())
}

pub(crate) async fn ranking(
    pool: &PgPool,
    order: RankOrder,
    tags: &[&str],
    match_all_tags: bool,
) -> Result<Vec<RankedQuestion>, sqlx::Error> {
    // Both directions use the same (score, id) index.
    let direction = match order {
        RankOrder::Good => " DESC",
        RankOrder::Bad => " ASC",
    };
    let mut query = QueryBuilder::new(
        "WITH ranked AS MATERIALIZED (
            SELECT id, score FROM questions WHERE deleted_at IS NULL",
    );
    if !tags.is_empty() {
        query
            .push(if match_all_tags {
                " AND string_to_array(tags, ',') @> "
            } else {
                " AND string_to_array(tags, ',') && "
            })
            .push_bind(tags)
            .push("::text[]");
    }
    query
        .push(" ORDER BY score")
        .push(direction)
        .push(", id")
        .push(direction)
        .push(
            " LIMIT 25
         )
         SELECT q.id, c.name AS category, q.source, q.stem, ranked.score
         FROM ranked
         JOIN questions AS q ON q.id = ranked.id
         JOIN categories AS c ON c.id = q.category_id
         ORDER BY ranked.score",
        )
        .push(direction)
        .push(", ranked.id")
        .push(direction);

    query.build_query_as().fetch_all(pool).await
}
