use std::collections::HashMap;

use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State, multipart::Field},
    http::StatusCode,
    routing::{delete, get},
};
use serde::Serialize;
use tokio::sync::Semaphore;

use super::{AppState, Page, PageQuery, error::ApiError, images::map_image_error};
use crate::{
    identity::Account,
    images::{ImageStore, MAX_IMAGE_SIZE, PreparedImage},
    questions::{
        self,
        contribution_latex::{self, MAX_MARKDOWN_BYTES},
        contributions::{self, Contribution},
    },
};

const MAX_ATTACHMENTS: usize = 6;
const MAX_ATTACHMENT_BYTES: usize = 16 * 1024 * 1024;
const MAX_FORM_BYTES: usize = MAX_ATTACHMENT_BYTES + 64 * 1024;
static IMAGE_WORKERS: Semaphore = Semaphore::const_new(2);

pub(super) fn member_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/me/questions/{question}/contributions",
            get(owned).post(create),
        )
        .route(
            "/api/me/questions/{question}/contributions/{id}",
            delete(remove),
        )
        .layer(DefaultBodyLimit::max(MAX_FORM_BYTES))
}

pub(super) fn admin_routes() -> Router<AppState> {
    Router::new().route("/api/admin/contributions", get(recent))
}

#[derive(Serialize)]
struct Saved {
    id: i32,
}

#[derive(Default)]
struct Submission {
    title: Option<String>,
    markdown: Option<String>,
    images: HashMap<String, Vec<u8>>,
}

impl Submission {
    async fn read(mut multipart: Multipart) -> Result<Self, ApiError> {
        let mut submission = Self::default();
        let mut bytes = 0;
        while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
            let name = field
                .name()
                .ok_or_else(|| invalid("invalid_contribution"))?
                .to_owned();
            match name.as_str() {
                "title" if submission.title.is_none() => {
                    submission.title = Some(text(field, 480).await?)
                }
                "markdown" if submission.markdown.is_none() => {
                    submission.markdown = Some(text(field, MAX_MARKDOWN_BYTES).await?)
                }
                key if key.starts_with("image-") && submission.images.len() < MAX_ATTACHMENTS => {
                    let key = &key["image-".len()..];
                    if key.len() != 32
                        || !key.bytes().all(|byte| byte.is_ascii_hexdigit())
                        || submission.images.contains_key(key)
                    {
                        return Err(invalid("invalid_contribution_image"));
                    }
                    let data = field_bytes(field, MAX_IMAGE_SIZE).await?;
                    bytes += data.len();
                    if bytes > MAX_ATTACHMENT_BYTES {
                        return Err(too_large());
                    }
                    submission.images.insert(key.to_owned(), data);
                }
                _ => return Err(invalid("invalid_contribution")),
            }
        }
        Ok(submission)
    }

    async fn prepare(self) -> Result<(String, String, Vec<PreparedImage>), ApiError> {
        let title =
            contributions::validate_title(self.title.unwrap_or_else(|| "贡献解答".to_owned()))
                .ok_or_else(|| invalid("invalid_solution_title"))?;
        let markdown = self
            .markdown
            .ok_or_else(|| invalid("invalid_solution_body"))?;
        let (body, images) = tokio::task::spawn_blocking(move || {
            let mut names = HashMap::new();
            let mut prepared = Vec::new();
            if !self.images.is_empty() {
                let _permit = IMAGE_WORKERS.try_acquire().map_err(|_| {
                    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "contribution_images_busy")
                })?;
                for (key, bytes) in self.images {
                    let image = ImageStore::prepare_public(&bytes).map_err(map_image_error)?;
                    names.insert(key, image.name.clone());
                    prepared.push(image);
                }
            }
            let body = contribution_latex::convert(&markdown, &names).map_err(invalid)?;
            Ok::<_, ApiError>((body, prepared))
        })
        .await
        .map_err(|_| ApiError::image_storage())??;
        Ok((title, body, images))
    }
}

async fn create(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(question): Path<i32>,
    multipart: Multipart,
) -> Result<(StatusCode, Json<Saved>), ApiError> {
    if question <= 0 {
        return Err(question_missing());
    }
    let pool = state.pool()?;
    let submission = Submission::read(multipart).await?;
    let (title, body, images) = submission.prepare().await?;
    let mut transaction = pool.begin().await?;
    if !questions::lock_question(&mut transaction, question).await? {
        return Err(question_missing());
    }
    if !images.is_empty() {
        let store = state.images;
        tokio::task::spawn_blocking(move || {
            for image in images {
                store.save_public(image)?;
            }
            Ok(())
        })
        .await
        .map_err(|_| ApiError::image_storage())?
        .map_err(map_image_error)?;
    }
    let id = contributions::publish(&mut transaction, question, &account, &title, &body).await?;
    transaction.commit().await?;
    Ok((StatusCode::CREATED, Json(Saved { id })))
}

async fn owned(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(question): Path<i32>,
) -> Result<Json<Vec<i32>>, ApiError> {
    Ok(Json(
        contributions::owned(state.pool()?, question, &account).await?,
    ))
}

async fn remove(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path((question, id)): Path<(i32, i32)>,
) -> Result<StatusCode, ApiError> {
    if !contributions::remove(state.pool()?, question, id, &account).await? {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "solution_not_found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn recent(
    State(state): State<AppState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Page<Contribution>>, ApiError> {
    let rows = contributions::recent(
        state.pool()?,
        Page::<Contribution>::offset(page),
        Page::<Contribution>::SIZE + 1,
    )
    .await?;
    Ok(Json(Page::from_rows(rows)))
}

async fn text(field: Field<'_>, limit: usize) -> Result<String, ApiError> {
    String::from_utf8(field_bytes(field, limit).await?).map_err(|_| invalid("invalid_contribution"))
}

async fn field_bytes(mut field: Field<'_>, limit: usize) -> Result<Vec<u8>, ApiError> {
    let mut contents = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
        if contents.len() + chunk.len() > limit {
            return Err(too_large());
        }
        contents.extend_from_slice(&chunk);
    }
    Ok(contents)
}

fn multipart_error(error: axum::extract::multipart::MultipartError) -> ApiError {
    ApiError::new(error.status(), "invalid_contribution")
}

fn too_large() -> ApiError {
    ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "contribution_too_large")
}

fn invalid(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code)
}

fn question_missing() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "question_not_found")
}
