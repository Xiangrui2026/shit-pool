use std::collections::BTreeSet;

use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::{AppState, error::ApiError, render_jobs as render_http};
use crate::{
    identity::Account,
    paper_drafts::{self, Draft, Row, Summary},
    render_jobs::{self, JobStatus, Submission, Template},
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/compose-drafts", get(list).post(create))
        .route(
            "/api/compose-drafts/{id}",
            get(get_draft).patch(update).delete(remove),
        )
        .route("/api/compose-drafts/{id}/questions", post(add))
        .route("/api/compose-drafts/{id}/render", post(render))
        .layer(DefaultBodyLimit::max(4096))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewDraft {
    title: String,
    #[serde(default)]
    question_ids: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddQuestions {
    question_ids: Vec<i32>,
    source_title: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftPatch {
    version: i32,
    title: Option<String>,
    question_ids: Option<Vec<i32>>,
}

#[derive(Deserialize)]
struct Revision {
    version: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenderDraft {
    version: i32,
    title: String,
}

#[derive(Serialize)]
struct RenderedDraft {
    job: JobStatus,
    draft: Draft,
}

async fn list(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
) -> Result<Json<Vec<Summary>>, ApiError> {
    Ok(Json(paper_drafts::list(state.pool()?, &account).await?))
}

async fn create(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Json(input): Json<NewDraft>,
) -> Result<(StatusCode, Json<Summary>), ApiError> {
    let title = validated_title(&input.title)?;
    validate_ids(&input.question_ids)?;
    let mut tx = state.pool()?.begin().await?;
    verify_available(&mut tx, &input.question_ids).await?;
    let draft = paper_drafts::create(&mut tx, &account, title, &input.question_ids).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(draft)))
}

async fn get_draft(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(id): Path<i32>,
) -> Result<Json<Draft>, ApiError> {
    let mut conn = state.pool()?.acquire().await?;
    let row = paper_drafts::get(&mut conn, &account, id, false)
        .await?
        .ok_or_else(not_found)?;
    Ok(Json(paper_drafts::detail(&mut conn, row).await?))
}

async fn add(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(id): Path<i32>,
    Json(input): Json<AddQuestions>,
) -> Result<Json<Summary>, ApiError> {
    validate_ids(&input.question_ids)?;
    if input.question_ids.is_empty() {
        return Err(invalid_ids());
    }
    let source = input
        .source_title
        .as_deref()
        .map(validated_title)
        .transpose()?;
    let mut tx = state.pool()?.begin().await?;
    let row = locked(&mut tx, &account, id, None).await?;
    verify_available(&mut tx, &input.question_ids).await?;
    let ids = paper_drafts::merge(&row.question_ids, &input.question_ids, source.is_some())
        .ok_or_else(draft_full)?;
    let title = if row.title.is_empty() {
        source.unwrap_or(&row.title)
    } else {
        &row.title
    };
    let result = if ids == row.question_ids && title == row.title {
        row.summary()
    } else {
        paper_drafts::update(&mut tx, &row, title, &ids)
            .await?
            .summary()
    };
    tx.commit().await?;
    Ok(Json(result))
}

async fn update(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(id): Path<i32>,
    Json(input): Json<DraftPatch>,
) -> Result<Json<Draft>, ApiError> {
    let title = input.title.as_deref().map(validated_title).transpose()?;
    let mut tx = state.pool()?.begin().await?;
    let row = locked(&mut tx, &account, id, Some(input.version)).await?;
    let ids = input.question_ids.as_deref().unwrap_or(&row.question_ids);
    validate_ids(ids)?;
    if ids.iter().any(|id| !row.question_ids.contains(id)) {
        return Err(invalid_ids());
    }
    let title = title.unwrap_or(&row.title);
    let draft = if ids == row.question_ids && title == row.title {
        row
    } else {
        paper_drafts::update(&mut tx, &row, title, ids).await?
    };
    let result = paper_drafts::detail(&mut tx, draft).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn remove(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(id): Path<i32>,
    Query(query): Query<Revision>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.pool()?.begin().await?;
    let row = locked(&mut tx, &account, id, Some(query.version)).await?;
    paper_drafts::delete(&mut tx, &row).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn render(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(draft_id): Path<i32>,
    Json(input): Json<RenderDraft>,
) -> Result<(StatusCode, Json<RenderedDraft>), ApiError> {
    if state.render.is_none() {
        return Err(render_http::disabled());
    }
    let mut tx = state.pool()?.begin().await?;
    let row = locked(&mut tx, &account, draft_id, Some(input.version)).await?;
    let submission = render_http::validate_submission(Submission {
        title: input.title,
        question_ids: row.question_ids.clone(),
        template: Template::Ccho,
    })?;
    let snapshot = render_http::snapshot(&mut *tx, submission).await?;
    let title = snapshot.title.clone();
    let id = render_jobs::new_id().map_err(|_| render_http::storage_error())?;
    let job = render_jobs::enqueue_in(&mut tx, &id, snapshot, &account)
        .await?
        .ok_or_else(render_http::queue_full)?;
    let cleared = paper_drafts::update(&mut tx, &row, &title, &[]).await?;
    tx.commit().await?;
    let draft = Draft {
        id: cleared.id,
        title: cleared.title,
        version: cleared.version,
        items: Vec::new(),
    };
    Ok((StatusCode::ACCEPTED, Json(RenderedDraft { job, draft })))
}

async fn locked(
    conn: &mut PgConnection,
    account: &Account,
    id: i32,
    version: Option<i32>,
) -> Result<Row, ApiError> {
    let row = paper_drafts::get(conn, account, id, true)
        .await?
        .ok_or_else(not_found)?;
    if version.is_some_and(|version| version != row.version) {
        return Err(ApiError::new(StatusCode::CONFLICT, "draft_changed"));
    }
    Ok(row)
}

fn validated_title(title: &str) -> Result<&str, ApiError> {
    let title = title.trim();
    if title.chars().count() > 120 || title.chars().any(char::is_control) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_paper_title",
        ));
    }
    Ok(title)
}

fn validate_ids(ids: &[i32]) -> Result<(), ApiError> {
    if ids.len() > render_jobs::MAX_QUESTIONS {
        return Err(draft_full());
    }
    if ids.iter().any(|id| *id <= 0) || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
        return Err(invalid_ids());
    }
    Ok(())
}

async fn verify_available(conn: &mut PgConnection, ids: &[i32]) -> Result<(), ApiError> {
    if !paper_drafts::available(conn, ids).await? {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "paper_question_unavailable",
        ));
    }
    Ok(())
}

fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "draft_not_found")
}

fn draft_full() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "draft_full")
}

fn invalid_ids() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_paper_questions")
}
