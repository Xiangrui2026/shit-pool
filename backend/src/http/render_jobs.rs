use std::io;

use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sqlx::PgExecutor;

use super::{AppState, Page, PageQuery, error::ApiError};
use crate::{
    identity::Account,
    questions,
    render_jobs::{self, Artifact, JobStatus, RetryResult, Snapshot, Submission},
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/render-jobs",
            get(history).post(submit).layer(DefaultBodyLimit::max(4096)),
        )
        .route("/api/render-jobs/{id}", get(status))
        .route("/api/render-jobs/{id}/retry", post(retry))
        .route("/api/render-jobs/{id}/files/{kind}", get(download))
}

async fn submit(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Json(submission): Json<Submission>,
) -> Result<impl IntoResponse, ApiError> {
    let submission = validate_submission(submission)?;
    if state.render.is_none() {
        return Err(disabled());
    }
    let pool = state.pool()?;
    let snapshot = snapshot(pool, submission).await?;
    let id = render_jobs::new_id().map_err(|_| storage_error())?;
    let job = render_jobs::enqueue(pool, &id, snapshot, &account)
        .await?
        .ok_or_else(queue_full)?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

pub(super) async fn snapshot<'e>(
    db: impl PgExecutor<'e>,
    submission: Submission,
) -> Result<Snapshot, ApiError> {
    let questions = questions::render_selection(db, &submission.question_ids).await?;
    if questions.len() != submission.question_ids.len() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "paper_question_unavailable",
        ));
    }
    Ok(Snapshot {
        title: submission.title,
        template: submission.template,
        questions,
    })
}

pub(super) fn validate_submission(submission: Submission) -> Result<Submission, ApiError> {
    submission
        .validated()
        .map_err(|code| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code))
}

async fn history(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Page<JobStatus>>, ApiError> {
    let rows = render_jobs::history(
        state.pool()?,
        &account,
        Page::<JobStatus>::offset(page),
        Page::<JobStatus>::SIZE + 1,
    )
    .await?;
    Ok(Json(Page::from_rows(rows)))
}

async fn retry(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(original): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    if !render_jobs::valid_id(&original) {
        return Err(not_found());
    }
    if state.render.is_none() {
        return Err(disabled());
    }
    let id = render_jobs::new_id().map_err(|_| storage_error())?;
    match render_jobs::retry(state.pool()?, &original, &id, &account).await? {
        RetryResult::Ready(job) => Ok((StatusCode::ACCEPTED, Json(job))),
        RetryResult::NotFound => Err(not_found()),
        RetryResult::NotReady => Err(ApiError::new(
            StatusCode::CONFLICT,
            "render_retry_not_ready",
        )),
        RetryResult::QueueFull => Err(queue_full()),
    }
}

async fn status(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(find(&state, &id, &account).await?))
}

async fn download(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path((id, kind)): Path<(String, Artifact)>,
) -> Result<Response, ApiError> {
    let job = find(&state, &id, &account).await?;
    if job.status == "expired" {
        return Err(ApiError::new(StatusCode::GONE, "render_file_expired"));
    }
    if job.status != "completed" || matches!(kind, Artifact::Answers) && !job.has_answers {
        return Err(not_found());
    }
    let store = state.render.ok_or_else(disabled)?;
    let bytes = tokio::task::spawn_blocking(move || store.read(&id, kind))
        .await
        .map_err(|_| storage_error())?
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => not_found(),
            _ => storage_error(),
        })?;
    let name = format!("attachment; filename=\"paper-{}.pdf\"", kind.name());
    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::CONTENT_DISPOSITION, name.as_str()),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

async fn find(state: &AppState, id: &str, account: &Account) -> Result<JobStatus, ApiError> {
    if !render_jobs::valid_id(id) {
        return Err(not_found());
    }
    if state.render.is_none() {
        return Err(disabled());
    }
    render_jobs::status(state.pool()?, id, account)
        .await?
        .ok_or_else(not_found)
}

fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "render_job_not_found")
}

pub(super) fn disabled() -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "render_disabled")
}

pub(super) fn storage_error() -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "render_storage_error")
}

pub(super) fn queue_full() -> ApiError {
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, "render_queue_full")
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    use super::*;
    use crate::{
        http::{auth, router},
        identity::Provider,
        images::ImageStore,
        storage::LocalFileStore,
    };

    #[tokio::test]
    async fn compose_routes_require_a_user_session_even_with_an_admin_key() {
        let dir = tempfile::tempdir().unwrap();
        let app = router(
            None,
            ImageStore::new(LocalFileStore::new(dir.path().into())),
            None,
            Some(auth::TEST_KEY.into()),
            Some(
                Provider::new(
                    "https://iam.example.test/realms/example".into(),
                    "https://shiku.example.test".into(),
                    "test-shiku".into(),
                    "test-secret".into(),
                )
                .unwrap(),
            ),
        );
        for (method, path) in [
            ("POST", "/api/render-jobs"),
            ("GET", "/api/render-jobs/not-an-id"),
            ("GET", "/api/render-jobs/not-an-id/files/questions"),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header(header::AUTHORIZATION, auth::test_authorization())
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            let body = to_bytes(response.into_body(), 1024).await.unwrap();
            assert_eq!(body.as_ref(), br#"{"error":"compose_login_required"}"#);
        }
        let response = app
            .oneshot(
                Request::get("/api/compose-auth/session")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(body.as_ref(), br#"{"authenticated":false,"enabled":true}"#);
    }
}
