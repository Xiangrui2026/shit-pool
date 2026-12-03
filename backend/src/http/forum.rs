use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, patch, post},
};
use serde::{Deserialize, Serialize};

use super::{AppState, Page, PageQuery, error::ApiError, site_auth};
use crate::{
    forum::{
        self, Board, BoardInput, Moderation, PostFilter, PostInput, PostSummary, Reply, Scope, Tag,
    },
    identity::Account,
};

pub(super) fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/api/forum/boards", get(boards))
        .route("/api/forum/tags", get(tags))
        .route("/api/forum/posts", get(posts))
        .route("/api/forum/posts/{id}", get(detail))
        .route("/api/forum/posts/{id}/avatar", get(post_avatar))
        .route("/api/forum/posts/{id}/replies", get(replies))
        .route(
            "/api/forum/posts/{id}/replies/{reply}/avatar",
            get(reply_avatar),
        )
}

async fn post_avatar(
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Result<Response, ApiError> {
    author_avatar(&state, id, None).await
}

async fn reply_avatar(
    State(state): State<AppState>,
    Path((id, reply)): Path<(i32, i32)>,
) -> Result<Response, ApiError> {
    author_avatar(&state, id, Some(reply)).await
}

async fn author_avatar(
    state: &AppState,
    post: i32,
    reply: Option<i32>,
) -> Result<Response, ApiError> {
    let (issuer, subject) = forum::author(state.pool()?, post, reply)
        .await?
        .ok_or_else(missing)?;
    let directory = state
        .identity
        .as_ref()
        .and_then(|provider| provider.directory.as_ref());
    let image = match directory {
        Some(directory) => directory.forum_avatar(&issuer, &subject).await,
        None => Ok(None),
    };
    Ok(site_auth::uncached(site_auth::avatar_response(image)?))
}

pub(super) fn member_routes() -> Router<AppState> {
    Router::new()
        .route("/api/forum/posts", post(create))
        .route("/api/forum/posts/{id}", patch(update).delete(remove))
        .route("/api/forum/posts/{id}/replies", post(reply))
        .layer(DefaultBodyLimit::max(384 * 1024))
}

pub(super) fn admin_routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/forum/boards", post(create_board))
        .route("/api/admin/forum/boards/{id}", patch(update_board))
        .route("/api/admin/forum/posts", get(managed_posts))
        .route(
            "/api/admin/forum/posts/{id}",
            get(managed_detail).patch(moderate),
        )
        .layer(DefaultBodyLimit::max(4096))
}

