use axum::{
    Extension, Json, Router,
    extract::{Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use openidconnect::reqwest::Url;
use serde::{Deserialize, Serialize};

use super::{AppState, error::ApiError};
use crate::identity::{self, Account, Provider};

const COMPOSE: &str = "/compose";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/session", get(session))
        .route("/api/auth/login", get(login))
        .route("/api/auth/register", get(register))
        .route("/api/auth/profile", get(profile))
        .route("/api/auth/logout", post(logout))
        .route("/api/compose-auth/session", get(session))
        .route("/api/compose-auth/login", get(compose_login))
        .route("/api/compose-auth/callback", get(callback))
        .route("/api/compose-auth/logout", post(logout))
}

pub(super) async fn avatar(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
) -> Result<Response, ApiError> {
    let Some(directory) = provider(&state)?.directory.as_ref() else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    avatar_response(directory.avatar(&account.issuer, &account.subject).await)
}

pub(super) fn avatar_response(
    image: Result<Option<axum::body::Bytes>, ()>,
) -> Result<Response, ApiError> {
    match image {
        Ok(Some(png)) => Ok((
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (
                    header::HeaderName::from_static("cross-origin-resource-policy"),
                    "same-origin",
                ),
            ],
            png,
        )
            .into_response()),
        Ok(None) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(()) => Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "avatar_unavailable",
        )),
    }
}

pub(super) async fn require_account(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    authenticated(state, request, next, "compose_login_required", false).await
}

pub(super) async fn require_user(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    authenticated(state, request, next, "login_required", false).await
}

pub(super) async fn require_browser_admin(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    authenticated(state, request, next, "login_required", true).await
}

async fn authenticated(
    state: AppState,
    mut request: Request,
    next: Next,
    missing: &'static str,
    admin: bool,
) -> Result<Response, ApiError> {
    let provider = provider(&state)?;
    let account = account(&state, provider, request.headers())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, missing))?;
    if !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    ) {
        require_origin(provider, request.headers())?;
    }
    if admin {
        let unavailable = || {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "admin_authorization_unavailable",
            )
        };
        let directory = provider.directory.as_ref().ok_or_else(unavailable)?;
        if !directory
            .admin_allowed(&account)
            .await
            .map_err(|_| unavailable())?
        {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "question_admin_required",
            ));
        }
    }
    request.extensions_mut().insert(account);
    Ok(uncached(next.run(request).await))
}

async fn session(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    #[derive(Serialize)]
    struct SessionView {
        authenticated: bool,
        enabled: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        username: Option<String>,
    }

    let configured = state.identity.as_deref();
    let user = match configured {
        Some(provider) => account(&state, provider, &headers).await?,
        None => None,
    };
    Ok(uncached(Json(SessionView {
        authenticated: user.is_some(),
        enabled: configured.is_some(),
        username: user.and_then(|user| user.username),
    })))
}

#[derive(Deserialize)]
struct Entry {
    return_to: Option<String>,
}

async fn login(
    State(state): State<AppState>,
    Query(query): Query<Entry>,
) -> Result<Response, ApiError> {
    start(&state, query.return_to.as_deref().unwrap_or("/"), false).await
}

async fn register(
    State(state): State<AppState>,
    Query(query): Query<Entry>,
) -> Result<Response, ApiError> {
    start(&state, query.return_to.as_deref().unwrap_or("/"), true).await
}

async fn profile(State(state): State<AppState>) -> Result<Response, ApiError> {
    let url = provider(&state)?.account_portal_url();
    Ok(uncached(Redirect::to(url.as_str())))
}

async fn compose_login(State(state): State<AppState>) -> Result<Response, ApiError> {
    start(&state, COMPOSE, false).await
}

