mod auth;
mod compose_auth;
mod error;
mod export;
pub(crate) mod feedback;
mod health;
mod images;
mod questions;
mod render_jobs;

use std::sync::Arc;

use axum::{
    Router,
    http::StatusCode,
    middleware,
    routing::{MethodRouter, get},
};
use sqlx::PgPool;

use crate::{identity::Provider, images::ImageStore, render_jobs::Artifacts};

use self::error::ApiError;

type AdminRoute = (&'static str, MethodRouter<AppState>);

#[derive(Clone)]
struct AppState {
    database: Option<PgPool>,
    images: ImageStore,
    render: Option<Artifacts>,
    identity: Option<Arc<Provider>>,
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
    let admin_key = admin_key.map(Arc::<str>::from);
    let admin = questions::admin_routes()
        .into_iter()
        .chain(images::admin_routes())
        .fold(Router::new(), |router, (path, methods)| {
            router.route(
                path,
                methods.route_layer(middleware::from_fn_with_state(
                    admin_key.clone(),
                    auth::require_admin,
                )),
            )
        });

    let state = AppState {
        database,
        images,
        render,
        identity: identity.map(Arc::new),
    };
    Router::new()
        .route("/api/health", get(health::check))
        .merge(questions::public_routes())
        .merge(images::public_routes())
        .route("/api/questions/{id}/export", get(export::download))
        .merge(compose_auth::routes())
        .merge(
            render_jobs::routes().route_layer(middleware::from_fn_with_state(
                state.clone(),
                compose_auth::require_account,
            )),
        )
        .merge(admin)
        .with_state(state)
}
