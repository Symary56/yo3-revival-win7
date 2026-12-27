//! The news as players see it (the launcher's Markdown, the game's plain words) and what was posted before: the audit
//! log keeps every change of the news and of maintenance with its values, so the history is read from there.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use yo3_tunnel::news::{self, Mark, Piece};
use crate::{lock::Locked, logins::Role, store};
use super::{Actor, Api, MutationError, MutationErrorCode};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewsEntry { pub title: String, pub body: String }

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewsPreviewRequest { #[schema(max_items = 10)] pub entries: Vec<NewsEntry> }

/// A piece of an entry's Markdown, in order: `open` and `link` last until their `close`.
#[derive(Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewsPiece {
    Open { mark: NewsMark }, Close, Link { url: String }, Text { text: String }, Code { text: String }, Block { text: String },
    /// A progress bar: `percent` is how much of the goal is raised (past 100 when it is exceeded).
    Progress { label: String, amounts: String, percent: f64, link: Option<String>, button: String },
    Break, Rule,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NewsMark { Paragraph, Heading, List, NumberedList, Item, Quote, Bold, Italic, Struck, Table, HeadRow, Row, Cell, Plain }

/// One entry as each place shows it. The launcher writes a title as it is; the game's list takes both as plain words.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct NewsPreviewEntry { pub title: String, pub body: Vec<NewsPiece>, pub game_title: String, pub game_body: String }
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct NewsPreview { pub entries: Vec<NewsPreviewEntry> }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsHistoryQuery { #[serde(default = "page")] pub limit: u32, pub before: Option<String> }
fn page() -> u32 { 20 }

#[derive(Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewsChange {
    /// The announcements as they stood from then on.
    News { entries: Vec<NewsEntry> },
    MaintenancePlanned { #[schema(value_type = String, format = DateTime)] starts_at: DateTime<Utc>, message: Option<String> },
    MaintenanceOff,
    MaintenanceMessage { message: String },
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct NewsHistoryEntry {
    /// Decimal SQLite row ID. Never convert this to a JavaScript number.
    pub id: String, pub at: DateTime<Utc>, pub actor: String, pub change: NewsChange,
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct NewsHistory { pub entries: Vec<NewsHistoryEntry>, pub next_before: Option<String>, pub checked_at: DateTime<Utc> }

fn invalid(message: &str) -> MutationError { MutationError::new(MutationErrorCode::InvalidRequest, message) }

fn piece(piece: Piece) -> NewsPiece {
    match piece {
        Piece::Open(mark) => NewsPiece::Open { mark: match mark {
            Mark::Paragraph => NewsMark::Paragraph, Mark::Heading => NewsMark::Heading, Mark::List => NewsMark::List,
            Mark::NumberedList => NewsMark::NumberedList, Mark::Item => NewsMark::Item, Mark::Quote => NewsMark::Quote,
            Mark::Bold => NewsMark::Bold, Mark::Italic => NewsMark::Italic, Mark::Struck => NewsMark::Struck, Mark::Table => NewsMark::Table,
            Mark::HeadRow => NewsMark::HeadRow, Mark::Row => NewsMark::Row, Mark::Cell => NewsMark::Cell, Mark::Plain => NewsMark::Plain,
        } },
        Piece::Close => NewsPiece::Close,
        Piece::Link(url) => NewsPiece::Link { url },
        Piece::Text(text) => NewsPiece::Text { text },
        Piece::Code(text) => NewsPiece::Code { text },
        Piece::Block(text) => NewsPiece::Block { text },
        Piece::Progress(p) => NewsPiece::Progress { amounts: p.amounts(), percent: p.raised / p.goal * 100.0, label: p.label, link: p.link, button: p.button },
        Piece::Break => NewsPiece::Break,
        Piece::Rule => NewsPiece::Rule,
    }
}

/// What an audited change did; None when its values can't be told (a row of an older format).
fn change(after: &Value) -> Option<NewsChange> {
    if let Some(list) = after.get("news") { return Some(NewsChange::News { entries: serde_json::from_value(list.clone()).ok()? }) }
    let message = after.get("maintenance-message").and_then(Value::as_str).map(String::from);
    match (after.get("maintenance-at"), message) {
        (Some(at), message) => {
            let at = at.as_i64()?;
            if at == 0 { return Some(NewsChange::MaintenanceOff) }
            Some(NewsChange::MaintenancePlanned { starts_at: DateTime::from_timestamp(at, 0)?, message })
        }
        (None, Some(message)) => Some(NewsChange::MaintenanceMessage { message }),
        (None, None) => None,
    }
}

impl Api {
    /// `entries` as the launcher and the game would show them; nothing is kept. Entries still being written may be
    /// empty, so only the sizes are checked.
    pub fn preview_news(&self, request: &NewsPreviewRequest, actor: Actor<'_>) -> Result<NewsPreview, MutationError> {
        actor.resolve(&self.accounts.locked(), Role::Moderator)?;
        if request.entries.len() > 10 || request.entries.iter().any(|e| e.title.chars().count() > 128 || e.body.chars().count() > 2048) {
            return Err(invalid("News is up to 10 entries, each with a title of up to 128 characters and a body of up to 2048."))
        }
        Ok(NewsPreview { entries: request.entries.iter().map(|e| NewsPreviewEntry { title: e.title.clone(),
            body: news::pieces(&e.body).into_iter().map(piece).collect(), game_title: news::plain(&e.title), game_body: news::plain(&e.body) }).collect() })
    }

    /// The news and maintenance changes the audit log still holds (`audit-keep-days`), newest first.
    pub fn news_history(&self, query: &NewsHistoryQuery, actor: Actor<'_>) -> Result<NewsHistory, MutationError> {
        actor.resolve(&self.accounts.locked(), Role::Moderator)?;
        if !(1..=100).contains(&query.limit) { return Err(invalid("Choose 1–100 history entries.")) }
        let before = query.before.as_deref().map(super::observability::cursor).transpose()?;
        let dir = self.data_dir.as_ref().ok_or_else(|| MutationError::new(MutationErrorCode::NotFound, "This server has no persistent audit log."))?;
        let unreadable = super::observability::unreadable::<String>;
        let mut rows = store::news_page(dir, query.limit + 1, before).map_err(|e| unreadable(e.to_string()))?;
        let more = rows.len() > query.limit as usize;
        rows.truncate(query.limit as usize);
        let next_before = if more { rows.last().map(|r| r.id.to_string()) } else { None };
        let mut entries = Vec::new();
        for row in rows {
            let after: Value = serde_json::from_str(row.after.as_deref().unwrap_or("null")).map_err(|e| unreadable(e.to_string()))?;
            let at = row.at.parse::<DateTime<Utc>>().map_err(|e| unreadable(e.to_string()))?;
            if let Some(change) = change(&after) { entries.push(NewsHistoryEntry { id: row.id.to_string(), at, actor: row.actor, change }) }
        }
        Ok(NewsHistory { entries, next_before, checked_at: Utc::now() })
    }
}
