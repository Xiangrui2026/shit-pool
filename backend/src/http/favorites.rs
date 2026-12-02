use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    routing::{get, patch, put},
};
use serde::Deserialize;

use super::{AppState, Page, PageQuery, error::ApiError};
use crate::{
    favorites::{self, Change, Folder, SavedQuestion},
    identity::Account,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/me/folders", get(list).post(create))
        .route("/api/me/folders/{folder}", patch(rename).delete(delete))
        .route("/api/me/folders/{folder}/questions", get(questions))
        .route(
            "/api/me/folders/{folder}/questions/{question}",
            put(save).delete(remove),
        )
        .layer(DefaultBodyLimit::max(2048))
}

#[derive(Deserialize)]
struct FolderQuery {
    question_id: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewFolder {
    name: String,
    parent_id: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: String,
}

async fn list(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Query(query): Query<FolderQuery>,
) -> Result<Json<Vec<Folder>>, ApiError> {
    Ok(Json(
        favorites::folders(state.pool()?, &account, query.question_id).await?,
    ))
}

async fn create(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Json(input): Json<NewFolder>,
) -> Result<(StatusCode, Json<Folder>), ApiError> {
    let name = validated_name(&input.name)?;
    if input.parent_id.is_none() && name == "错题集" {
        return Err(duplicate());
    }
    let folder = favorites::create(state.pool()?, &account, input.parent_id, name)
        .await
        .map_err(folder_error)?
        .ok_or_else(not_found)?;
    Ok((StatusCode::CREATED, Json(folder)))
}

async fn rename(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(folder): Path<i32>,
    Json(input): Json<Name>,
) -> Result<StatusCode, ApiError> {
    let name = validated_name(&input.name)?;
    changed(
        favorites::rename(state.pool()?, &account, folder, name)
            .await
            .map_err(folder_error)?,
    )
}

async fn delete(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(folder): Path<i32>,
) -> Result<StatusCode, ApiError> {
    changed(favorites::delete(state.pool()?, &account, folder).await?)
}

async fn questions(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(folder): Path<i32>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Page<SavedQuestion>>, ApiError> {
    let rows = favorites::questions(
        state.pool()?,
        &account,
        folder,
        Page::<SavedQuestion>::offset(page),
        Page::<SavedQuestion>::SIZE + 1,
    )
    .await?
    .ok_or_else(not_found)?;
    Ok(Json(Page::from_rows(rows)))
}

async fn save(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path((folder, question)): Path<(i32, i32)>,
) -> Result<StatusCode, ApiError> {
    changed(favorites::set_question(state.pool()?, &account, folder, question, true).await?)
}

async fn remove(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path((folder, question)): Path<(i32, i32)>,
) -> Result<StatusCode, ApiError> {
    changed(favorites::set_question(state.pool()?, &account, folder, question, false).await?)
}

fn validated_name(name: &str) -> Result<&str, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_folder_name",
        ));
    }
    Ok(name)
}

fn changed(outcome: Change) -> Result<StatusCode, ApiError> {
    match outcome {
        Change::Done => Ok(StatusCode::NO_CONTENT),
        Change::NotFound => Err(not_found()),
        Change::Fixed => Err(ApiError::new(StatusCode::CONFLICT, "fixed_folder")),
        Change::NotEmpty => Err(ApiError::new(StatusCode::CONFLICT, "folder_not_empty")),
    }
}

fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "favorite_not_found")
}

fn duplicate() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "folder_name_taken")
}

fn folder_error(error: sqlx::Error) -> ApiError {
    match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => duplicate(),
        _ => error.into(),
    }
}
