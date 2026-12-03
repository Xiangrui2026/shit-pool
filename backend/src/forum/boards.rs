use sqlx::PgPool;

use super::{Board, BoardInput};

pub(crate) async fn boards(pool: &PgPool) -> Result<Vec<Board>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, description, position, archived FROM forum_boards ORDER BY position, id",
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn save_board(
    pool: &PgPool,
    id: Option<i32>,
    input: BoardInput,
) -> Result<Option<Board>, sqlx::Error> {
    let statement = match id {
        Some(_) => "UPDATE forum_boards SET name = $1, description = $2, position = $3, archived = $4
                    WHERE id = $5 RETURNING id, name, description, position, archived",
        None => "INSERT INTO forum_boards (name, description, position, archived) VALUES ($1, $2, $3, $4)
                 RETURNING id, name, description, position, archived",
    };
    let query = sqlx::query_as(statement)
        .bind(input.name)
        .bind(input.description)
        .bind(input.position)
        .bind(input.archived);
    match id {
        Some(id) => query.bind(id).fetch_optional(pool).await,
        None => query.fetch_optional(pool).await,
    }
}
