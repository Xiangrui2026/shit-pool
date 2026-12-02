use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;

use super::{AppState, error::ApiError};
use crate::identity::{self, Account, Provider};

const COMPOSE: &str = "/compose";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/compose-auth/session", get(session))
        .route("/api/compose-auth/login", get(login))
        .route("/api/compose-auth/callback", get(callback))
        .route("/api/compose-auth/logout", post(logout))
}

pub(super) async fn require_account(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let provider = provider(&state)?;
    let account = account(&state, provider, request.headers())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "compose_login_required"))?;
    if request.method() == Method::POST {
        require_origin(provider, request.headers())?;
    }
    request.extensions_mut().insert(account);
    Ok(next.run(request).await)
}

async fn session(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let configured = state.identity.as_deref();
    let authenticated = match configured {
        Some(provider) => account(&state, provider, &headers).await?.is_some(),
        None => false,
    };
    Ok(uncached(Json(serde_json::json!({
        "enabled": configured.is_some(),
        "authenticated": authenticated,
    }))))
}

async fn login(State(state): State<AppState>) -> Result<Response, ApiError> {
    let provider = provider(&state)?;
    let pool = state.pool()?;
    let (url, attempt) = match provider.begin().await {
        Ok(login) => login,
        Err(()) => return Ok(uncached(Redirect::to("/compose?login=unavailable"))),
    };
    let browser = identity::random_token().map_err(|_| unavailable())?;
    identity::save_attempt(pool, &browser, attempt).await?;
    let mut response = uncached(Redirect::to(url.as_str()));
    set_cookie(&mut response, provider, "login", &browser, 300);
    Ok(response)
}

#[derive(Deserialize)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
}

async fn callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<Callback>,
) -> Result<Response, ApiError> {
    let provider = provider(&state)?;
    let pool = state.pool()?;
    let mut response = uncached(Redirect::to("/compose?login=failed"));
    set_cookie(&mut response, provider, "login", "", 0);
    let (Some(browser), Some(code), Some(returned_state)) =
        (cookie(&headers, provider, "login"), query.code, query.state)
    else {
        return Ok(response);
    };
    if code.is_empty() || code.len() > 4096 || returned_state.len() > 128 {
        return Ok(response);
    }
    let Some(attempt) = identity::consume_attempt(pool, browser, &returned_state).await? else {
        return Ok(response);
    };
    let Ok(account) = provider.verify(code, attempt).await else {
        return Ok(response);
    };
    let token = identity::random_token().map_err(|_| unavailable())?;
    identity::save_session(pool, &token, &account).await?;
    if let Some(previous) = cookie(&headers, provider, "session") {
        identity::forget_session(pool, previous).await?;
    }
    let mut response = uncached(Redirect::to(COMPOSE));
    set_cookie(&mut response, provider, "login", "", 0);
    set_cookie(&mut response, provider, "session", &token, 7200);
    Ok(response)
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let provider = provider(&state)?;
    require_origin(provider, &headers)?;
    if let Some(token) = cookie(&headers, provider, "session") {
        identity::forget_session(state.pool()?, token).await?;
    }
    let mut response = uncached(StatusCode::NO_CONTENT);
    set_cookie(&mut response, provider, "session", "", 0);
    Ok(response)
}

fn provider(state: &AppState) -> Result<&Provider, ApiError> {
    state.identity.as_deref().ok_or_else(unavailable)
}

async fn account(
    state: &AppState,
    provider: &Provider,
    headers: &HeaderMap,
) -> Result<Option<Account>, ApiError> {
    let Some(token) = cookie(headers, provider, "session") else {
        return Ok(None);
    };
    Ok(identity::session(state.pool()?, token)
        .await?
        .filter(|account| provider.accepts(account)))
}

fn require_origin(provider: &Provider, headers: &HeaderMap) -> Result<(), ApiError> {
    if headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        == Some(provider.origin.as_str())
    {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::FORBIDDEN, "invalid_origin"))
    }
}

fn cookie_name(provider: &Provider, kind: &str) -> String {
    let prefix = if provider.secure { "__Host-" } else { "" };
    format!("{prefix}shiku-compose-{kind}")
}

fn cookie<'a>(headers: &'a HeaderMap, provider: &Provider, kind: &str) -> Option<&'a str> {
    let name = cookie_name(provider, kind);
    let mut values = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|part| part.trim().split_once('='))
        .filter(|(key, _)| *key == name)
        .map(|(_, token)| token);
    let token = values.next()?;
    (values.next().is_none()
        && token.len() == 64
        && token.bytes().all(|byte| byte.is_ascii_hexdigit()))
    .then_some(token)
}

fn set_cookie(response: &mut Response, provider: &Provider, kind: &str, value: &str, age: u32) {
    let secure = if provider.secure { "; Secure" } else { "" };
    let name = cookie_name(provider, kind);
    let value = format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{secure}");
    response
        .headers_mut()
        .append(header::SET_COOKIE, HeaderValue::from_str(&value).unwrap());
}

fn uncached(body: impl IntoResponse) -> Response {
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        body,
    )
        .into_response()
}

fn unavailable() -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "compose_login_unavailable")
}
