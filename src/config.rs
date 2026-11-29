//! Plain-Rust view of the Lua configuration. The Lua thread builds these from
//! the tables passed to `flick.setup{}` / `flick.picker()`; the UI only ever
//! sees these structs, never Lua values.

use gpui::{Hsla, SharedString};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Theme {
    pub background: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
    pub selection_foreground: Hsla,
    pub border: Hsla,
    pub matched: Hsla,
    pub preview_background: Hsla,
    pub error: Hsla,
    pub font: SharedString,
    pub mono_font: SharedString,
    pub font_size: f32,
    pub input_font_size: f32,
    pub row_height: f32,
    pub radius: f32,
    pub border_width: f32,
    pub padding: f32,
    pub blur: bool,
    /// "below" (two-line rows), "inline" (after the title) or "hidden".
    pub subtitle: SubtitleMode,
    pub icon_size: f32,
    /// The text cursor in the input, in both filter and compose boxes.
    pub cursor: CursorStyle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CursorStyle {
    /// A thin vertical line before the character.
    Bar,
    /// The character under the cursor, inverted.
    Block,
    /// A line under the character.
    Underline,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SubtitleMode {
    Below,
    Inline,
    Hidden,
}

impl Default for Theme {
    fn default() -> Self {
        // Catppuccin-mocha-ish defaults; everything is overridable from Lua.
        Self {
            background: color("#1e1e2ef0"),
            foreground: color("#cdd6f4"),
            muted: color("#7f849c"),
            accent: color("#89b4fa"),
            selection: color("#313244"),
            selection_foreground: color("#cdd6f4"),
            border: color("#45475a"),
            matched: color("#f9e2af"),
            preview_background: color("#181825a0"),
            error: color("#f38ba8"),
            font: ".SystemUIFont".into(),
            mono_font: "Menlo".into(),
            font_size: 14.0,
            input_font_size: 18.0,
            row_height: 44.0,
            radius: 12.0,
            border_width: 1.0,
            padding: 12.0,
            blur: true,
            subtitle: SubtitleMode::Below,
            icon_size: 18.0,
            cursor: CursorStyle::Bar,
        }
    }
}

/// Where the popup sits on screen. `x`/`y` are fractions of the free space on
/// the chosen screen: 0 = left/top edge, 0.5 = centred, 1 = right/bottom edge.
#[derive(Clone, Debug)]
pub struct WindowCfg {
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub screen: ScreenSel,
    /// Size the height to fit this many result rows (overrides `height`).
    pub max_rows: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScreenSel {
    /// The screen the mouse pointer is on.
    Mouse,
    /// The screen with the menu bar.
    Main,
}

impl Default for WindowCfg {
    fn default() -> Self {
        Self {
            width: 760.0,
            height: 460.0,
            x: 0.5,
            y: 0.3,
            offset_x: 0.0,
            offset_y: 0.0,
            screen: ScreenSel::Mouse,
            max_rows: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanePosition {
    /// Beside the list (today's preview).
    Side,
    /// Stacked over the input.
    Above,
}

#[derive(Clone, Debug)]
pub struct PreviewCfg {
    pub position: PanePosition,
    /// Side: fraction of the panel width the pane takes.
    pub width: f32,
    /// Above: fraction of the panel height the pane takes.
    pub height: f32,
    /// None: scroll when stacked above, clip when beside the list.
    pub scroll: Option<bool>,
    pub visible: bool,
}

impl PreviewCfg {
    pub fn scrolls(&self) -> bool {
        self.scroll.unwrap_or(self.position == PanePosition::Above)
    }
}

impl Default for PreviewCfg {
    fn default() -> Self {
        Self {
            position: PanePosition::Side,
            width: 0.45,
            height: 0.72,
            scroll: None,
            visible: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputMode {
    /// One line; each keystroke filters the list (and calls `query()`).
    Filter,
    /// A multi-line box that stays in Rust until Enter submits it.
    Compose,
}

#[derive(Clone, Debug)]
pub struct InputCfg {
    pub mode: InputMode,
    /// Normalized key that inserts a newline in compose mode.
    pub newline: String,
    /// Compose: the box grows to this many lines, then scrolls.
    pub max_lines: u32,
}

impl Default for InputCfg {
    fn default() -> Self {
        Self {
            mode: InputMode::Filter,
            newline: "shift-enter".into(),
            max_lines: 6,
        }
    }
}

/// Built-in UI commands a key can be bound to via `flick.setup{ keys = {...} }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Builtin {
    Down,
    Up,
    PageDown,
    PageUp,
    First,
    Last,
    Close,
    TogglePreview,
    ClearQuery,
    Reload,
    PreviewDown,
    PreviewUp,
    PreviewPageDown,
    PreviewPageUp,
    PreviewTop,
    PreviewBottom,
    Noop,
}

impl Builtin {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "down" | "next" => Self::Down,
            "up" | "prev" | "previous" => Self::Up,
            "page_down" => Self::PageDown,
            "page_up" => Self::PageUp,
            "first" | "top" => Self::First,
            "last" | "bottom" => Self::Last,
            "close" | "hide" => Self::Close,
            "toggle_preview" => Self::TogglePreview,
            "clear" | "clear_query" => Self::ClearQuery,
            "reload" => Self::Reload,
            "preview_down" => Self::PreviewDown,
            "preview_up" => Self::PreviewUp,
            "preview_page_down" => Self::PreviewPageDown,
            "preview_page_up" => Self::PreviewPageUp,
            "preview_top" => Self::PreviewTop,
            "preview_bottom" => Self::PreviewBottom,
            "noop" | "none" => Self::Noop,
            _ => return None,
        })
    }
}

/// Plain macOS-standard navigation only. Anything vim/emacs-flavoured belongs
/// in the user's `keys = {...}`.
pub fn default_keys() -> HashMap<String, Builtin> {
    use Builtin::*;
    [
        ("down", Down),
        ("up", Up),
        ("pagedown", PageDown),
        ("pageup", PageUp),
        ("cmd-up", First),
        ("cmd-down", Last),
        ("escape", Close),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

#[derive(Clone, Debug)]
pub enum Refresh {
    /// Re-run the source every time the picker opens, showing the cached
    /// results instantly while it runs (stale-while-revalidate).
    OnOpen,
    /// Load once per config load.
    Never,
    /// Re-run on open only if the last load is older than this many seconds.
    Every(f64),
}

#[derive(Clone, Debug)]
pub struct SourceSpec {
    pub name: String,
    /// When set, this source is only searched when the query starts with the
    /// prefix (which is stripped before matching), e.g. "h:" for history.
    pub prefix: Option<String>,
    pub refresh: Refresh,
}

#[derive(Clone, Debug)]
pub struct ActionSpec {
    pub key: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PickerSpec {
    pub name: String,
    pub prompt: String,
    pub placeholder: String,
    pub sources: Vec<SourceSpec>,
    pub has_query_fn: bool,
    pub query_rows_on_top: bool,
    pub actions: Vec<ActionSpec>,
    pub has_preview: bool,
    /// `header` is set: a fixed strip above the pane, filled on open/refresh.
    pub has_header: bool,
    pub input: InputCfg,
    /// Wins over the global keys while this picker is open.
    pub keys: HashMap<String, Builtin>,
    pub window: WindowCfg,
    pub theme: Theme,
    pub preview: PreviewCfg,
    /// Show the key-hint bar at the bottom.
    pub footer: bool,
    /// Down on the last row goes to the first (and Up on the first to the last).
    pub wrap: bool,
}

impl PickerSpec {
    pub fn action(&self, key: &str) -> Option<&ActionSpec> {
        self.actions.iter().find(|a| a.key == key)
    }

    pub fn compose(&self) -> bool {
        self.input.mode == InputMode::Compose
    }

    /// A list to filter. Compose mode never shows one: typing doesn't filter.
    pub fn has_list(&self) -> bool {
        !self.compose() && (!self.sources.is_empty() || self.has_query_fn)
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub theme: Theme,
    pub keys: HashMap<String, Builtin>,
    /// (hotkey string, picker name)
    pub hotkeys: Vec<(String, String)>,
    pub pickers: Vec<PickerSpec>,
}

impl Config {
    pub fn picker(&self, name: &str) -> Option<&PickerSpec> {
        self.pickers.iter().find(|p| p.name == name)
    }
}

/// Parse "#rgb", "#rrggbb" or "#rrggbbaa". Falls back to magenta so a typo is
/// obvious on screen rather than silently ignored.
pub fn parse_color(s: &str) -> Option<Hsla> {
    let hex = s.trim().trim_start_matches('#');
    let expand = |c: char| c.to_digit(16).map(|v| (v * 17) as u8);
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 => {
            let mut it = hex.chars();
            (expand(it.next()?)?, expand(it.next()?)?, expand(it.next()?)?, 255)
        }
        6 => (byte(0)?, byte(2)?, byte(4)?, 255),
        8 => (byte(0)?, byte(2)?, byte(4)?, byte(6)?),
        _ => return None,
    };
    let rgba = gpui::rgba(u32::from_be_bytes([r, g, b, a]));
    #[cfg(target_os = "linux")]
    return Some(gpui::rgb_to_hsla(rgba));
    #[cfg(not(target_os = "linux"))]
    return Some(rgba.into());
}

pub fn color(s: &str) -> Hsla {
    parse_color(s).unwrap_or_else(|| parse_color("#ff00ff").unwrap())
}