#[derive(Deserialize)]
struct Filters {
    page: Option<u32>,
    board: Option<i32>,
    question: Option<i32>,
    q: Option<String>,
    #[serde(default)]
    scope: Scope,
    tags: Option<String>,
    #[serde(default)]
    tag_match: TagMatch,
    hidden: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum TagMatch {
    #[default]
    Any,
    All,
}

impl Filters {
    fn validate(self, admin: bool) -> Result<PostFilter, ApiError> {
        let keyword = self
            .q
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        if self.board.is_some_and(|id| id <= 0)
            || self.question.is_some_and(|id| id <= 0)
            || self.page.is_some_and(|page| !(1..=10_000).contains(&page))
            || keyword.as_ref().is_some_and(|term| {
                term.chars().count() > 120 || term.chars().any(char::is_control)
            })
            || (!admin && self.hidden.is_some())
        {
            return Err(invalid("invalid_forum_filters"));
        }
        let tags = self
            .tags
            .filter(|tags| !tags.is_empty())
            .map_or_else(Vec::new, |tags| {
                tags.split(',').map(str::to_owned).collect()
            });
        Ok(PostFilter {
            board_id: self.board,
            question_id: self.question,
            keyword,
            scope: self.scope,
            tags: forum::normalized_tags(tags).map_err(invalid)?,
            all_tags: matches!(self.tag_match, TagMatch::All),
            hidden: self.hidden,
            admin,
            offset: Page::<PostSummary>::offset(PageQuery { page: self.page }),
            limit: Page::<PostSummary>::SIZE + 1,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyInput {
    body: String,
}

#[derive(Serialize)]
struct Id {
    id: i32,
}

async fn boards(State(state): State<AppState>) -> Result<Json<Vec<Board>>, ApiError> {
    Ok(Json(forum::boards(state.pool()?).await?))
}

async fn tags(State(state): State<AppState>) -> Result<Json<Vec<Tag>>, ApiError> {
    Ok(Json(forum::tags(state.pool()?).await?))
}

async fn posts(
    State(state): State<AppState>,
    Query(filters): Query<Filters>,
) -> Result<Json<Page<PostSummary>>, ApiError> {
    list(&state, filters, false).await
}

async fn managed_posts(
    State(state): State<AppState>,
    Query(filters): Query<Filters>,
) -> Result<Json<Page<PostSummary>>, ApiError> {
    list(&state, filters, true).await
}

async fn list(
    state: &AppState,
    filters: Filters,
    admin: bool,
) -> Result<Json<Page<PostSummary>>, ApiError> {
    let filters = filters.validate(admin)?;
    Ok(Json(Page::from_rows(
        forum::posts(state.pool()?, filters).await?,
    )))
}

async fn detail(
    State(state): State<AppState>,
    Path(id): Path<i32>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let user = site_auth::optional_account(&state, &headers).await?;
    let post = forum::detail(state.pool()?, id, user.as_ref(), false)
        .await?
        .ok_or_else(missing)?;
    Ok(site_auth::uncached(Json(post)))
}

async fn managed_detail(
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Result<Json<forum::PostDetail>, ApiError> {
    Ok(Json(
        forum::detail(state.pool()?, id, None, true)
            .await?
            .ok_or_else(missing)?,
    ))
}

async fn replies(
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Page<Reply>>, ApiError> {
    let rows = forum::replies(
        state.pool()?,
        id,
        Page::<Reply>::offset(page),
        Page::<Reply>::SIZE + 1,
    )
    .await?;
    Ok(Json(Page::from_rows(rows)))
}

async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<Account>,
    Json(input): Json<PostInput>,
) -> Result<(StatusCode, Json<Id>), ApiError> {
    let input = input.validate().map_err(invalid)?;
    let id = forum::save_post(state.pool()?, None, &user, input)
        .await
        .map_err(forum_error)?;
    Ok((StatusCode::CREATED, Json(Id { id })))
}

async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<Account>,
    Path(id): Path<i32>,
    Json(input): Json<PostInput>,
) -> Result<Json<Id>, ApiError> {
    let input = input.validate().map_err(invalid)?;
    let id = forum::save_post(state.pool()?, Some(id), &user, input)
        .await
        .map_err(forum_error)?;
    Ok(Json(Id { id }))
}

async fn remove(
    State(state): State<AppState>,
    Extension(user): Extension<Account>,
    Path(id): Path<i32>,
) -> Result<StatusCode, ApiError> {
    if !forum::delete_post(state.pool()?, id, &user).await? {
        return Err(missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn reply(
    State(state): State<AppState>,
    Extension(user): Extension<Account>,
    Path(id): Path<i32>,
    Json(input): Json<ReplyInput>,
) -> Result<(StatusCode, Json<Reply>), ApiError> {
    forum::validate_body(&input.body, 8000).map_err(invalid)?;
    let reply = forum::reply(state.pool()?, id, &user, input.body)
        .await
        .map_err(forum_error)?;
    Ok((StatusCode::CREATED, Json(reply)))
}

async fn create_board(
    State(state): State<AppState>,
    Json(input): Json<BoardInput>,
) -> Result<(StatusCode, Json<Board>), ApiError> {
    Ok((StatusCode::CREATED, save_board(&state, None, input).await?))
}

async fn update_board(
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(input): Json<BoardInput>,
) -> Result<Json<Board>, ApiError> {
    save_board(&state, Some(id), input).await
}

async fn save_board(
    state: &AppState,
    id: Option<i32>,
    input: BoardInput,
) -> Result<Json<Board>, ApiError> {
    let input = input.validate().map_err(invalid)?;
    match forum::save_board(state.pool()?, id, input).await {
        Ok(Some(board)) => Ok(Json(board)),
        Ok(None) => Err(missing()),
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Err(ApiError::new(
            StatusCode::CONFLICT,
            "forum_board_name_taken",
        )),
        Err(error) => Err(error.into()),
    }
}

async fn moderate(
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(input): Json<Moderation>,
) -> Result<StatusCode, ApiError> {
    if !input.validate() {
        return Err(invalid("invalid_forum_moderation"));
    }
    forum::moderate_post(state.pool()?, id, input)
        .await
        .map_err(forum_error)?;
    Ok(StatusCode::NO_CONTENT)
}

fn invalid(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code)
}

fn missing() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "forum_not_found")
}

fn forum_error(error: forum::Error) -> ApiError {
    match error {
        forum::Error::Database(error) => error.into(),
        forum::Error::Missing => missing(),
        forum::Error::InvalidQuestions => invalid("invalid_forum_questions"),
        forum::Error::BoardClosed => ApiError::new(StatusCode::CONFLICT, "forum_board_archived"),
        forum::Error::RepliesClosed => ApiError::new(StatusCode::CONFLICT, "forum_replies_locked"),
    }
}
