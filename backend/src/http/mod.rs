mod access_tokens;
mod auth;
mod contributions;
mod error;
mod export;
mod favorites;
mod forum;
mod health;
mod images;
mod paper_drafts;
mod questions;
mod render_jobs;
mod site_auth;
mod submissions;

use std::sync::Arc;

use axum::{
    Router,
    http::StatusCode,
    middleware,
    routing::{MethodRouter, get},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{identity::Provider, images::ImageStore, render_jobs::Artifacts};

use self::error::ApiError;

type AdminRoute = (&'static str, MethodRouter<AppState>);

#[derive(Deserialize)]
struct PageQuery {
    page: Option<u32>,
}

#[derive(Serialize)]
struct Page<T> {
    items: Vec<T>,
    has_next: bool,
}

impl<T> Page<T> {
    const SIZE: i64 = 20;

    fn offset(query: PageQuery) -> i64 {
        i64::from(query.page.unwrap_or(1).saturating_sub(1)) * Self::SIZE
    }

    fn from_rows(mut items: Vec<T>) -> Self {
        let has_next = items.len() as i64 > Self::SIZE;
        items.truncate(Self::SIZE as usize);
        Self { items, has_next }
    }
}

#[derive(Clone)]
struct AppState {
    database: Option<PgPool>,
    images: ImageStore,
    render: Option<Artifacts>,
    identity: Option<Arc<Provider>>,
    admin_key: Option<Arc<str>>,
}

impl AppState {
    fn pool(&self) -> Result<&PgPool, ApiError> {
        self.database.as_ref().ok_or_else(|| {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "database_not_configured")
        })
    }
}

pub(crate) fn router(
    database: Option<PgPool>,
    images: ImageStore,
    render: Option<Artifacts>,
    admin_key: Option<String>,
    identity: Option<Provider>,
) -> Router {
    let state = AppState {
        database,
        images,
        render,
        identity: identity.map(Arc::new),
        admin_key: admin_key.map(Arc::<str>::from),
    };
    let admin = questions::admin_routes()
        .into_iter()
        .chain(images::admin_routes())
        .fold(Router::new(), |router, (path, methods)| {
            router.route(
                path,
                methods.route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    auth::require_admin,
                )),
            )
        });

    Router::new()
        .route("/api/health", get(health::check))
        .merge(
            questions::public_routes()
                .merge(images::public_routes())
                .route("/api/questions/{id}/export", get(export::download))
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    auth::optional_token,
                )),
        )
        .merge(site_auth::routes())
        .merge(forum::public_routes())
        .merge(
            submissions::member_routes().route_layer(middleware::from_fn_with_state(
                state.clone(),
                auth::require_user_or_token,
            )),
        )
        .merge(
            questions::browser_admin_routes()
                .merge(contributions::admin_routes())
                .merge(submissions::admin_routes())
                .merge(forum::admin_routes())
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    site_auth::require_browser_admin,
                )),
        )
        .merge(
            favorites::routes()
                .merge(contributions::member_routes())
                .merge(access_tokens::routes())
                .merge(forum::member_routes())
                .merge(questions::personal_routes())
                .route("/api/auth/avatar", get(site_auth::avatar))
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    site_auth::require_user,
                )),
        )
        .merge(
            render_jobs::routes()
                .merge(paper_drafts::routes())
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    site_auth::require_account,
                )),
        )
        .merge(admin)
        .with_state(state)
}
