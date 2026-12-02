use std::collections::BTreeMap;

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::Deserialize;

use super::{TagMatch, not_found, valid_id, validated_tags};
use crate::{
    http::{AppState, error::ApiError},
    identity::Account,
    questions::{self, QuestionScore, RankOrder, RankedQuestion, Vote},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rating {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    vote: Option<Vote>,
}

#[derive(Deserialize)]
pub(super) struct RankingQuery {
    order: RankOrder,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    tag_match: TagMatch,
}

pub(super) async fn rate(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Path(id): Path<i32>,
    Json(rating): Json<Rating>,
) -> Result<Json<QuestionScore>, ApiError> {
    let id = valid_id(id)?;
    questions::rate(state.pool()?, id, rating.vote, &account)
        .await?
        .map(Json)
        .ok_or_else(not_found)
}

#[derive(Deserialize)]
pub(super) struct VoteQuery {
    ids: String,
}

pub(super) async fn votes(
    State(state): State<AppState>,
    Extension(account): Extension<Account>,
    Query(query): Query<VoteQuery>,
) -> Result<Json<BTreeMap<i32, Vote>>, ApiError> {
    let invalid = || ApiError::new(StatusCode::BAD_REQUEST, "invalid_question_ids");
    if query.ids.len() > 1200 {
        return Err(invalid());
    }
    let ids: Vec<i32> = query
        .ids
        .split(',')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|_| invalid())?;
    if ids.len() > 100 || ids.iter().any(|id| *id <= 0) {
        return Err(invalid());
    }
    Ok(Json(questions::votes(state.pool()?, &ids, &account).await?))
}

pub(super) async fn ranking(
    State(state): State<AppState>,
    Query(query): Query<RankingQuery>,
) -> Result<Json<Vec<RankedQuestion>>, ApiError> {
    let tags = validated_tags(&query.tags)?;
    let items = questions::ranking(
        state.pool()?,
        query.order,
        &tags,
        matches!(query.tag_match, TagMatch::All),
    )
    .await?;
    Ok(Json(items))
}
