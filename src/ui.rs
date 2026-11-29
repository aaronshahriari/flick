//! The launcher view: a prompt, a virtualised fuzzy-filtered list, an
//! optional preview pane and a footer of action hints. All behaviour comes
//! from the Lua config; this file only knows how to draw and route keys.

use crate::config::{CursorStyle, Builtin, Config, PanePosition, PickerSpec, Refresh, SubtitleMode, Theme};
use crate::ipc::Command;
use crate::lua::LuaHandle;
use crate::markdown::{self, text_run};
use crate::matcher::Matcher;
use crate::model::*;
use crate::platform::{self, Hotkeys};
use gpui::{
    AnyElement, AnyWindowHandle, App, Context, FocusHandle, FontWeight, HighlightStyle,
    KeyDownEvent, ObjectFit, ScrollHandle, ScrollStrategy, SharedString, StyledText,
    Subscription, UniformListScrollHandle, Window, div, img, point, prelude::*, px,
    relative, uniform_list, canvas,
};
use std::cell::Cell;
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

/// GPUI's default line height is phi times the font size; one
/// `preview_down` moves the pane by one body line.
fn pane_line(theme: &Theme) -> f32 {
    theme.font_size * 1.618
}

fn compose_line(theme: &Theme) -> f32 {
    theme.font_size * 1.5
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

/// A preview as drawn: the Lua table plus its markdown, parsed once.
struct Shown {
    p: Preview,
    md: Option<Rc<markdown::Doc>>,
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
    previews: HashMap<ItemRef, Option<Rc<Shown>>>,
    /// `flick open <picker> <arg>`, handed to Lua as `ctx.arg`.
    arg: Option<String>,
    header: Option<Header>,
    /// The pane's content when the picker has no list (one preview, no item).
    pane: Option<Rc<Shown>>,
    pane_scroll: ScrollHandle,
    compose_scroll: ScrollHandle,
    /// Reveal the actual laid-out caret after an edit, not the whole paragraph.
    compose_reveal: Rc<Cell<bool>>,
    /// The last markdown string parsed, so the same string is never parsed twice.
    md_cache: Option<(String, Rc<markdown::Doc>)>,
    /// Compose: Enter was sent and Lua hasn't answered yet.
    submitting: bool,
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
            arg: None,
            header: None,
            pane: None,
            pane_scroll: ScrollHandle::new(),
            compose_scroll: ScrollHandle::new(),
            compose_reveal: Rc::new(Cell::new(false)),
            md_cache: None,
            submitting: false,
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
                        this.reopen(cx);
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

    /// `flick open <picker> [arg]`. A filter picker types `arg` into the box.
    /// A compose picker starts empty and gets `arg` as `ctx.arg`; while its
    /// draft is non-empty, a second open of it is ignored.
    pub fn open(
        &mut self,
        name: &str,
        arg: Option<String>,
        cx: &mut Context<Self>,
    ) -> String {
        let Some(config) = self.config.clone() else {
            self.pending_open = Some((name.to_string(), arg));
            return "ok (config still loading)".into();
        };
        let Some(spec) = config.picker(name).cloned() else {
            return format!("err no picker named {name:?}");
        };
        let showing = self.visible && self.picker.as_ref().is_some_and(|p| p.name == spec.name);
        if spec.compose() && showing && !self.query.is_empty() {
            crate::log(&format!("{name}: draft in progress, ignoring open"));
            return "ok".into();
        }
        let query = if spec.compose() {
            String::new()
        } else {
            arg.clone().unwrap_or_default()
        };
        let cursor = query.len();
        self.show_picker(Rc::new(spec), query, cursor, arg, cx);
        "ok".into()
    }

    /// Run the current picker again (config reload, `ctx:refresh()`), keeping
    /// the text, the cursor and `ctx.arg`.
    fn reopen(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.config.clone() else { return };
        let Some(name) = self.picker.as_ref().map(|p| p.name.clone()) else { return };
        let Some(spec) = config.picker(&name).cloned() else {
            self.hide(cx);
            return;
        };
        let (query, cursor, arg) = (self.query.clone(), self.cursor, self.arg.clone());
        self.show_picker(Rc::new(spec), query, cursor, arg, cx);
    }

    fn show_picker(
        &mut self,
        spec: Rc<PickerSpec>,
        query: String,
        cursor: usize,
        arg: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // Same picker, same arg: keep the header and pane up until the new
        // ones arrive, so a refresh doesn't flash.
        let same = self.visible
            && self.picker.as_ref().is_some_and(|p| p.name == spec.name)
            && self.arg == arg;
        if !same {
            self.header = None;
            self.pane = None;
        }

        self.session += 1;
        self.picker = Some(spec.clone());
        self.query = query;
        self.cursor = clamp_cursor(&self.query, cursor);
        self.arg = arg;
        self.selected = 0;
        self.dynamic = QueryResult::default();
        self.rows.clear();
        self.total = 0;
        self.preview_visible = spec.preview.visible;
        self.error = None;
        self.submitting = false;

        if spec.has_list() {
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
        } else {
            self.request_pane(cx);
        }
        self.request_header(cx);
        self.reveal_cursor();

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
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.query_seq += 1; // Invalidate queries even before another picker opens.
        let window = self.window;
        if !platform::KEEPS_WINDOW {
            self.window = None;
            self._window_activation = None;
        }
        cx.defer(move |cx| platform::hide(window, cx));
        self.query.clear();
        self.cursor = 0;
        self.selected = 0;
        self.arg = None;
        self.header = None;
        self.pane = None;
        self.submitting = false;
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
        if !spec.has_list() || !spec.has_query_fn {
            return;
        }
        self.query_seq += 1;
        let seq = self.query_seq;
        let lua = self.lua.clone();
        let query = self.query.clone();
        let session = self.session;
        cx.spawn(async move |this, cx| {
            let result = lua.query(spec.name.clone(), query).await;
            this.update(cx, |this, cx| {
                if this.session != session || this.query_seq != seq || !this.visible {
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
        if !self.picker.as_ref()?.has_list() {
            return None;
        }
        self.rows.get(self.selected).and_then(|r| self.item(*r))
    }

    /// The selected row's preview. A new row starts at the top of the pane.
    fn request_preview(&mut self, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        if !spec.has_preview || !self.preview_visible {
            return;
        }
        self.pane_scroll.set_offset(point(px(0.), px(0.)));
        let Some(r) = self.selected_item().map(|i| i.r) else { return };
        if self.previews.contains_key(&r) {
            return;
        }
        let lua = self.lua.clone();
        let arg = self.arg.clone();
        cx.spawn(async move |this, cx| {
            let result = lua.preview(spec.name.clone(), Some(r), arg).await;
            this.update(cx, |this, cx| {
                let shown = this.shown(result);
                this.previews.insert(r, shown);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A picker with no list: one preview for the whole pane, fetched on open
    /// and on refresh only. New content opens scrolled to the bottom.
    fn request_pane(&mut self, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        if !spec.has_preview || !self.preview_visible {
            return;
        }
        let lua = self.lua.clone();
        let arg = self.arg.clone();
        let session = self.session;
        cx.spawn(async move |this, cx| {
            let result = lua.preview(spec.name.clone(), None, arg).await;
            this.update(cx, |this, cx| {
                if this.session != session {
                    return;
                }
                let shown = this.shown(result);
                let changed = match (&this.pane, &shown) {
                    (Some(a), Some(b)) => {
                        a.p.markdown != b.p.markdown || a.p.text != b.p.text || a.p.title != b.p.title
                    }
                    (None, None) => false,
                    _ => true,
                };
                this.pane = shown;
                if changed {
                    this.pane_scroll.scroll_to_bottom();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn request_header(&mut self, cx: &mut Context<Self>) {
        let Some(spec) = self.picker.clone() else { return };
        if !spec.has_header {
            self.header = None;
            return;
        }
        let lua = self.lua.clone();
        let arg = self.arg.clone();
        let session = self.session;
        cx.spawn(async move |this, cx| {
            let result = lua.header(spec.name.clone(), arg).await;
            this.update(cx, |this, cx| {
                if this.session != session {
                    return;
                }
                match result {
                    Ok(h) => this.header = h,
                    Err(e) => this.error = Some(format!("header: {e}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Turn a preview reply into what the pane draws. Markdown is parsed here,
    /// once per distinct string.
    fn shown(&mut self, result: Result<Option<Preview>, String>) -> Option<Rc<Shown>> {
        let p = match result {
            Ok(Some(p)) => p,
            Ok(None) => return None,
            Err(e) => Preview {
                title: Some("preview error".into()),
                text: Some(e),
                mono: true,
                ..Default::default()
            },
        };
        let md = p.markdown.as_ref().map(|src| match &self.md_cache {
            Some((cached, doc)) if cached == src => doc.clone(),
            _ => {
                let t = Instant::now();
                let doc = Rc::new(markdown::parse(src));
                let took = t.elapsed();
                if took.as_millis() >= 4 {
                    crate::log(&format!(
                        "markdown: {} bytes, {} blocks, parsed in {took:.1?}",
                        src.len(),
                        doc.blocks.len()
                    ));
                }
                self.md_cache = Some((src.clone(), doc.clone()));
                doc
            }
        });
        Some(Rc::new(Shown { p, md }))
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
        let arg = self.arg.clone();
        let lua = self.lua.clone();
        let session = self.session;
        cx.spawn(async move |this, cx| {
            let result = lua.action(spec.name.clone(), key, item, query, arg).await;
            this.update(cx, |this, cx| {
                if this.session != session {
                    return;
                }
                this.submitting = false;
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
                            this.reopen(cx);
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
        self.cursor = clamp_cursor(&self.query, self.cursor);
        self.error = None;
        if !self.picker.as_ref().is_some_and(|p| p.has_list()) {
            // No list (compose mode): typing never reaches Lua.
            self.reveal_cursor();
            cx.notify();
            return;
        }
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
        let compose = spec.compose();

        // Before actions: shift-enter isn't enter, and would be dropped.
        if compose && key == spec.input.newline {
            let (mut q, c) = (self.query.clone(), self.cursor);
            q.insert(c, '\n');
            self.apply_edit(q, c + 1, cx);
            return;
        }
        if let Some(b) = spec.keys.get(&key) {
            self.builtin(*b, cx);
            return;
        }
        if key == "enter" || spec.action(&key).is_some() {
            if compose && key == "enter" {
                // Empty Enter neither submits nor closes; one submit at a time.
                if self.query.trim().is_empty() || self.submitting {
                    return;
                }
                self.submitting = true;
            }
            self.run_action(key, cx);
            return;
        }
        // Compose: editing keys (arrows move the cursor) win over the
        // global list keys. Filter: the global keys win, as before.
        if compose
            && let Some((q, c)) = self.edit_key(&key, true, cx)
        {
            self.apply_edit(q, c, cx);
            return;
        }
        if let Some(b) = config.keys.get(&key) {
            self.builtin(*b, cx);
            return;
        }
        if !compose
            && let Some((q, c)) = self.edit_key(&key, false, cx)
        {
            self.apply_edit(q, c, cx);
            return;
        }

        let m = &ks.modifiers;
        if m.control || m.platform || m.function {
            return;
        }
        match &ks.key_char {
            Some(ch) if !ch.chars().any(char::is_control) => {
                let (mut q, c) = (self.query.clone(), self.cursor);
                q.insert_str(c, ch);
                self.apply_edit(q, c + ch.len(), cx);
            }
            _ => {}
        }
    }

    /// The text-editing keys. `None` if `key` isn't one of them. In compose
    /// mode line keys work on the current line and paste keeps newlines.
    fn edit_key(&self, key: &str, compose: bool, cx: &mut Context<Self>) -> Option<(String, usize)> {
        let mut q = self.query.clone();
        let mut c = self.cursor;
        let (start, end) = if compose {
            (line_start(&q, c), line_end(&q, c))
        } else {
            (0, q.len())
        };
        match key {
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
                q.replace_range(start..c, "");
                c = start;
            }
            "ctrl-k" => {
                // At the end of a line, join the next one.
                let end = if compose && c == end { next_boundary(&q, c).unwrap_or(c) } else { end };
                q.replace_range(c..end, "");
            }
            "left" | "ctrl-b" => c = prev_boundary(&q, c).unwrap_or(c),
            "right" | "ctrl-f" => c = next_boundary(&q, c).unwrap_or(c),
            "alt-left" => c = word_start(&q, c),
            "alt-right" => c = word_end(&q, c),
            "home" | "cmd-left" | "ctrl-a" => c = start,
            "end" | "cmd-right" | "ctrl-e" => c = end,
            "up" if compose => c = line_up(&q, c),
            "down" if compose => c = line_down(&q, c),
            "cmd-v" | "ctrl-v" | "shift-insert" => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    let text = if compose {
                        text.replace("\r\n", "\n").replace('\r', "\n")
                    } else {
                        text.replace(['\n', '\r', '\t'], " ")
                    };
                    q.insert_str(c, &text);
                    c += text.len();
                }
            }
            _ => return None,
        }
        Some((q, c))
    }

    fn apply_edit(&mut self, q: String, c: usize, cx: &mut Context<Self>) {
        self.cursor = c;
        if q != self.query {
            self.set_query(q, cx);
        } else {
            self.reveal_cursor();
            cx.notify();
        }
    }

    /// Text layout is only available after prepaint. The composer uses it to
    /// reveal the caret on the next frame, including inside wrapped paragraphs.
    fn reveal_cursor(&self) {
        if self.picker.as_ref().is_some_and(|p| p.compose()) {
            self.compose_reveal.set(true);
        }
    }

    /// Move the pane by `dy` px; down is negative. GPUI clamps it on paint.
    fn scroll_pane(&mut self, dy: f32, cx: &mut Context<Self>) {
        let o = self.pane_scroll.offset();
        self.pane_scroll.set_offset(point(o.x, o.y + px(dy)));
        cx.notify();
    }

    fn builtin(&mut self, b: Builtin, cx: &mut Context<Self>) {
        let page = self
            .picker
            .as_ref()
            .map(|p| ((p.window.height / p.theme.row_height) as usize).saturating_sub(3).max(1))
            .unwrap_or(8);
        let n = self.rows.len();
        let wrap = self.picker.as_ref().is_none_or(|p| p.wrap);
        let line = pane_line(&self.theme());
        let pane_page = (self.pane_scroll.bounds().size.height / px(1.) - line).max(line);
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
                if self.picker.as_ref().is_some_and(|p| p.has_list()) {
                    self.request_preview(cx);
                } else if self.pane.is_none() {
                    self.request_pane(cx);
                }
                cx.notify();
            }
            Builtin::ClearQuery => self.set_query(String::new(), cx),
            Builtin::Reload => self.reload(cx),
            Builtin::PreviewDown => self.scroll_pane(-line, cx),
            Builtin::PreviewUp => self.scroll_pane(line, cx),
            Builtin::PreviewPageDown => self.scroll_pane(-pane_page, cx),
            Builtin::PreviewPageUp => self.scroll_pane(pane_page, cx),
            Builtin::PreviewTop => {
                self.pane_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
            Builtin::PreviewBottom => {
                self.pane_scroll.scroll_to_bottom();
                cx.notify();
            }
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

    fn render_input(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        if let Some(spec) = self.picker.as_ref().filter(|p| p.compose()) {
            return self.render_compose(theme, spec, cx).into_any_element();
        }
        let spec = self.picker.as_ref();
        let has_list = spec.is_some_and(|p| p.has_list());
        let prompt = spec.map(|p| p.prompt.clone()).unwrap_or_default();
        let loading = spec
            .and_then(|p| self.data.get(&p.name))
            .is_some_and(|d| d.loading.iter().any(|l| *l));
        // Bar: a line before `after`. Block and underline: drawn on the
        // first character of `after`. With no visible character there (the
        // end of the text, or a space, which lays out at zero width alone in
        // a div), a fixed letter-wide cell instead.
        let (before, after) = self.query.split_at(self.cursor);
        let (under, after) = match (theme.cursor, after.chars().next()) {
            (CursorStyle::Bar, _) => (None, after),
            (_, Some(c)) => {
                let rest = &after[c.len_utf8()..];
                (Some(c).filter(|c| !c.is_whitespace()), rest)
            }
            (_, None) => (None, after),
        };
        let cell_h = theme.input_font_size * 1.25;
        let cell_w = theme.input_font_size * 0.6;
        let cursor = match (theme.cursor, under) {
            (CursorStyle::Bar, _) => div().w(px(2.)).h(px(cell_h)).bg(theme.accent).rounded(px(1.)),
            (CursorStyle::Block, Some(c)) => div()
                .bg(theme.accent)
                .text_color(theme.background)
                .child(c.to_string()),
            (CursorStyle::Block, None) => div().w(px(cell_w)).h(px(cell_h)).bg(theme.accent),
            (CursorStyle::Underline, Some(c)) => div()
                .border_b(px(2.))
                .border_color(theme.accent)
                .child(c.to_string()),
            (CursorStyle::Underline, None) => div()
                .w(px(cell_w))
                .h(px(cell_h))
                .border_b(px(2.))
                .border_color(theme.accent),
        };

        let text = if self.query.is_empty() {
            div()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(cursor)
                .child(
                    div()
                        .text_color(theme.muted)
                        .child(spec.map(|p| p.placeholder.clone()).unwrap_or_default()),
                )
        } else {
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
            .when(has_list, |d| {
                d.child(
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
            })
            .into_any_element()
    }

    /// A capped, scrollable text layout. The cursor is a block over the
    /// character under it; its measured position determines scroll reveal.
    fn render_compose(&self, theme: &Theme, spec: &PickerSpec, cx: &Context<Self>) -> impl IntoElement {
        let lh = compose_line(theme);
        let font = gpui::font(theme.font.clone());
        // The display text keeps a character at the cursor (a space at a line
        // end), so the layout has a position to draw the caret bar at.
        let (text, under) = compose_display(&self.query, self.cursor, &spec.placeholder);
        let at = self.cursor;
        let color = if self.query.is_empty() { theme.muted } else { theme.foreground };
        let style = theme.cursor;
        let runs = if style == CursorStyle::Block {
            // The character under the cursor, inverted. Text runs wrap with
            // the line, so no measuring.
            let mut runs = Vec::new();
            if at > 0 {
                runs.push(text_run(at, font.clone(), color, None));
            }
            runs.push(text_run(under, font.clone(), theme.background, Some(theme.accent)));
            let rest = text.len() - at - under;
            if rest > 0 {
                runs.push(text_run(rest, font, color, None));
            }
            runs
        } else {
            vec![text_run(text.len(), font, color, None)]
        };
        let text = StyledText::new(text).with_runs(runs);
        // Bar: 2px wide, centred on the line, like the filter box.
        // Underline: 2px under the character at the cursor.
        let caret_color = theme.accent;
        let caret_h = (theme.font_size * 1.25).min(lh);
        let char_w = theme.font_size * 0.6;
        let layout = text.layout().clone();
        let scroll = self.compose_scroll.clone();
        let reveal = self.compose_reveal.clone();
        let entity = cx.entity().downgrade();
        let session = self.session;
        let cursor = self.cursor;
        let lines = div()
            .id("compose")
            .flex_1()
            .min_w_0()
            .max_h(px(lh * spec.input.max_lines as f32))
            .overflow_y_scroll()
            .track_scroll(&self.compose_scroll)
            .line_height(px(lh))
            .child(
                // Flex keeps StyledText as a measured element rather than
                // folding it into gpui-ce's parent-owned inline fragments.
                div().relative().w_full().flex().flex_col().child(text).child(
                    canvas(|_, _, _| (), move |_, _, window, cx| {
                        let Some(caret) = layout.position_for_index(at) else { return };
                        let quad = match style {
                            CursorStyle::Block => None,
                            CursorStyle::Bar => Some(gpui::Bounds::new(
                                point(caret.x, caret.y + px((lh - caret_h) / 2.)),
                                gpui::size(px(2.), px(caret_h)),
                            )),
                            CursorStyle::Underline => {
                                // The next character's x, when it's on the same row.
                                let w = layout
                                    .position_for_index(at + under)
                                    .filter(|next| next.y == caret.y && next.x > caret.x)
                                    .map(|next| (next.x - caret.x) / px(1.))
                                    .unwrap_or(char_w);
                                Some(gpui::Bounds::new(
                                    point(caret.x, caret.y + px((lh + caret_h) / 2.) - px(2.)),
                                    gpui::size(px(w), px(2.)),
                                ))
                            }
                        };
                        if let Some(bounds) = quad {
                            // gpui-ce prefers PaintQuad::new; gpui 0.2 (macOS) only has fill.
                            #[allow(deprecated)]
                            window.paint_quad(gpui::fill(bounds, caret_color));
                        }
                        if !reveal.replace(false) {
                            return;
                        }
                        let viewport = scroll.bounds();
                        let offset = scroll.offset();
                        let y = caret_scroll_offset(
                            offset.y / px(1.), viewport.top() / px(1.),
                            viewport.size.height / px(1.), caret.y / px(1.), lh,
                        );
                        if (y - offset.y / px(1.)).abs() > 0.5 {
                            // Offsets changed after prepaint take effect next frame.
                            // Do not move a newer session or a subsequently edited caret.
                            cx.defer(move |cx| {
                                entity.update(cx, |this, cx| {
                                    if this.session == session && this.cursor == cursor && this.visible {
                                        this.compose_scroll.set_offset(point(offset.x, px(y)));
                                        cx.notify();
                                    }
                                }).ok();
                            });
                        }
                    }).absolute().size_full(),
                ),
            );

        let pad_y = ((input_height(theme) - lh) / 2.).max(6.);
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(10.))
            .px(px(theme.padding + 4.))
            .py(px(pad_y))
            .text_size(px(theme.font_size))
            .child(
                div()
                    .flex_none()
                    .line_height(px(lh))
                    .text_color(theme.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(spec.prompt.clone()),
            )
            .child(lines)
    }

    fn render_header(&self, theme: &Theme) -> Option<impl IntoElement> {
        let h = self.header.as_ref()?;
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(h.title.clone()),
            )
            .children(h.subtitle.clone().map(|s| {
                div()
                    .truncate()
                    .text_size(px(theme.font_size - 2.))
                    .text_color(theme.muted)
                    .child(s)
            }));
        let badge = h.badge.clone().map(|b| {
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
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .px(px(theme.padding + 4.))
                .py(px(8.))
                .border_b(px(theme.border_width))
                .border_color(theme.border)
                .child(text)
                .children(badge),
        )
    }

    /// The preview pane, beside the list or stacked over the input. With a
    /// list it shows the selected row; without one, the picker's one preview.
    fn render_pane(&self, theme: &Theme, spec: &PickerSpec, stacked: bool) -> Option<AnyElement> {
        if !spec.has_preview || !self.preview_visible {
            return None;
        }
        let shown = if spec.has_list() {
            self.selected_item()
                .and_then(|i| self.previews.get(&i.r))
                .cloned()
                .flatten()
        } else {
            self.pane.clone()
        };
        let pane_w = if stacked {
            spec.window.width
        } else {
            spec.window.width * spec.preview.width
        } - theme.padding * 2.;

        let mut content = div().flex_none().w_full().flex().flex_col().gap(px(8.));
        if let Some(shown) = shown {
            let p = &shown.p;
            if let Some(path) = &p.image {
                content = content.child(
                    img(path.clone())
                        .w(px(pane_w))
                        .h(px(pane_w * 0.625))
                        .object_fit(ObjectFit::Contain)
                        .rounded(px(6.)),
                );
            }
            if let Some(t) = &p.title {
                content = content.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(t.clone()),
                );
            }
            if let Some(doc) = &shown.md {
                content = content.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .text_color(theme.foreground)
                        .children(markdown::render(doc, theme)),
                );
            } else if let Some(t) = &p.text {
                let mut d = div().text_color(theme.foreground).text_size(px(theme.font_size - 1.));
                if p.mono {
                    d = d.font_family(theme.mono_font.clone());
                }
                content = content.child(d.child(t.clone()));
            }
            for (k, v) in &p.meta {
                content = content.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .text_size(px(theme.font_size - 2.))
                        .child(div().flex_none().text_color(theme.muted).child(k.clone()))
                        .child(div().min_w_0().text_color(theme.foreground).child(v.clone())),
                );
            }
        }

        let mut pane = div()
            .bg(theme.preview_background)
            .p(px(theme.padding))
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0();
        pane = if stacked {
            // A fraction of the whole panel, regardless of whether a list
            // follows. Default flex-shrink leaves room for a growing composer.
            pane.w_full()
                .flex_basis(relative(spec.preview.height))
                .border_b(px(theme.border_width))
                .border_color(theme.border)
        } else {
            pane.flex_none()
                .w(relative(spec.preview.width))
                .h_full()
                .border_l(px(theme.border_width))
                .border_color(theme.border)
        };
        Some(if spec.preview.scrolls() {
            pane.id("pane")
                .overflow_y_scroll()
                .track_scroll(&self.pane_scroll)
                .child(content)
                .into_any_element()
        } else {
            pane.overflow_hidden().child(content).into_any_element()
        })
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
        let has_list = spec.as_ref().is_none_or(|p| p.has_list());
        // Without a list there's nothing to sit beside, so the pane stacks.
        let stacked = spec
            .as_ref()
            .is_some_and(|p| p.preview.position == PanePosition::Above || !p.has_list());

        let error = self.error.as_ref().map(|err| {
            div()
                .p(px(10.))
                .rounded(px(8.))
                .bg(theme.background)
                .border(px(1.))
                .border_color(theme.error)
                .text_color(theme.error)
                .text_size(px(theme.font_size - 2.))
                .font_family(theme.mono_font.clone())
                .child(err.clone())
        });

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
            .children(self.render_header(&theme));
        if stacked && let Some(spec) = &spec {
            root = root.children(self.render_pane(&theme, spec, true));
        }

        if has_list {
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
            if let Some(err) = error {
                body = body.child(err.absolute().bottom(px(8.)).left(px(8.)).right(px(8.)));
            }
            body = body.relative().child(list);
            if !stacked && let Some(spec) = &spec {
                body = body.children(self.render_pane(&theme, spec, false));
            }
            root = root
                .child(self.render_input(&theme, cx))
                .child(div().flex_none().h(px(theme.border_width)).bg(theme.border))
                .child(body);
        } else {
            if let Some(err) = error {
                root = root.child(err.flex_none().mx(px(8.)).my(px(6.)));
            }
            root = root.child(self.render_input(&theme, cx));
        }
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

/// A figure space: as wide as a digit. Shown at the cursor where there is no
/// visible character (a line end, an empty box) or only a space, so a block
/// or underline cursor has a letter's width to cover.
const CURSOR_CELL: char = '\u{2007}';

/// Display-only cursor padding and tab replacement. Keep byte offsets intact
/// before the cursor so UTF-8 text and the submitted input are not modified.
/// Returns the text and the byte length of what is under the cursor.
fn compose_display(input: &str, cursor: usize, placeholder: &str) -> (String, usize) {
    let cell = CURSOR_CELL.len_utf8();
    if input.is_empty() {
        return (format!("{CURSOR_CELL}{placeholder}"), cell);
    }
    let mut text = input.replace('\t', " ");
    let under = match input[cursor..].chars().next() {
        None | Some('\n') => {
            text.insert(cursor, CURSOR_CELL);
            cell
        }
        Some(' ' | '\t') => {
            text.replace_range(cursor..cursor + 1, CURSOR_CELL.encode_utf8(&mut [0; 4]));
            cell
        }
        Some(ch) => ch.len_utf8(),
    };
    (text, under)
}

/// Smallest offset adjustment that keeps the actual caret's visual row in
/// view, even when its logical paragraph is taller than the viewport.
fn caret_scroll_offset(offset: f32, top: f32, height: f32, caret: f32, line: f32) -> f32 {
    if caret < top {
        offset + top - caret
    } else if caret + line > top + height {
        offset + top + height - caret - line
    } else {
        offset
    }
}

fn clamp_cursor(s: &str, c: usize) -> usize {
    let mut c = c.min(s.len());
    while !s.is_char_boundary(c) {
        c -= 1;
    }
    c
}

fn line_start(s: &str, c: usize) -> usize {
    s[..c].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

fn line_end(s: &str, c: usize) -> usize {
    s[c..].find('\n').map(|i| c + i).unwrap_or(s.len())
}

/// Byte offset of the `col`th char in `s[from..to]`, or `to` if the line is shorter.
fn at_column(s: &str, from: usize, to: usize, col: usize) -> usize {
    s[from..to]
        .char_indices()
        .nth(col)
        .map(|(i, _)| from + i)
        .unwrap_or(to)
}

/// Same column on the line above; the start of the text from the first line.
fn line_up(s: &str, c: usize) -> usize {
    let start = line_start(s, c);
    if start == 0 {
        return 0;
    }
    let col = s[start..c].chars().count();
    let prev = line_start(s, start - 1);
    at_column(s, prev, start - 1, col)
}

/// Same column on the line below; the end of the text from the last line.
fn line_down(s: &str, c: usize) -> usize {
    let end = line_end(s, c);
    if end == s.len() {
        return s.len();
    }
    let col = s[line_start(s, c)..c].chars().count();
    let next = end + 1;
    at_column(s, next, line_end(s, next), col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_wrapped_caret_not_paragraph_start() {
        // One paragraph spans twenty visual rows; the viewport shows four.
        assert_eq!(caret_scroll_offset(0., 100., 80., 480., 20.), -320.);
        // Moving to an earlier row reveals it again; visible rows do not jump.
        assert_eq!(caret_scroll_offset(-320., 100., 80., -220., 20.), 0.);
        assert_eq!(caret_scroll_offset(-320., 100., 80., 140., 20.), -320.);
        assert_eq!(caret_scroll_offset(0., 100., 80., 160., 20.), 0.);
    }

    #[test]
    fn compose_display_preserves_input_and_cursor_bytes() {
        let s = "é\t界\n\nlast\n";
        let at = "é\t界".len();
        let cell = CURSOR_CELL.len_utf8();
        let (display, under) = compose_display(s, at, "");
        assert_eq!(display, "é 界\u{2007}\n\nlast\n");
        assert_eq!(under, cell);
        assert_eq!(&display[..at], "é 界");
        assert_eq!(compose_display(s, 0, "").1, 'é'.len_utf8());
        assert_eq!(compose_display(s, s.len(), "").0, "é 界\n\nlast\n\u{2007}");
        assert_eq!(compose_display("", 0, "Reply…"), ("\u{2007}Reply…".into(), cell));
        // A space or tab under the cursor widens to a cell; the rest stays put.
        let (display, under) = compose_display("a b\tc", 1, "");
        assert_eq!((display.as_str(), under), ("a\u{2007}b c", cell));
        assert_eq!(compose_display("a b\tc", 3, "").0, "a b\u{2007}c");
        assert_eq!(s, "é\t界\n\nlast\n");
    }

    #[test]
    fn line_moves() {
        let s = "abc\nde\n\nfghij";
        assert_eq!(line_start(s, 5), 4);
        assert_eq!(line_end(s, 5), 6);
        assert_eq!(line_up(s, 2), 0); // first line -> start
        assert_eq!(line_down(s, 2), 6); // "abc"[2] -> end of "de"
        assert_eq!(line_down(s, 6), 7); // -> empty line
        assert_eq!(line_down(s, 7), 8); // -> start of "fghij"
        assert_eq!(line_up(s, 11), 7); // col 3 -> empty line
        assert_eq!(line_down(s, 11), s.len());
        assert_eq!(line_up(s, 5), 1);
    }
}
