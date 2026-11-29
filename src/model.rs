//! Data that crosses from the Lua thread to the UI thread.

use gpui::SharedString;
use nucleo_matcher::Utf32String;
use std::path::PathBuf;

/// Points back at the Lua table an item came from, so actions and previews get
/// the user's full item (with any custom fields) rather than our summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ItemRef {
    /// Index into the picker's sources, or `DYNAMIC` for rows from `query()`.
    pub source: u32,
    /// Bumped every time the source reloads; Lua keeps the current and
    /// previous generation so an in-flight action never hits the wrong row.
    pub version: u32,
    pub index: u32,
}

pub const DYNAMIC: u32 = u32::MAX;

#[derive(Clone, Debug)]
pub enum Icon {
    Image(PathBuf),
    Text(SharedString),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub r: ItemRef,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub badge: Option<SharedString>,
    pub icon: Option<Icon>,
    /// What the fuzzy matcher searches. Defaults to the title.
    pub haystack: Utf32String,
    /// Number of chars of `haystack` that belong to the title, so match
    /// highlights are only drawn where they land in the title.
    pub title_chars: u32,
}

#[derive(Clone, Debug, Default)]
pub struct QueryResult {
    pub items: Vec<Item>,
    /// Show only these rows, hiding the static sources (e.g. a `!bang`).
    pub exclusive: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub image: Option<PathBuf>,
    pub title: Option<String>,
    pub text: Option<String>,
    /// Wins over `text`.
    pub markdown: Option<String>,
    pub mono: bool,
    pub meta: Vec<(String, String)>,
}

/// The fixed strip above the pane. Filled on open and on `ctx:refresh()`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub title: String,
    pub subtitle: Option<String>,
    /// A short tag on the right, drawn like a row's badge.
    pub badge: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ActionOutcome {
    pub keep_open: bool,
    pub set_query: Option<String>,
    pub refresh: bool,
    pub open_picker: Option<(String, Option<String>)>,
}
