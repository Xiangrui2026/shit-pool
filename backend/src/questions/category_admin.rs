use sqlx::PgPool;

use super::{Category, repository};

pub(crate) fn valid_name(name: String) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && !name.contains('\0') && name.chars().count() <= 120)
        .then(|| name.to_owned())
}

pub(crate) async fn create(pool: &PgPool, name: &str) -> Result<Category, sqlx::Error> {
    let id: i32 = sqlx::query_scalar("INSERT INTO categories (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await?;
    repository::category(pool, id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

pub(crate) async fn rename(
    pool: &PgPool,
    id: i32,
    name: &str,
) -> Result<Option<Category>, sqlx::Error> {
    let updated: Option<i32> =
        sqlx::query_scalar("UPDATE categories SET name = $2 WHERE id = $1 RETURNING id")
            .bind(id)
            .bind(name)
            .fetch_optional(pool)
            .await?;
    match updated {
        Some(id) => repository::category(pool, id).await,
        None => Ok(None),
    }
}

pub(crate) enum DeleteResult {
    Deleted,
    NotFound,
    NotEmpty,
}

pub(crate) async fn delete(pool: &PgPool, id: i32) -> Result<DeleteResult, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let found: Option<i32> =
        sqlx::query_scalar("SELECT id FROM categories WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if found.is_none() {
        return Ok(DeleteResult::NotFound);
    }
    let occupied: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM questions WHERE category_id = $1)")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if occupied {
        return Ok(DeleteResult::NotEmpty);
    }
    sqlx::query("DELETE FROM categories WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(DeleteResult::Deleted)
}

#[cfg(test)]
mod tests {
    use super::valid_name;

    #[test]
    fn category_names_are_trimmed_and_bounded() {
        assert_eq!(
            valid_name(" 数学-分析学 ".into()).as_deref(),
            Some("数学-分析学")
        );
        assert!(valid_name(" ".into()).is_none());
        assert!(valid_name("x".repeat(121)).is_none());
    }
}
