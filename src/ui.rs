//! The launcher view: a prompt, a virtualised fuzzy-filtered list, an
//! optional preview pane and a footer of action hints. All behaviour comes
//! from the Lua config; this file only knows how to draw and route keys.

use crate::config::{Builtin, Config, PickerSpec, Refresh, SubtitleMode, Theme};
use crate::ipc::Command;
use crate::lua::LuaHandle;
use crate::matcher::Matcher;
use crate::model::*;
use crate::platform::{self, Hotkeys};
use gpui::{
    AnyWindowHandle, App, Context, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent,
    ObjectFit, ScrollStrategy, SharedString, StyledText, Subscription, UniformListScrollHandle,
    Window, div, img, prelude::*, px, relative, uniform_list,
};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

// Fixed parts of the panel's height; `height_for_rows` adds them up.
const LIST_PADDING_Y: f32 = 6.;
const FOOTER_HEIGHT: f32 = 30.;

fn input_height(theme: &Theme) -> f32 {
    theme.input_font_size * 3.0
}

/// Panel height that shows exactly `rows` result rows: outer border, input,
/// divider, list padding, the rows, and the footer if it's on.
pub fn height_for_rows(theme: &Theme, footer: bool, rows: u32) -> f32 {
    theme.border_width * 3.0
        + input_height(theme)
        + LIST_PADDING_Y * 2.0
        + rows as f32 * theme.row_height
        + if footer { FOOTER_HEIGHT } else { 0.0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowRef {
    Source(u32, u32),
    Dynamic(u32),
}

#[derive(Default)]
struct PickerData {
    sources: Vec<Option<Rc<Vec<Item>>>>,
    loaded_at: Vec<Option<Instant>>,
    /// Which open (session) each source was last loaded in.
    loaded_session: Vec<u64>,
    loading: Vec<bool>,
}

pub struct Launcher {
    lua: LuaHandle,
    config: Option<Rc<Config>>,
    focus: FocusHandle,
    visible: bool,
    /// Bumped on every open, so replies for an earlier session are dropped.
    session: u64,
    picker: Option<Rc<PickerSpec>>,
    data: HashMap<String, PickerData>,
    dynamic: QueryResult,
    query_seq: u64,
    query: String,
    cursor: usize,
    rows: Vec<RowRef>,
    total: usize,
    selected: usize,
    scroll: UniformListScrollHandle,
    matcher: Matcher,
    preview_visible: bool,
    previews: HashMap<ItemRef, Option<Preview>>,
    error: Option<String>,
    hotkeys: Hotkeys,
    pending_open: Option<(String, Option<String>)>,
    /// The window we draw in. macOS keeps one panel for the app's lifetime;
    /// Linux opens a fresh overlay on every show, so this is `None` while hidden.
    window: Option<AnyWindowHandle>,
    _window_activation: Option<Subscription>,
    /// The window covers the whole screen (a Wayland layer-shell overlay) and
    /// the panel is drawn inside it at the configured position.
    overlay: bool,
}

impl Launcher {
    pub fn new(lua: LuaHandle, cx: &mut Context<Self>) -> Self {
        let this = Self {
            lua,
            config: None,
            focus: cx.focus_handle(),
            visible: false,
            session: 0,
            picker: None,
            data: HashMap::new(),
            dynamic: QueryResult::default(),
            query_seq: 0,
            query: String::new(),
            cursor: 0,
            rows: vec![],
            total: 0,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            matcher: Matcher::new(),
            preview_visible: true,
            previews: HashMap::new(),
            error: None,
            hotkeys: Hotkeys::new(),
            pending_open: None,
            window: None,
            _window_activation: None,
            overlay: false,
        };
        this.reload(cx);
        this
    }

    /// Called by the platform layer when it creates a window for us.
    pub fn attach(&mut self, window: &mut Window, overlay: bool, cx: &mut Context<Self>) {
        self.window = Some(window.window_handle());
        self.overlay = overlay;
        // Clicking anywhere else dismisses us, like Spotlight.
        self._window_activation = Some(cx.observe_window_activation(window, |this, window, cx| {
            if this.visible && !window.is_window_active() {
                crate::log("lost focus, hiding");
                this.hide(cx);
            }
        }));
    }

    /// The platform layer saw our window go away (e.g. the compositor closed it).
    pub fn detach(&mut self, cx: &mut Context<Self>) {
        crate::log("window closed externally");
        self.window = None;
        self._window_activation = None;
        self.hide(cx);
    }

    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window
    }

    pub fn is_overlay(&self) -> bool {
        self.overlay
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn hotkey_picker(&self, id: u32) -> Option<String> {
        self.hotkeys.picker_for(id)
    }

    // ── commands ─────────────────────────────────────────────────────────

    pub fn command(&mut self, cmd: Command, cx: &mut Context<Self>) -> String {
        match cmd {
            Command::Open { picker, query } => self.open(&picker, query, cx),
            Command::Toggle { picker } => {
                let showing = self.visible
                    && self.picker.as_ref().is_some_and(|p| p.name == picker);
                if showing {
                    self.hide(cx);
                    "ok".into()
                } else {
                    self.open(&picker, None, cx)
                }
            }
            Command::Hide => {
                self.hide(cx);
                "ok".into()
            }
            Command::Reload => {
                self.reload(cx);
                "ok".into()
            }
            Command::List => self
                .config
                .as_ref()
                .map(|c| {
                    c.pickers
                        .iter()
                        .map(|p| p.name.clone())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default(),
            Command::Quit => {
                cx.quit();
                "ok".into()
            }
        }
    }

    pub fn reload(&self, cx: &mut Context<Self>) {
        let lua = self.lua.clone();
        cx.spawn(async move |this, cx| {
            let result = lua.load().await;
            this.update(cx, |this, cx| match result {
                Ok(config) => {
                    crate::log(&format!(
                        "config loaded: {} picker(s), {} hotkey(s)",
                        config.pickers.len(),
                        config.hotkeys.len()
                    ));
                    for e in this.hotkeys.apply(&config.hotkeys) {
                        crate::log(&format!("hotkey: {e}"));
                    }
                    this.config = Some(Rc::new(config));
                    this.data.clear();
                    this.previews.clear();
                    this.error = None;
                    if let Some((p, q)) = this.pending_open.take() {
                        this.open(&p, q, cx);
                    } else if this.visible {
                        // Re-open the current picker against the new config.
                        if let Some(name) = this.picker.as_ref().map(|p| p.name.clone()) {
                            let q = this.query.clone();
                            this.open(&name, Some(q), cx);
                        }
                    }
                    cx.notify();
                }
                Err(e) => {
                    crate::log(&format!("config error: {e}"));
                    this.error = Some(format!("config error: {e}"));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn open(
        &mut self,
        name: &str,
        query: Option<String>,
        cx: &mut Context<Self>,
    ) -> String {
        let Some(config) = self.config.clone() else {
            self.pending_open = Some((name.to_string(), query));
            return "ok (config still loading)".into();
        };
        let Some(spec) = config.picker(name).cloned() else {
            return format!("err no picker named {name:?}");
        };
        let spec = Rc::new(spec);

        self.session += 1;
        self.picker = Some(spec.clone());
        self.query = query.unwrap_or_default();
        self.cursor = self.query.len();
        self.selected = 0;
        self.dynamic = QueryResult::default();
        self.preview_visible = spec.preview.visible;
        self.error = None;

        // Show whatever we have cached right away, then refresh what's stale.
        let data = self.data.entry(spec.name.clone()).or_default();
        let n = spec.sources.len();
        data.sources.resize(n, None);
        data.loaded_at.resize(n, None);
        data.loaded_session.resize(n, 0);
        data.loading.resize(n, false);
        self.ensure_sources(cx);

        self.refilter(cx);
        self.run_query(cx);

        self.visible = true;
        // The window may be mid-update (we're often called from its key
        // handler), so touch it once the current effect cycle is done.
        let launcher = cx.entity();
        let request = platform::ShowRequest {
            window: spec.window.clone(),
            blur: spec.theme.blur,
        };
        cx.defer(move |cx| platform::show(&launcher, request, cx));
        cx.notify();
        "ok".into()
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        self.visible = false;
        let window = self.window;
        if !platform::KEEPS_WINDOW {
            self.window = None;
            self._window_activation = None;
        }
        cx.defer(move |cx| platform::hide(window, cx));
        self.query.clear();
        self.cursor = 0;
        self.selected = 0;
        self.error = None;
        cx.notify();
    }

    // ── data ─────────────────────────────────────────────────────────────

    /// Load the sources the current query can see, if they're stale. Prefixed
    /// sources (e.g. history behind "h:") are only loaded once the prefix is
    /// typed, so opening the picker never waits on them.
    fn ensure_sources(&mut self, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        let (active, _) = self.active_sources();
        let session = self.session;
        let Some(data) = self.data.get_mut(&spec.name) else { return };
        let mut to_load = vec![];
        for i in active {
            if data.loading[i] {
                continue;
            }
            let stale = match (&spec.sources[i].refresh, data.loaded_at[i]) {
                (_, None) => true,
                (Refresh::OnOpen, _) => data.loaded_session[i] != session,
                (Refresh::Never, Some(_)) => false,
                (Refresh::Every(secs), Some(t)) => t.elapsed().as_secs_f64() >= *secs,
            };
            if stale {
                data.loading[i] = true;
                to_load.push(i);
            }
        }
        for i in to_load {
            self.load_source(spec.clone(), i, cx);
        }
    }

    fn load_source(
        &self,
        spec: Rc<PickerSpec>,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let lua = self.lua.clone();
        let name = spec.name.clone();
        let session = self.session;
        cx.spawn(async move |this, cx| {
            let result = lua.source(name.clone(), index).await;
            this.update(cx, |this, cx| {
                let Some(data) = this.data.get_mut(&name) else { return };
                if index >= data.sources.len() {
                    return;
                }
                data.loading[index] = false;
                match result {
                    Ok(items) => {
                        data.sources[index] = Some(Rc::new(items));
                        data.loaded_at[index] = Some(Instant::now());
                        data.loaded_session[index] = session;
                    }
                    Err(e) => {
                        crate::log(&format!("{name}: source {index} failed: {e}"));
                        this.error = Some(format!("source {:?}: {e}", spec.sources[index].name));
                    }
                }
                if this.picker.as_ref().is_some_and(|p| p.name == name) {
                    this.refilter_keep_selection(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn run_query(&mut self, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        if !spec.has_query_fn {
            return;
        }
        self.query_seq += 1;
        let seq = self.query_seq;
        let lua = self.lua.clone();
        let query = self.query.clone();
        cx.spawn(async move |this, cx| {
            let result = lua.query(spec.name.clone(), query).await;
            this.update(cx, |this, cx| {
                if this.query_seq != seq {
                    return;
                }
                match result {
                    Ok(r) => this.dynamic = r,
                    Err(e) => this.error = Some(format!("query: {e}")),
                }
                this.refilter(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Which sources are live for this query, and the query to match with
    /// (prefix stripped). A source with a prefix only joins in when the query
    /// starts with it, and then it's the only thing searched.
    fn active_sources(&self) -> (Vec<usize>, String) {
        let Some(spec) = &self.picker else {
            return (vec![], String::new());
        };
        let mut prefixed = vec![];
        let mut rest = self.query.clone();
        for (i, s) in spec.sources.iter().enumerate() {
            if let Some(p) = &s.prefix
                && !p.is_empty()
                && self.query.starts_with(p.as_str())
            {
                prefixed.push(i);
                rest = self.query[p.len()..].trim_start().to_string();
            }
        }
        if !prefixed.is_empty() {
            return (prefixed, rest);
        }
        let plain = spec
            .sources
            .iter()
            .enumerate()
            .filter(|(_, s)| s.prefix.is_none())
            .map(|(i, _)| i)
            .collect();
        (plain, self.query.clone())
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        let (active, q) = self.active_sources();
        self.matcher.set_query(&q);

        let mut scored: Vec<(u32, RowRef)> = vec![];
        let mut total = 0;
        if !self.dynamic.exclusive
            && let Some(data) = self.data.get(&spec.name)
        {
            for &si in &active {
                let Some(Some(items)) = data.sources.get(si) else { continue };
                total += items.len();
                for (ii, item) in items.iter().enumerate() {
                    if let Some(score) = self.matcher.score(item) {
                        scored.push((score, RowRef::Source(si as u32, ii as u32)));
                    }
                }
            }
        }
        if !self.matcher.is_empty() {
            // Stable: equal scores keep source order.
            scored.sort_by(|a, b| b.0.cmp(&a.0));
        }
        let dynamic = (0..self.dynamic.items.len() as u32).map(RowRef::Dynamic);
        let matched = scored.into_iter().map(|(_, r)| r);
        self.rows = if spec.query_rows_on_top || self.dynamic.exclusive {
            dynamic.chain(matched).collect()
        } else {
            matched.chain(dynamic).collect()
        };
        self.total = total;
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.request_preview(cx);
        cx.notify();
    }

    fn refilter_keep_selection(&mut self, cx: &mut Context<Self>) {
        let keep = self.rows.get(self.selected).copied();
        self.refilter(cx);
        if let Some(keep) = keep
            && let Some(ix) = self.rows.iter().position(|r| *r == keep)
        {
            self.selected = ix;
            self.scroll.scroll_to_item(ix, ScrollStrategy::Center);
        }
    }

    fn item(&self, r: RowRef) -> Option<&Item> {
        match r {
            RowRef::Dynamic(i) => self.dynamic.items.get(i as usize),
            RowRef::Source(s, i) => {
                let spec = self.picker.as_ref()?;
                let items = self.data.get(&spec.name)?.sources.get(s as usize)?.as_ref()?;
                items.get(i as usize)
            }
        }
    }

    fn selected_item(&self) -> Option<&Item> {
        self.rows.get(self.selected).and_then(|r| self.item(*r))
    }

    fn request_preview(&mut self, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        if !spec.has_preview || !self.preview_visible {
            return;
        }
        let Some(r) = self.selected_item().map(|i| i.r) else { return };
        if self.previews.contains_key(&r) {
            return;
        }
        let lua = self.lua.clone();
        cx.spawn(async move |this, cx| {
            let result = lua.preview(spec.name.clone(), r).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(p) => {
                        this.previews.insert(r, p);
                    }
                    Err(e) => {
                        this.previews.insert(
                            r,
                            Some(Preview {
                                title: Some("preview error".into()),
                                text: Some(e),
                                mono: true,
                                ..Default::default()
                            }),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        self.selected = ix.min(self.rows.len() - 1);
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Top);
        self.request_preview(cx);
        cx.notify();
    }

    fn run_action(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        let item = self.selected_item().map(|i| i.r);
        let query = self.query.clone();
        let lua = self.lua.clone();
        let session = self.session;
        cx.spawn(async move |this, cx| {
            let result = lua.action(spec.name.clone(), key, item, query).await;
            this.update(cx, |this, cx| {
                if this.session != session {
                    return;
                }
                match result {
                    Ok(out) => {
                        if let Some((p, q)) = out.open_picker {
                            this.open(&p, q, cx);
                            return;
                        }
                        if let Some(q) = out.set_query {
                            this.set_query(q, cx);
                        }
                        if out.refresh {
                            this.data.remove(&spec.name);
                            this.previews.clear();
                            let q = this.query.clone();
                            this.open(&spec.name, Some(q), cx);
                        }
                        if !out.keep_open {
                            this.hide(cx);
                        }
                    }
                    Err(e) => {
                        crate::log(&format!("action error: {e}"));
                        this.error = Some(e);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_query(&mut self, q: String, cx: &mut Context<Self>) {
        self.query = q;
        self.cursor = self.cursor.min(self.query.len());
        while !self.query.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
        self.error = None;
        self.ensure_sources(cx);
        self.refilter(cx);
        self.run_query(cx);
    }

    // ── keys ─────────────────────────────────────────────────────────────

    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        let Some(config) = self.config.clone() else { return };
        let ks = &ev.keystroke;
        let key = crate::lua::normalize_key(&ks.unparse());
        cx.stop_propagation();

        if key == "enter" || spec.action(&key).is_some() {
            self.run_action(key, cx);
            return;
        }
        if let Some(b) = config.keys.get(&key) {
            self.builtin(*b, cx);
            return;
        }

        let m = &ks.modifiers;
        let mut q = self.query.clone();
        let mut c = self.cursor;
        match key.as_str() {
            "backspace" | "ctrl-h" | "shift-backspace" => {
                if let Some(prev) = prev_boundary(&q, c) {
                    q.replace_range(prev..c, "");
                    c = prev;
                }
            }
            "delete" | "ctrl-d" => {
                if let Some(next) = next_boundary(&q, c) {
                    q.replace_range(c..next, "");
                }
            }
            "alt-backspace" | "ctrl-w" => {
                let start = word_start(&q, c);
                q.replace_range(start..c, "");
                c = start;
            }
            "cmd-backspace" | "ctrl-u" => {
                q.replace_range(..c, "");
                c = 0;
            }
            "ctrl-k" => q.truncate(c),
            "left" | "ctrl-b" => c = prev_boundary(&q, c).unwrap_or(c),
            "right" | "ctrl-f" => c = next_boundary(&q, c).unwrap_or(c),
            "alt-left" => c = word_start(&q, c),
            "alt-right" => c = word_end(&q, c),
            "home" | "cmd-left" | "ctrl-a" => c = 0,
            "end" | "cmd-right" | "ctrl-e" => c = q.len(),
            "cmd-v" | "ctrl-v" | "shift-insert" => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    let text = text.replace(['\n', '\r', '\t'], " ");
                    q.insert_str(c, &text);
                    c += text.len();
                }
            }
            _ => {
                if m.control || m.platform || m.function {
                    return;
                }
                match &ks.key_char {
                    Some(ch) if !ch.chars().any(char::is_control) => {
                        q.insert_str(c, ch);
                        c += ch.len();
                    }
                    _ => return,
                }
            }
        }
        self.cursor = c;
        if q != self.query {
            self.set_query(q, cx);
        } else {
            cx.notify();
        }
    }

    fn builtin(&mut self, b: Builtin, cx: &mut Context<Self>) {
        let page = self
            .picker
            .as_ref()
            .map(|p| ((p.window.height / p.theme.row_height) as usize).saturating_sub(3).max(1))
            .unwrap_or(8);
        let n = self.rows.len();
        let wrap = self.picker.as_ref().is_none_or(|p| p.wrap);
        match b {
            Builtin::Down if n > 0 => {
                let next = if wrap { (self.selected + 1) % n } else { self.selected + 1 };
                self.select(next, cx) // select() clamps to the last row
            }
            Builtin::Up if n > 0 => {
                let prev = if wrap { (self.selected + n - 1) % n } else { self.selected.saturating_sub(1) };
                self.select(prev, cx)
            }
            Builtin::PageDown => self.select(self.selected + page, cx),
            Builtin::PageUp => self.select(self.selected.saturating_sub(page), cx),
            Builtin::First => self.select(0, cx),
            Builtin::Last => self.select(n.saturating_sub(1), cx),
            Builtin::Close => self.hide(cx),
            Builtin::TogglePreview => {
                self.preview_visible = !self.preview_visible;
                self.request_preview(cx);
                cx.notify();
            }
            Builtin::ClearQuery => self.set_query(String::new(), cx),
            Builtin::Reload => self.reload(cx),
            _ => {}
        }
    }

    // ── rendering ────────────────────────────────────────────────────────

    fn theme(&self) -> Theme {
        self.picker
            .as_ref()
            .map(|p| p.theme.clone())
            .or_else(|| self.config.as_ref().map(|c| c.theme.clone()))
            .unwrap_or_default()
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let theme = self.theme();
        let mut out = Vec::with_capacity(range.len());
        for ix in range {
            let Some(r) = self.rows.get(ix).copied() else { continue };
            let Some(item) = self.item(r).cloned() else { continue };
            let highlights = self.matcher.highlights(&item);
            let selected = ix == self.selected;
            out.push(render_row(ix, &item, highlights, selected, &theme, cx).into_any_element());
        }
        out
    }

    fn render_input(&self, theme: &Theme) -> impl IntoElement {
        let spec = self.picker.as_ref();
        let prompt = spec.map(|p| p.prompt.clone()).unwrap_or_default();
        let loading = spec
            .and_then(|p| self.data.get(&p.name))
            .is_some_and(|d| d.loading.iter().any(|l| *l));
        let cursor = div()
            .w(px(2.))
            .h(px(theme.input_font_size * 1.25))
            .bg(theme.accent)
            .rounded(px(1.));

        let text = if self.query.is_empty() {
            div()
                .flex()
                .items_center()
                .child(cursor)
                .child(
                    div()
                        .text_color(theme.muted)
                        .child(spec.map(|p| p.placeholder.clone()).unwrap_or_default()),
                )
        } else {
            let (before, after) = self.query.split_at(self.cursor);
            div()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(before.replace(' ', "\u{00a0}"))
                .child(cursor)
                .child(after.replace(' ', "\u{00a0}"))
        };

        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(theme.padding + 4.))
            .h(px(input_height(theme)))
            .text_size(px(theme.input_font_size))
            .child(
                div()
                    .flex_none()
                    .text_color(theme.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(prompt),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().child(text))
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.font_size - 2.))
                    .text_color(theme.muted)
                    .child(format!(
                        "{}{}/{}",
                        if loading { "… " } else { "" },
                        self.rows.len(),
                        self.total + self.dynamic.items.len()
                    )),
            )
    }

    fn render_preview(&self, theme: &Theme, spec: &PickerSpec) -> Option<impl IntoElement> {
        if !spec.has_preview || !self.preview_visible {
            return None;
        }
        let pane_w = spec.window.width * spec.preview.width - theme.padding * 2.;
        let preview = self
            .selected_item()
            .and_then(|i| self.previews.get(&i.r))
            .cloned()
            .flatten();

        let mut pane = div()
            .flex_none()
            .w(relative(spec.preview.width))
            .h_full()
            .border_l(px(theme.border_width))
            .border_color(theme.border)
            .bg(theme.preview_background)
            .p(px(theme.padding))
            .flex()
            .flex_col()
            .gap(px(8.))
            .overflow_hidden();

        if let Some(p) = preview {
            if let Some(path) = p.image {
                pane = pane.child(
                    img(path)
                        .w(px(pane_w))
                        .h(px(pane_w * 0.625))
                        .object_fit(ObjectFit::Contain)
                        .rounded(px(6.)),
                );
            }
            if let Some(t) = p.title {
                pane = pane.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(t),
                );
            }
            if let Some(t) = p.text {
                let mut d = div().text_color(theme.foreground).text_size(px(theme.font_size - 1.));
                if p.mono {
                    d = d.font_family(theme.mono_font.clone());
                }
                pane = pane.child(d.child(t));
            }
            for (k, v) in p.meta {
                pane = pane.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .text_size(px(theme.font_size - 2.))
                        .child(div().flex_none().text_color(theme.muted).child(k))
                        .child(div().min_w_0().text_color(theme.foreground).child(v)),
                );
            }
        }
        Some(pane)
    }

    fn render_footer(&self, theme: &Theme, spec: &PickerSpec) -> impl IntoElement {
        let hint = |key: &str, label: &str| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .px(px(5.))
                        .rounded(px(4.))
                        .bg(theme.selection)
                        .text_color(theme.foreground)
                        .child(pretty_key(key)),
                )
                .child(label.to_string())
        };
        let mut left = div().flex().items_center().gap(px(14.));
        for a in &spec.actions {
            if let Some(label) = &a.label {
                left = left.child(hint(&a.key, label));
            }
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(FOOTER_HEIGHT))
            .px(px(theme.padding + 4.))
            .border_t(px(theme.border_width))
            .border_color(theme.border)
            .text_size(px(theme.font_size - 3.))
            .text_color(theme.muted)
            .child(left)
            .child(hint("escape", "close"))
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = self.render_panel(cx);
        if !self.overlay {
            return panel.into_any_element();
        }
        // Layer-shell overlay: we own the whole screen, so place the panel
        // ourselves and treat a click anywhere else as "dismiss".
        let cfg = self
            .picker
            .as_ref()
            .map(|p| p.window.clone())
            .unwrap_or_default();
        let vp = window.viewport_size();
        let (vw, vh) = (vp.width / px(1.), vp.height / px(1.));
        let w = cfg.width.min(vw);
        let h = cfg.height.min(vh);
        let left = (vw - w) * cfg.x + cfg.offset_x;
        let top = (vh - h) * cfg.y + cfg.offset_y;
        div()
            .id("flick-backdrop")
            .size_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.hide(cx)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w))
                    .h(px(h))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(panel),
            )
            .into_any_element()
    }
}

impl Launcher {
    fn render_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme();
        let spec = self.picker.clone();

        let list = uniform_list(
            "rows",
            self.rows.len(),
            cx.processor(|this, range, _window, cx| this.render_rows(range, cx)),
        )
        .track_scroll(platform::scroll_handle(&self.scroll))
        .flex_1()
        .h_full()
        .py(px(LIST_PADDING_Y));

        let mut body = div().flex().flex_1().min_h_0().w_full();
        if let Some(err) = &self.error {
            body = body.child(
                div()
                    .absolute()
                    .bottom(px(8.))
                    .left(px(8.))
                    .right(px(8.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(theme.background)
                    .border(px(1.))
                    .border_color(theme.error)
                    .text_color(theme.error)
                    .text_size(px(theme.font_size - 2.))
                    .font_family(theme.mono_font.clone())
                    .child(err.clone()),
            );
        }
        body = body.relative().child(list);
        if let Some(spec) = &spec
            && let Some(preview) = self.render_preview(&theme, spec)
        {
            body = body.child(preview);
        }

        let mut root = div()
            .id("flick")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(theme.font.clone())
            .text_size(px(theme.font_size))
            .rounded(px(theme.radius))
            .border(px(theme.border_width))
            .border_color(theme.border)
            .overflow_hidden()
            .child(self.render_input(&theme))
            .child(div().flex_none().h(px(theme.border_width)).bg(theme.border))
            .child(body);
        if let Some(spec) = spec.as_ref().filter(|s| s.footer) {
            root = root.child(self.render_footer(&theme, spec));
        }
        root
    }
}

fn render_row(
    ix: usize,
    item: &Item,
    highlights: Vec<Range<usize>>,
    selected: bool,
    theme: &Theme,
    _cx: &mut App,
) -> impl IntoElement {
    let fg = if selected {
        theme.selection_foreground
    } else {
        theme.foreground
    };
    let title = StyledText::new(item.title.clone()).with_highlights(highlights.into_iter().map(
        |r| {
            (
                r,
                HighlightStyle {
                    color: Some(theme.matched),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            )
        },
    ));

    let subtitle = item
        .subtitle
        .clone()
        .filter(|_| theme.subtitle != SubtitleMode::Hidden);

    let text: gpui::AnyElement = match (theme.subtitle, subtitle) {
        (SubtitleMode::Below, Some(sub)) => div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(div().truncate().child(title))
            .child(
                div()
                    .truncate()
                    .text_size(px(theme.font_size - 2.))
                    .text_color(theme.muted)
                    .child(sub),
            )
            .into_any_element(),
        (SubtitleMode::Inline, Some(sub)) => div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_baseline()
            .gap(px(8.))
            .child(div().flex_none().max_w(relative(0.7)).truncate().child(title))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme.font_size - 2.))
                    .text_color(theme.muted)
                    .child(sub),
            )
            .into_any_element(),
        _ => div()
            .flex_1()
            .min_w_0()
            .truncate()
            .child(title)
            .into_any_element(),
    };

    let icon = item.icon.clone().map(|icon| {
        let size = px(theme.icon_size);
        match icon {
            Icon::Image(path) => div()
                .flex_none()
                .size(size)
                .child(img(path).size(size).object_fit(ObjectFit::Contain))
                .into_any_element(),
            Icon::Text(t) => div()
                .flex_none()
                .w(size)
                .flex()
                .justify_center()
                .text_size(px(theme.icon_size * 0.85))
                .child(t)
                .into_any_element(),
        }
    });

    let badge = item.badge.clone().map(|b| {
        div()
            .flex_none()
            .px(px(6.))
            .rounded(px(4.))
            .text_size(px(theme.font_size - 3.))
            .text_color(theme.muted)
            .border(px(1.))
            .border_color(theme.border)
            .child(b)
    });

    div().id(ix).h(px(theme.row_height)).px(px(6.)).child(
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(theme.padding - 2.))
            .rounded(px((theme.radius - 4.).max(2.)))
            .text_color(fg)
            .when(selected, |d| d.bg(theme.selection))
            .children(icon)
            .child(text)
            .children(badge),
    )
}

/// Linux: words ("ctrl T", "alt enter"). The macOS symbols aren't in the
/// usual Linux UI fonts and gpui-ce doesn't fall back to other fonts for them.
#[cfg(target_os = "linux")]
fn pretty_key(key: &str) -> SharedString {
    let parts: Vec<&str> = key.split('-').collect();
    let words: Vec<String> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let last = i == parts.len() - 1;
            match *p {
                "cmd" if !last => "super".into(),
                "escape" => "esc".into(),
                "backspace" => "bksp".into(),
                other if last && other.len() == 1 => other.to_uppercase(),
                other => other.into(),
            }
        })
        .collect();
    words.join(" ").into()
}

#[cfg(not(target_os = "linux"))]
fn pretty_key(key: &str) -> SharedString {
    let mut out = String::new();
    let parts: Vec<&str> = key.split('-').collect();
    for (i, p) in parts.iter().enumerate() {
        let last = i == parts.len() - 1;
        out.push_str(match *p {
            "ctrl" if !last => "⌃",
            "alt" if !last => "⌥",
            "shift" if !last => "⇧",
            "cmd" if !last => "⌘",
            "enter" => "↵",
            "escape" => "esc",
            "tab" => "⇥",
            "space" => "␣",
            "backspace" => "⌫",
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            other => {
                if last && other.len() == 1 {
                    out.push_str(&other.to_uppercase());
                    continue;
                }
                other
            }
        });
    }
    out.into()
}

fn prev_boundary(s: &str, i: usize) -> Option<usize> {
    s[..i].char_indices().next_back().map(|(b, _)| b)
}

fn next_boundary(s: &str, i: usize) -> Option<usize> {
    s[i..].chars().next().map(|c| i + c.len_utf8())
}

fn word_start(s: &str, i: usize) -> usize {
    let before = &s[..i];
    let trimmed = before.trim_end();
    trimmed
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace() || "/.-_:".contains(*c))
        .map(|(b, c)| b + c.len_utf8())
        .unwrap_or(0)
}

fn word_end(s: &str, i: usize) -> usize {
    let after = &s[i..];
    let skip = after.len() - after.trim_start().len();
    after[skip..]
        .char_indices()
        .find(|(_, c)| c.is_whitespace() || "/.-_:".contains(*c))
        .map(|(b, _)| i + skip + b)
        .unwrap_or(s.len())
}