async fn start(state: &AppState, destination: &str, register: bool) -> Result<Response, ApiError> {
    let provider = provider(state)?;
    let pool = state.pool()?;
    let destination = return_path(&provider.origin, destination, None);
    let (url, attempt) = match provider.begin(destination.clone(), register).await {
        Ok(login) => login,
        Err(()) => return Ok(redirect_back(provider, &destination, Some("unavailable"))),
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
    let (Some(browser), Some(returned_state)) = (cookie(&headers, provider, "login"), query.state)
    else {
        return Ok(redirect_back(provider, "/", Some("failed")));
    };
    if returned_state.len() > 128 {
        return Ok(redirect_back(provider, "/", Some("failed")));
    }
    let Some(attempt) = identity::consume_attempt(pool, browser, &returned_state).await? else {
        return Ok(redirect_back(provider, "/", Some("failed")));
    };
    let destination = attempt.return_to.clone();
    let failed = || {
        let mut response = redirect_back(provider, &destination, Some("failed"));
        set_cookie(&mut response, provider, "login", "", 0);
        response
    };
    let Some(code) = query
        .code
        .filter(|code| !code.is_empty() && code.len() <= 4096)
    else {
        return Ok(failed());
    };
    let Ok(account) = provider.verify(code, attempt).await else {
        return Ok(failed());
    };
    let token = identity::random_token().map_err(|_| unavailable())?;
    identity::save_session(pool, &token, &account).await?;
    if let Some(previous) = cookie(&headers, provider, "session") {
        identity::forget_session(pool, previous).await?;
    }
    let mut response = redirect_back(provider, &destination, None);
    set_cookie(&mut response, provider, "login", "", 0);
    set_cookie(&mut response, provider, "session", &token, 7200);
    Ok(response)
}

fn redirect_back(provider: &Provider, destination: &str, error: Option<&str>) -> Response {
    let path = return_path(&provider.origin, destination, error);
    uncached(Redirect::to(&path))
}

fn return_path(origin: &str, destination: &str, error: Option<&str>) -> String {
    let local = destination.len() <= 2048
        && destination.starts_with('/')
        && !destination.starts_with("//")
        && !destination.contains('\\')
        && !destination.chars().any(char::is_control);
    let root = Url::parse(origin).expect("validated site origin");
    let mut url = local
        .then(|| root.join(destination).ok())
        .flatten()
        .filter(|url| {
            url.origin() == root.origin()
                && !url.path().starts_with("//")
                && url.path() != "/api"
                && !url.path().starts_with("/api/")
        })
        .unwrap_or(root);
    let fields: Vec<_> = url
        .query_pairs()
        .filter(|(name, _)| name != "login")
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    url.set_query(None);
    if !fields.is_empty() || error.is_some() {
        let mut query = url.query_pairs_mut();
        query.extend_pairs(fields);
        if let Some(error) = error {
            query.append_pair("login", error);
        }
    }
    url.as_str()[origin.len()..].to_owned()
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

pub(super) async fn optional_account(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Option<Account>, ApiError> {
    match &state.identity {
        Some(provider) => account(state, provider, headers).await,
        None => Ok(None),
    }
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

pub(super) fn uncached(body: impl IntoResponse) -> Response {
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

#[cfg(test)]
mod tests {
    use super::return_path;

    const ORIGIN: &str = "https://www.shitpool.click";

    #[test]
    fn returns_to_the_current_page_with_search_and_fragment() {
        assert_eq!(
            return_path(ORIGIN, "/search?q=integral&login=failed#results", None),
            "/search?q=integral#results"
        );
        assert_eq!(
            return_path(ORIGIN, "/papers?source=2026#questions", Some("failed")),
            "/papers?source=2026&login=failed#questions"
        );
    }

    #[test]
    fn authentication_only_redirects_to_local_pages() {
        for destination in [
            "https://elsewhere.example/",
            "//elsewhere.example/",
            "/\\elsewhere.example/",
            "/a/..//elsewhere.example/",
            "/api/auth/login",
            "/\t/elsewhere.example/",
        ] {
            assert_eq!(
                return_path(ORIGIN, destination, None),
                "/",
                "{destination:?}"
            );
        }
    }
}
