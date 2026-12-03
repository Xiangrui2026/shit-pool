use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use subtle::ConstantTimeEq;

use super::{AppState, error::ApiError, site_auth};
use crate::{access_tokens, identity::Account};

pub(super) async fn require_admin(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let Some(token) = bearer(request.headers()) else {
        return Ok(unauthorized());
    };
    if legacy_key(&state, token) {
        return Ok(next.run(request).await);
    }
    let Some(owner) = token_owner(&state, token).await? else {
        return Ok(unauthorized());
    };
    let unavailable = || {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "admin_authorization_unavailable",
        )
    };
    let directory = state
        .identity
        .as_ref()
        .and_then(|provider| provider.directory.as_ref())
        .ok_or_else(unavailable)?;
    if !directory
        .admin_allowed(&owner)
        .await
        .map_err(|_| unavailable())?
    {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "access_token_read_only",
        ));
    }
    Ok(next.run(request).await)
}

pub(super) async fn optional_token(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let Some(token) = bearer(request.headers()).filter(|key| access_tokens::is_access_token(key))
    else {
        return Ok(next.run(request).await);
    };
    if !legacy_key(&state, token) && token_owner(&state, token).await?.is_none() {
        return Ok(unauthorized());
    }
    Ok(site_auth::uncached(next.run(request).await))
}

pub(super) async fn require_user_or_token(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !request.headers().contains_key(header::AUTHORIZATION) {
        return site_auth::require_user(State(state), request, next).await;
    }
    let Some(token) =
        bearer(request.headers()).filter(|token| access_tokens::is_access_token(token))
    else {
        return Ok(unauthorized());
    };
    if token_owner(&state, token).await?.is_none() {
        return Ok(unauthorized());
    }
    Ok(site_auth::uncached(next.run(request).await))
}

async fn token_owner(state: &AppState, token: &str) -> Result<Option<Account>, ApiError> {
    let (Some(pool), Some(provider)) = (&state.database, &state.identity) else {
        return Ok(None);
    };
    Ok(access_tokens::authenticate(pool, token)
        .await?
        .filter(|owner| provider.accepts(owner)))
}

fn legacy_key(state: &AppState, token: &str) -> bool {
    state
        .admin_key
        .as_ref()
        .is_some_and(|key| bool::from(token.as_bytes().ct_eq(key.as_bytes())))
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, token)| token)
}

fn unauthorized() -> Response {
    (
        [(header::WWW_AUTHENTICATE, "Bearer")],
        ApiError::new(StatusCode::UNAUTHORIZED, "unauthorized"),
    )
        .into_response()
}

#[cfg(test)]
pub(super) const TEST_KEY: &str = "test-only-key-for-admin-route-tests";

#[cfg(test)]
pub(super) fn test_authorization() -> String {
    format!("Bearer {TEST_KEY}")
}
