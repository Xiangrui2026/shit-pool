use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    routing::{delete, get},
};
use serde::Deserialize;

use super::{AppState, Page, PageQuery, error::ApiError};
use crate::{
    access_tokens::{self, AccessToken, IssuedToken},
    identity::{self, Account},
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/me/access-tokens", get(list).post(issue))
        .route("/api/me/access-tokens/{id}", delete(revoke))
        .layer(DefaultBodyLimit::max(2048))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    name: String,
    days: i32,
}

async fn list(
    State(state): State<AppState>,
    Extension(owner): Extension<Account>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Page<AccessToken>>, ApiError> {
    let rows = access_tokens::list(
        state.pool()?,
        &owner,
        Page::<AccessToken>::offset(page),
        Page::<AccessToken>::SIZE + 1,
    )
    .await?;
    Ok(Json(Page::from_rows(rows)))
}

async fn issue(
    State(state): State<AppState>,
    Extension(owner): Extension<Account>,
    Json(input): Json<Issue>,
) -> Result<(StatusCode, Json<IssuedToken>), ApiError> {
    let name = input.name.trim();
    if name.is_empty()
        || name.chars().count() > 80
        || name.chars().any(char::is_control)
        || !matches!(input.days, 7 | 30 | 90)
    {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_access_token",
        ));
    }
    let secret = identity::random_token().map_err(|_| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "token_generation_unavailable",
        )
    })?;
    let token = access_tokens::issue(state.pool()?, &owner, name, input.days, secret).await?;
    Ok((StatusCode::CREATED, Json(token)))
}

async fn revoke(
    State(state): State<AppState>,
    Extension(owner): Extension<Account>,
    Path(id): Path<i32>,
) -> Result<StatusCode, ApiError> {
    if !access_tokens::revoke(state.pool()?, &owner, id).await? {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "access_token_not_found",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}
