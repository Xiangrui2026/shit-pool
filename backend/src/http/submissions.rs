use std::time::Duration;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use http_body_util::BodyExt;
use serde::{Deserialize, Serialize};
use tokio::{
    fs::File,
    io::{AsyncSeekExt, AsyncWriteExt},
    sync::Semaphore,
};

use crate::{
    images::mime_type,
    submissions::{self, PublishError, Review, Summary},
};

use super::{AppState, Page, PageQuery, error::ApiError};

static UPLOADS: Semaphore = Semaphore::const_new(2);

pub(super) fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/api/submissions", post(enqueue))
        .route("/api/submissions/{id}", get(status))
}

pub(super) fn admin_routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/submissions", get(list))
        .route("/api/admin/submissions/{id}", get(review))
        .route("/api/admin/submissions/{id}/images/{name}", get(image))
        .route("/api/admin/submissions/{id}/publish", post(publish))
        .route("/api/admin/submissions/{id}/reject", post(reject))
}

async fn enqueue(State(state): State<AppState>, request: Request) -> Result<Response, ApiError> {
    if request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        != Some("application/octet-stream")
    {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "expected_archive",
        ));
    }
    if request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok()?.parse::<u64>().ok())
        .is_some_and(|length| length > submissions::MAX_UPLOAD as u64)
    {
        return Err(archive_too_large());
    }
    let pool = state.pool()?;
    let _permit = UPLOADS.try_acquire().map_err(|_| queue_full())?;
    let data = tokio::time::timeout(
        Duration::from_secs(600),
        receive_archive(request.into_body()),
    )
    .await
    .map_err(|_| upload_timeout())??;
    let job = submissions::enqueue(pool, data)
        .await?
        .ok_or_else(queue_full)?;
    Ok((StatusCode::ACCEPTED, no_cache(), Json(job)).into_response())
}

async fn receive_archive(mut body: Body) -> Result<File, ApiError> {
    let mut file = File::from_std(tempfile::tempfile().map_err(archive_storage)?);
    let mut prefix = Vec::with_capacity(8);
    let mut length = 0usize;
    while let Some(frame) = tokio::time::timeout(Duration::from_secs(30), body.frame())
        .await
        .map_err(|_| upload_timeout())?
    {
        let frame = frame.map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "invalid_archive"))?;
        let Ok(chunk) = frame.into_data() else {
            continue;
        };
        length += chunk.len();
        if length > submissions::MAX_UPLOAD {
            return Err(archive_too_large());
        }
        if prefix.len() < 8 {
            prefix.extend_from_slice(&chunk[..chunk.len().min(8 - prefix.len())]);
            if prefix.len() == 8 && !submissions::supported(&prefix) {
                return Err(invalid_archive());
            }
        }
        file.write_all(&chunk).await.map_err(archive_storage)?;
    }
    if !submissions::supported(&prefix) {
        return Err(invalid_archive());
    }
    file.flush().await.map_err(archive_storage)?;
    file.rewind().await.map_err(archive_storage)?;
    Ok(file)
}

async fn status(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    valid_id(&id)?;
    let summary = submissions::status(state.pool()?, &id)
        .await?
        .ok_or_else(missing)?;
    Ok((no_cache(), Json(summary)).into_response())
}

#[derive(Deserialize)]
struct AdminQuery {
    page: Option<u32>,
    #[serde(default)]
    all: bool,
}

async fn list(
    State(state): State<AppState>,
    Query(query): Query<AdminQuery>,
) -> Result<Json<Page<Summary>>, ApiError> {
    let rows = submissions::list(
        state.pool()?,
        query.all,
        Page::<Summary>::offset(PageQuery { page: query.page }),
        Page::<Summary>::SIZE + 1,
    )
    .await?;
    Ok(Json(Page::from_rows(rows)))
}

async fn review(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Review>, ApiError> {
    valid_id(&id)?;
    Ok(Json(
        submissions::review(state.pool()?, &id)
            .await?
            .ok_or_else(missing)?,
    ))
}

async fn image(
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    valid_id(&id)?;
    let media = mime_type(&name).ok_or_else(missing)?;
    let data = submissions::image(state.pool()?, &id, &name)
        .await?
        .ok_or_else(missing)?;
    Ok((
        [
            (header::CONTENT_TYPE, media),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        data,
    )
        .into_response())
}

#[derive(Serialize)]
struct Published {
    published_ids: Vec<i32>,
}

async fn publish(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Published>, ApiError> {
    valid_id(&id)?;
    let published_ids = submissions::publish(state.pool()?, &id, state.images.clone())
        .await
        .map_err(|error| match error {
            PublishError::Database(error) => error.into(),
            PublishError::NotReviewable => not_reviewable(),
            PublishError::Duplicate => ApiError::new(StatusCode::CONFLICT, "duplicate_questions"),
            PublishError::ImageStorage => ApiError::image_storage(),
        })?;
    Ok(Json(Published { published_ids }))
}

async fn reject(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    valid_id(&id)?;
    if !submissions::reject(state.pool()?, &id).await? {
        return Err(not_reviewable());
    }
    Ok(StatusCode::NO_CONTENT)
}

fn valid_id(id: &str) -> Result<(), ApiError> {
    if crate::render_jobs::valid_id(id) {
        Ok(())
    } else {
        Err(missing())
    }
}

fn no_cache() -> [(header::HeaderName, &'static str); 1] {
    [(header::CACHE_CONTROL, "no-store")]
}

fn queue_full() -> ApiError {
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, "submissions_queue_full")
}

fn upload_timeout() -> ApiError {
    ApiError::new(StatusCode::REQUEST_TIMEOUT, "upload_timeout")
}

fn archive_too_large() -> ApiError {
    ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "archive_too_large")
}

fn invalid_archive() -> ApiError {
    ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "invalid_archive")
}

fn archive_storage(_: std::io::Error) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "archive_storage_error")
}

fn not_reviewable() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "submission_not_reviewable")
}

fn missing() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "submission_not_found")
}
