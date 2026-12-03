mod boards;
mod repository;

pub(crate) use boards::{boards, save_board};
pub(crate) use repository::{
    author, delete_post, detail, moderate_post, posts, replies, reply, save_post, tags,
};

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Serialize, FromRow)]
pub(crate) struct Board {
    id: i32,
    name: String,
    description: String,
    position: i32,
    archived: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BoardInput {
    name: String,
    description: String,
    position: i32,
    archived: bool,
}

impl BoardInput {
    pub(crate) fn validate(mut self) -> Result<Self, &'static str> {
        self.name = self.name.trim().to_owned();
        self.description = self.description.trim().to_owned();
        if !single_line(&self.name, 60)
            || self.description.chars().count() > 240
            || !printable(&self.description)
            || !(0..=100_000).contains(&self.position)
        {
            return Err("invalid_forum_board");
        }
        Ok(self)
    }
}

#[derive(Serialize, FromRow)]
pub(crate) struct PostSummary {
    id: i32,
    board_id: i32,
    board: String,
    author: String,
    title: String,
    excerpt: String,
    tags: Vec<String>,
    active_at_ms: i64,
    locked: bool,
    hidden: bool,
    reply_count: i64,
}

#[derive(Serialize, FromRow)]
pub(crate) struct PostDetail {
    id: i32,
    board_id: i32,
    board: String,
    archived: bool,
    author: String,
    title: String,
    body: String,
    tags: Vec<String>,
    created_at_ms: i64,
    locked: bool,
    can_edit: bool,
    #[sqlx(json)]
    questions: Vec<QuestionLink>,
}

#[derive(Deserialize, Serialize)]
struct QuestionLink {
    id: i32,
    source: Option<String>,
    original_number: Option<i32>,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Reply {
    id: i32,
    author: String,
    body: String,
    created_at_ms: i64,
}

#[derive(Serialize, FromRow)]
pub(crate) struct Tag {
    name: String,
    post_count: i64,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Scope {
    #[default]
    All,
    Title,
    Body,
}

impl Scope {
    fn title(self) -> bool {
        !matches!(self, Self::Body)
    }

    fn body(self) -> bool {
        !matches!(self, Self::Title)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PostInput {
    board_id: i32,
    title: String,
    body: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    question_ids: Vec<i32>,
}

impl PostInput {
    pub(crate) fn validate(mut self) -> Result<Self, &'static str> {
        self.title = self.title.trim().to_owned();
        if self.board_id < 1 || !single_line(&self.title, 160) {
            return Err("invalid_forum_post");
        }
        validate_body(&self.body, 60_000)?;
        self.tags = normalized_tags(self.tags)?;
        if self.question_ids.len() > 20 || self.question_ids.iter().any(|id| *id < 1) {
            return Err("invalid_forum_questions");
        }
        let mut seen = std::collections::HashSet::new();
        self.question_ids.retain(|id| seen.insert(*id));
        Ok(self)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Moderation {
    board_id: Option<i32>,
    hidden: Option<bool>,
    locked: Option<bool>,
}

impl Moderation {
    pub(crate) fn validate(&self) -> bool {
        self.board_id.is_none_or(|id| id > 0)
            && (self.board_id.is_some() || self.hidden.is_some() || self.locked.is_some())
    }
}

pub(crate) struct PostFilter {
    pub board_id: Option<i32>,
    pub question_id: Option<i32>,
    pub keyword: Option<String>,
    pub scope: Scope,
    pub tags: Vec<String>,
    pub all_tags: bool,
    pub hidden: Option<bool>,
    pub admin: bool,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Debug)]
pub(crate) enum Error {
    Database(sqlx::Error),
    Missing,
    BoardClosed,
    InvalidQuestions,
    RepliesClosed,
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

pub(crate) fn normalized_tags(tags: Vec<String>) -> Result<Vec<String>, &'static str> {
    if tags.len() > 10 {
        return Err("invalid_forum_tags");
    }
    let mut result = Vec::new();
    for tag in tags {
        let tag = tag.trim().to_lowercase();
        if !single_line(&tag, 40) || tag.contains([',', '，']) {
            return Err("invalid_forum_tags");
        }
        if !result.contains(&tag) {
            result.push(tag);
        }
    }
    Ok(result)
}

pub(crate) fn validate_body(body: &str, limit: usize) -> Result<(), &'static str> {
    if body.trim().is_empty() || body.chars().count() > limit || !printable(body) {
        return Err("invalid_forum_body");
    }
    Ok(())
}

fn printable(value: &str) -> bool {
    value
        .chars()
        .all(|ch| !ch.is_control() || matches!(ch, '\n' | '\r' | '\t'))
}

fn single_line(text: &str, limit: usize) -> bool {
    !text.is_empty() && text.chars().count() <= limit && !text.chars().any(char::is_control)
}
