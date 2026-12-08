use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;

use super::{ApiError, AppState};
use crate::questions::{Category, category_admin};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CategoryInput {
    name: String,
}

pub(super) async fn create(
    State(state): State<AppState>,
    Json(input): Json<CategoryInput>,
) -> Result<(StatusCode, Json<Category>), ApiError> {
    let name = category_admin::valid_name(input.name)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "invalid_category"))?;
    let category = category_admin::create(state.pool()?, &name)
        .await
        .map_err(map_error)?;
    Ok((StatusCode::CREATED, Json(category)))
}

pub(super) async fn rename(
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(input): Json<CategoryInput>,
) -> Result<Json<Category>, ApiError> {
    let name = category_admin::valid_name(input.name)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "invalid_category"))?;
    let category = category_admin::rename(state.pool()?, id, &name)
        .await
        .map_err(map_error)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "category_not_found"))?;
    Ok(Json(category))
}

pub(super) async fn delete(
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Result<StatusCode, ApiError> {
    match category_admin::delete(state.pool()?, id)
        .await
        .map_err(map_error)?
    {
        category_admin::DeleteResult::Deleted => Ok(StatusCode::NO_CONTENT),
        category_admin::DeleteResult::NotFound => {
            Err(ApiError::new(StatusCode::NOT_FOUND, "category_not_found"))
        }
        category_admin::DeleteResult::NotEmpty => {
            Err(ApiError::new(StatusCode::CONFLICT, "category_not_empty"))
        }
    }
}

fn map_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(ref database) = error {
        if database.code().as_deref() == Some("23505") {
            return ApiError::new(StatusCode::CONFLICT, "category_name_taken");
        }
        if database.code().as_deref() == Some("23503") {
            return ApiError::new(StatusCode::CONFLICT, "category_not_empty");
        }
    }
    error.into()
}
