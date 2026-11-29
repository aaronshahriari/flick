//! The Lua runtime lives on its own thread. The UI talks to it with
//! [`Request`]s and awaits the reply, so a slow source (a big SQLite query, an
//! HTTP call) can never stall rendering or typing.

mod api;

pub use api::expand;

use crate::config::*;
use crate::model::*;
use mlua::{Function, Lua, RegistryKey, Table, Value};
use nucleo_matcher::Utf32String;
use smol::channel::Sender;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub type Reply<T> = Sender<Result<T, String>>;

pub enum Request {
    Load {
        reply: Reply<Config>,
    },
    Source {
        picker: String,
        source: usize,
        reply: Reply<Vec<Item>>,
    },
    Query {
        picker: String,
        query: String,
        reply: Reply<QueryResult>,
    },
    Action {
        picker: String,
        key: String,
        item: Option<ItemRef>,
        query: String,
        reply: Reply<ActionOutcome>,
    },
    Preview {
        picker: String,
        item: ItemRef,
        reply: Reply<Option<Preview>>,
    },
}

#[derive(Clone)]
pub struct LuaHandle {
    tx: std::sync::mpsc::Sender<Request>,
}

impl LuaHandle {
    pub fn spawn(config_path: PathBuf) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<Request>();
        std::thread::Builder::new()
            .name("flick-lua".into())
            .spawn(move || {
                let mut rt = Runtime::new(config_path);
                for req in rx {
                    rt.handle(req);
                }
            })
            .expect("spawn lua thread");
        Self { tx }
    }

    async fn call<T>(&self, make: impl FnOnce(Reply<T>) -> Request) -> Result<T, String> {
        let (tx, rx) = smol::channel::bounded(1);
        self.tx
            .send(make(tx))
            .map_err(|_| "lua thread is gone".to_string())?;
        rx.recv()
            .await
            .map_err(|_| "lua thread dropped the request".to_string())?
    }

    pub async fn load(&self) -> Result<Config, String> {
        self.call(|reply| Request::Load { reply }).await
    }

    pub async fn source(&self, picker: String, source: usize) -> Result<Vec<Item>, String> {
        self.call(|reply| Request::Source {
            picker,
            source,
            reply,
        })
        .await
    }

    pub async fn query(&self, picker: String, query: String) -> Result<QueryResult, String> {
        self.call(|reply| Request::Query {
            picker,
            query,
            reply,
        })
        .await
    }

    pub async fn action(
        &self,
        picker: String,
        key: String,
        item: Option<ItemRef>,
        query: String,
    ) -> Result<ActionOutcome, String> {
        self.call(|reply| Request::Action {
            picker,
            key,
            item,
            query,
            reply,
        })
        .await
    }

    pub async fn preview(&self, picker: String, item: ItemRef) -> Result<Option<Preview>, String> {
        self.call(|reply| Request::Preview {
            picker,
            item,
            reply,
        })
        .await
    }
}

/// The Lua list a set of items came from, kept so an `ItemRef` can be turned
/// back into the user's table.
struct Slot {
    current: (u32, RegistryKey),
    previous: Option<(u32, RegistryKey)>,
}

struct Runtime {
    config_path: PathBuf,
    lua: Lua,
    slots: HashMap<(String, u32), Slot>,
    next_version: u32,
}

impl Runtime {
    fn new(config_path: PathBuf) -> Self {
        Self {
            config_path,
            lua: Lua::new(),
            slots: HashMap::new(),
            next_version: 1,
        }
    }

    fn handle(&mut self, req: Request) {
        match req {
            Request::Load { reply } => {
                let r = self.load().map_err(|e| e.to_string());
                reply.try_send(r).ok();
            }
            Request::Source {
                picker,
                source,
                reply,
            } => {
                let t = std::time::Instant::now();
                let r = self.source(&picker, source).map_err(|e| e.to_string());
                if let Ok(items) = &r {
                    crate::log(&format!(
                        "{picker}: source {source} -> {} items in {:.1?}",
                        items.len(),
                        t.elapsed()
                    ));
                }
                reply.try_send(r).ok();
            }
            Request::Query {
                picker,
                query,
                reply,
            } => {
                let r = self.query(&picker, &query).map_err(|e| e.to_string());
                reply.try_send(r).ok();
            }
            Request::Action {
                picker,
                key,
                item,
                query,
                reply,
            } => {
                let r = self
                    .action(&picker, &key, item, &query)
                    .map_err(|e| e.to_string());
                reply.try_send(r).ok();
            }
            Request::Preview {
                picker,
                item,
                reply,
            } => {
                let r = self.preview(&picker, item).map_err(|e| e.to_string());
                reply.try_send(r).ok();
            }
        }
    }

    /// Fresh VM every load, so a reload really starts from a clean slate.
    fn load(&mut self) -> anyhow::Result<Config> {
        let lua = Lua::new();
        let config_dir = self
            .config_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        api::install(&lua, &config_dir)?;

        // require("foo") / require("pickers.web") resolve inside the config dir.
        let package: Table = lua.globals().get("package")?;
        let dir = config_dir.to_string_lossy();
        let old: String = package.get("path")?;
        package.set(
            "path",
            format!("{dir}/?.lua;{dir}/?/init.lua;{dir}/lua/?.lua;{dir}/lua/?/init.lua;{old}"),
        )?;

        lua.load(include_str!("prelude.lua"))
            .set_name("@flick/prelude.lua")
            .exec()?;

        let src = std::fs::read_to_string(&self.config_path).map_err(|e| {
            anyhow::anyhow!("can't read {}: {e}", self.config_path.display())
        })?;
        lua.load(src)
            .set_name(format!("@{}", self.config_path.display()))
            .exec()?;

        let config = read_config(&lua)?;
        self.lua = lua;
        self.slots.clear();
        Ok(config)
    }

    fn flick(&self) -> mlua::Result<Table> {
        self.lua.globals().get("flick")
    }

    fn picker_table(&self, name: &str) -> anyhow::Result<Table> {
        let pickers: Table = self.flick()?.get("_pickers")?;
        pickers
            .get::<Option<Table>>(name)?
            .ok_or_else(|| anyhow::anyhow!("no picker named {name:?}"))
    }

    fn source_items_fn(&self, picker: &Table, source: usize) -> anyhow::Result<Value> {
        if let Some(sources) = picker.get::<Option<Table>>("sources")? {
            let s: Table = sources.get(source + 1)?;
            Ok(s.get("items")?)
        } else {
            Ok(picker.get("items")?)
        }
    }

    fn store(&mut self, picker: &str, source: u32, list: Table) -> anyhow::Result<u32> {
        let version = self.next_version;
        self.next_version = self.next_version.wrapping_add(1).max(1);
        let key = self.lua.create_registry_value(list)?;
        let slot_key = (picker.to_string(), source);
        let previous = self.slots.remove(&slot_key).map(|s| s.current);
        self.slots.insert(
            slot_key,
            Slot {
                current: (version, key),
                previous,
            },
        );
        self.lua.expire_registry_values();
        Ok(version)
    }

    fn lookup(&self, picker: &str, r: ItemRef) -> anyhow::Result<Value> {
        let slot = self
            .slots
            .get(&(picker.to_string(), r.source))
            .ok_or_else(|| anyhow::anyhow!("item list is gone (config reloaded?)"))?;
        let key = if slot.current.0 == r.version {
            &slot.current.1
        } else if let Some((v, k)) = &slot.previous
            && *v == r.version
        {
            k
        } else {
            anyhow::bail!("item list changed underneath the selection; try again");
        };
        let list: Table = self.lua.registry_value(key)?;
        Ok(list.get(r.index as i64 + 1)?)
    }

    fn source(&mut self, picker: &str, source: usize) -> anyhow::Result<Vec<Item>> {
        let ptable = self.picker_table(picker)?;
        let ctx = self.lua.create_table()?;
        ctx.set("picker", picker)?;
        let list: Table = match self.source_items_fn(&ptable, source)? {
            Value::Function(f) => match f.call::<Value>(ctx)? {
                Value::Table(t) => t,
                Value::Nil => self.lua.create_table()?,
                other => anyhow::bail!("items() must return a table, got {}", other.type_name()),
            },
            Value::Table(t) => t,
            Value::Nil => self.lua.create_table()?,
            other => anyhow::bail!("items must be a function or table, got {}", other.type_name()),
        };
        let version = self.store(picker, source as u32, list.clone())?;
        convert_items(&self.lua, &list, source as u32, version)
    }

    fn query(&mut self, picker: &str, query: &str) -> anyhow::Result<QueryResult> {
        let ptable = self.picker_table(picker)?;
        let Some(f) = ptable.get::<Option<Function>>("query")? else {
            return Ok(QueryResult::default());
        };
        let ctx = self.lua.create_table()?;
        ctx.set("picker", picker)?;
        let (list, exclusive) = match f.call::<Value>((query, ctx))? {
            Value::Table(t) => {
                if let Some(items) = t.get::<Option<Table>>("items")? {
                    (items, t.get::<Option<bool>>("exclusive")?.unwrap_or(false))
                } else {
                    (t, false)
                }
            }
            _ => (self.lua.create_table()?, false),
        };
        let version = self.store(picker, DYNAMIC, list.clone())?;
        Ok(QueryResult {
            items: convert_items(&self.lua, &list, DYNAMIC, version)?,
            exclusive,
        })
    }

    fn action(
        &mut self,
        picker: &str,
        key: &str,
        item: Option<ItemRef>,
        query: &str,
    ) -> anyhow::Result<ActionOutcome> {
        let ptable = self.picker_table(picker)?;
        let flick = self.flick()?;

        let handler: Option<Function> = match ptable.get::<Option<Table>>("actions")? {
            Some(actions) => match actions.get::<Value>(key)? {
                Value::Function(f) => Some(f),
                Value::Table(t) => t.get::<Option<Function>>("run")?,
                _ => None,
            },
            None => None,
        };
        let handler = match handler {
            Some(h) => h,
            None if key == "enter" => flick.get("_default_enter")?,
            None => return Ok(ActionOutcome::default()),
        };

        let item_value = match item {
            Some(r) => self.lookup(picker, r)?,
            None => Value::Nil,
        };
        let ctx = self.make_ctx(picker, query, key)?;
        handler.call::<()>((item_value, ctx.clone()))?;

        Ok(ActionOutcome {
            keep_open: ctx.get::<Option<bool>>("_keep_open")?.unwrap_or(false),
            set_query: ctx.get("_query")?,
            refresh: ctx.get::<Option<bool>>("_refresh")?.unwrap_or(false),
            open_picker: ctx
                .get::<Option<String>>("_open")?
                .map(|p| Ok::<_, mlua::Error>((p, ctx.get::<Option<String>>("_open_query")?)))
                .transpose()?,
        })
    }

    fn make_ctx(&self, picker: &str, query: &str, key: &str) -> anyhow::Result<Table> {
        let t = self.lua.create_table()?;
        t.set("picker", picker)?;
        t.set("query", query)?;
        t.set("key", key)?;
        let mk: Function = self.flick()?.get("_ctx")?;
        Ok(mk.call(t)?)
    }

    fn preview(&mut self, picker: &str, r: ItemRef) -> anyhow::Result<Option<Preview>> {
        let ptable = self.picker_table(picker)?;
        let Some(f) = ptable.get::<Option<Function>>("preview")? else {
            return Ok(None);
        };
        let item = self.lookup(picker, r)?;
        let ctx = self.make_ctx(picker, "", "preview")?;
        Ok(match f.call::<Value>((item, ctx))? {
            Value::Table(t) => Some(Preview {
                image: t
                    .get::<Option<String>>("image")?
                    .map(|p| expand(&p))
                    .filter(|p| p.exists()),
                title: t.get("title")?,
                text: t.get("text")?,
                mono: t.get::<Option<bool>>("mono")?.unwrap_or(false),
                meta: read_meta(t.get("meta")?)?,
            }),
            Value::String(s) => Some(Preview {
                text: Some(s.to_string_lossy().to_string()),
                ..Default::default()
            }),
            _ => None,
        })
    }
}

/// `meta = { {"Kind", "bookmark"}, {"Added", "2024-01-01"} }` or a map.
fn read_meta(v: Value) -> mlua::Result<Vec<(String, String)>> {
    let Value::Table(t) = v else {
        return Ok(vec![]);
    };
    let mut out = vec![];
    for pair in t.clone().sequence_values::<Table>() {
        let pair = pair?;
        out.push((pair.get::<String>(1)?, pair.get::<String>(2)?));
    }
    if out.is_empty() {
        for pair in t.pairs::<String, String>() {
            out.push(pair?);
        }
        out.sort();
    }
    Ok(out)
}

fn convert_items(lua: &Lua, list: &Table, source: u32, version: u32) -> anyhow::Result<Vec<Item>> {
    let len = list.raw_len();
    let mut out = Vec::with_capacity(len);
    for i in 1..=len {
        let v: Value = list.raw_get(i)?;
        let t = match v {
            Value::Table(t) => t,
            Value::String(s) => {
                // Allow plain strings; promote them so actions still get a table.
                let t = lua.create_table()?;
                t.set("title", s)?;
                list.raw_set(i, t.clone())?;
                t
            }
            _ => continue,
        };
        let title: String = match t.get::<Option<String>>("title")? {
            Some(s) => s,
            None => t.get::<Option<String>>("text")?.unwrap_or_default(),
        };
        let match_text: Option<String> = t.get("match")?;
        let title_chars = title.chars().count() as u32;
        let (haystack, title_chars) = match match_text {
            Some(m) => {
                let tc = if m.starts_with(&title) { title_chars } else { 0 };
                (Utf32String::from(m.as_str()), tc)
            }
            None => (Utf32String::from(title.as_str()), title_chars),
        };
        let icon = t.get::<Option<String>>("icon")?.map(|s| {
            if s.starts_with('/') || s.starts_with("~/") {
                Icon::Image(expand(&s))
            } else {
                Icon::Text(s.into())
            }
        });
        out.push(Item {
            r: ItemRef {
                source,
                version,
                index: (i - 1) as u32,
            },
            title: title.into(),
            subtitle: t.get::<Option<String>>("subtitle")?.map(Into::into),
            badge: t.get::<Option<String>>("badge")?.map(Into::into),
            icon,
            haystack,
            title_chars,
        });
    }
    Ok(out)
}

// ── config parsing ──────────────────────────────────────────────────────────

fn read_config(lua: &Lua) -> anyhow::Result<Config> {
    let flick: Table = lua.globals().get("flick")?;
    let setup: Table = flick.get("_setup")?;

    let theme = parse_theme(setup.get("theme")?, &Theme::default())?;
    let window = parse_window(setup.get("window")?, &WindowCfg::default())?;
    let preview = parse_preview(setup.get("preview")?, &PreviewCfg::default())?;

    let mut keys = default_keys();
    if let Some(t) = setup.get::<Option<Table>>("keys")? {
        for pair in t.pairs::<String, String>() {
            let (k, v) = pair?;
            match Builtin::parse(&v) {
                Some(b) => {
                    keys.insert(normalize_key(&k), b);
                }
                None => anyhow::bail!("keys: unknown command {v:?} for {k:?}"),
            }
        }
    }

    let footer = setup.get::<Option<bool>>("footer")?.unwrap_or(true);
    let wrap = setup.get::<Option<bool>>("wrap")?.unwrap_or(true);

    let mut hotkeys = vec![];
    let binds: Table = flick.get("_binds")?;
    for b in binds.sequence_values::<Table>() {
        let b = b?;
        hotkeys.push((b.get::<String>(1)?, b.get::<String>(2)?));
    }

    // Per-picker overrides from the main config:
    //   flick.setup{ pickers = { web = { preview = false, window = {...} } } }
    // These win over both the globals and whatever the picker module set.
    let overrides: Option<Table> = setup.get("pickers")?;

    let mut pickers = vec![];
    let order: Table = flick.get("_order")?;
    let ptables: Table = flick.get("_pickers")?;
    for name in order.sequence_values::<String>() {
        let name = name?;
        let t: Table = ptables.get(name.as_str())?;
        let ov: Option<Table> = match &overrides {
            Some(o) => o.get(name.as_str())?,
            None => None,
        };
        let mut spec = parse_picker(&name, &t, &theme, &window, &preview, footer)
            .map_err(|e| anyhow::anyhow!("picker {name:?}: {e}"))?;
        spec.wrap = t.get::<Option<bool>>("wrap")?.unwrap_or(wrap);
        let mut hotkey: Option<String> = t.get("hotkey")?;
        if let Some(ov) = &ov {
            apply_overrides(&mut spec, ov)
                .map_err(|e| anyhow::anyhow!("pickers.{name}: {e}"))?;
            if let Some(hk) = ov.get::<Option<String>>("hotkey")? {
                hotkey = Some(hk);
            }
        }
        if let Some(hk) = hotkey {
            hotkeys.push((hk, name.clone()));
        }
        // Theme and footer are final now, so we know how tall n rows are.
        if let Some(n) = spec.window.max_rows {
            spec.window.height = crate::ui::height_for_rows(&spec.theme, spec.footer, n);
        }
        pickers.push(spec);
    }

    Ok(Config {
        theme,
        keys,
        hotkeys,
        pickers,
    })
}

fn parse_picker(
    name: &str,
    t: &Table,
    theme: &Theme,
    window: &WindowCfg,
    preview: &PreviewCfg,
    footer: bool,
) -> anyhow::Result<PickerSpec> {
    let mut sources = vec![];
    if let Some(list) = t.get::<Option<Table>>("sources")? {
        for (i, s) in list.sequence_values::<Table>().enumerate() {
            let s = s?;
            sources.push(SourceSpec {
                name: s
                    .get::<Option<String>>("name")?
                    .unwrap_or_else(|| format!("source{}", i + 1)),
                prefix: s.get("prefix")?,
                refresh: parse_refresh(s.get("refresh")?)?,
            });
        }
    } else if !t.get::<Value>("items")?.is_nil() {
        sources.push(SourceSpec {
            name: "items".into(),
            prefix: None,
            refresh: parse_refresh(t.get("refresh")?)?,
        });
    }

    let mut actions = vec![];
    if let Some(a) = t.get::<Option<Table>>("actions")? {
        for pair in a.pairs::<String, Value>() {
            let (key, v) = pair?;
            let label = match &v {
                Value::Table(t) => t.get::<Option<String>>("label")?,
                _ => None,
            };
            actions.push(ActionSpec {
                key: normalize_key(&key),
                label,
            });
        }
        // Stable footer order: enter first, then alphabetical.
        actions.sort_by(|a, b| (a.key != "enter", &a.key).cmp(&(b.key != "enter", &b.key)));
    }

    Ok(PickerSpec {
        name: name.to_string(),
        prompt: t
            .get::<Option<String>>("prompt")?
            .unwrap_or_else(|| format!("{name} ❯")),
        placeholder: t
            .get::<Option<String>>("placeholder")?
            .unwrap_or_else(|| "Search…".into()),
        sources,
        has_query_fn: t.get::<Option<Function>>("query")?.is_some(),
        query_rows_on_top: t.get::<Option<String>>("query_position")?.as_deref() == Some("top"),
        actions,
        has_preview: t.get::<Option<Function>>("preview")?.is_some(),
        window: parse_window(t.get("window")?, window)?,
        theme: parse_theme(t.get("theme")?, theme)?,
        preview: parse_preview(t.get("preview_window")?, preview)?,
        footer: t.get::<Option<bool>>("footer")?.unwrap_or(footer),
        wrap: true,
    })
}

/// `pickers = { web = {...} }` entry: preview, footer, wrap, window, theme, prompt,
/// placeholder (hotkey is handled by the caller).
fn apply_overrides(spec: &mut PickerSpec, ov: &Table) -> anyhow::Result<()> {
    spec.preview = parse_preview(ov.get("preview")?, &spec.preview)?;
    spec.window = parse_window(ov.get("window")?, &spec.window)?;
    spec.theme = parse_theme(ov.get("theme")?, &spec.theme)?;
    if let Some(f) = ov.get::<Option<bool>>("footer")? {
        spec.footer = f;
    }
    if let Some(w) = ov.get::<Option<bool>>("wrap")? {
        spec.wrap = w;
    }
    if let Some(p) = ov.get::<Option<String>>("prompt")? {
        spec.prompt = p;
    }
    if let Some(p) = ov.get::<Option<String>>("placeholder")? {
        spec.placeholder = p;
    }
    Ok(())
}

fn parse_refresh(v: Value) -> anyhow::Result<Refresh> {
    Ok(match v {
        Value::Nil => Refresh::OnOpen,
        Value::Boolean(true) => Refresh::OnOpen,
        Value::Boolean(false) => Refresh::Never,
        Value::Integer(n) => Refresh::Every(n as f64),
        Value::Number(n) => Refresh::Every(n),
        Value::String(s) => match &*s.to_str()? {
            "open" | "always" => Refresh::OnOpen,
            "never" | "once" => Refresh::Never,
            other => anyhow::bail!("refresh: expected \"open\", \"never\" or seconds, got {other:?}"),
        },
        other => anyhow::bail!("refresh: unexpected {}", other.type_name()),
    })
}

/// Lua users write "alt+enter" or "alt-enter"; GPUI keystrokes unparse as
/// "alt-enter". Also accept "return"/"esc" aliases.
pub fn normalize_key(k: &str) -> String {
    let k = k.trim().to_lowercase();
    let parts: Vec<&str> = k.split(['+', '-']).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        // "-" or "+" themselves
        return k;
    }
    let (key, mods) = parts.split_last().unwrap();
    let key = match *key {
        "return" | "cr" => "enter",
        "esc" => "escape",
        "bs" => "backspace",
        k => k,
    };
    let mut mods: Vec<&str> = mods
        .iter()
        .map(|m| match *m {
            "option" | "opt" | "meta" => "alt",
            // One name for the platform key: Cmd on macOS, Super on Linux.
            "command" | "super" | "cmd" | "win" => "cmd",
            "control" | "ctl" => "ctrl",
            m => m,
        })
        .collect();
    // GPUI's unparse order: fn, ctrl, alt, cmd, shift.
    let rank = |m: &str| match m {
        "fn" => 0,
        "ctrl" => 1,
        "alt" => 2,
        "cmd" => 3,
        "shift" => 4,
        _ => 5,
    };
    mods.sort_by_key(|m| rank(m));
    mods.dedup();
    let mut s = mods.join("-");
    if !s.is_empty() {
        s.push('-');
    }
    s.push_str(key);
    s
}

fn num(t: &Table, k: &str) -> mlua::Result<Option<f32>> {
    Ok(t.get::<Option<f64>>(k)?.map(|v| v as f32))
}

fn col(t: &Table, k: &str, base: gpui::Hsla) -> anyhow::Result<gpui::Hsla> {
    match t.get::<Option<String>>(k)? {
        Some(s) => parse_color(&s).ok_or_else(|| anyhow::anyhow!("theme.{k}: bad color {s:?}")),
        None => Ok(base),
    }
}

fn parse_theme(t: Option<Table>, base: &Theme) -> anyhow::Result<Theme> {
    let Some(t) = t else { return Ok(base.clone()) };
    Ok(Theme {
        background: col(&t, "background", base.background)?,
        foreground: col(&t, "foreground", base.foreground)?,
        muted: col(&t, "muted", base.muted)?,
        accent: col(&t, "accent", base.accent)?,
        selection: col(&t, "selection", base.selection)?,
        selection_foreground: col(&t, "selection_foreground", base.selection_foreground)?,
        border: col(&t, "border", base.border)?,
        matched: col(&t, "match", base.matched)?,
        preview_background: col(&t, "preview_background", base.preview_background)?,
        error: col(&t, "error", base.error)?,
        font: t
            .get::<Option<String>>("font")?
            .map(Into::into)
            .unwrap_or_else(|| base.font.clone()),
        mono_font: t
            .get::<Option<String>>("mono_font")?
            .map(Into::into)
            .unwrap_or_else(|| base.mono_font.clone()),
        font_size: num(&t, "font_size")?.unwrap_or(base.font_size),
        input_font_size: num(&t, "input_font_size")?.unwrap_or(base.input_font_size),
        row_height: num(&t, "row_height")?.unwrap_or(base.row_height),
        radius: num(&t, "radius")?.unwrap_or(base.radius),
        border_width: num(&t, "border_width")?.unwrap_or(base.border_width),
        padding: num(&t, "padding")?.unwrap_or(base.padding),
        blur: t.get::<Option<bool>>("blur")?.unwrap_or(base.blur),
        subtitle: match t.get::<Option<String>>("subtitle")?.as_deref() {
            None => base.subtitle,
            Some("below") => SubtitleMode::Below,
            Some("inline") => SubtitleMode::Inline,
            Some("hidden") | Some("none") => SubtitleMode::Hidden,
            Some(o) => anyhow::bail!("theme.subtitle: expected below/inline/hidden, got {o:?}"),
        },
        icon_size: num(&t, "icon_size")?.unwrap_or(base.icon_size),
    })
}

fn parse_window(t: Option<Table>, base: &WindowCfg) -> anyhow::Result<WindowCfg> {
    let Some(t) = t else { return Ok(base.clone()) };
    let mut w = base.clone();
    if let Some(v) = num(&t, "width")? {
        w.width = v;
    }
    if let Some(v) = num(&t, "height")? {
        w.height = v;
        // A height set here beats a max_rows inherited from further out.
        w.max_rows = None;
    }
    if let Some(v) = t.get::<Option<u32>>("max_rows")? {
        w.max_rows = Some(v.max(1));
    }
    match t.get::<Value>("position")? {
        Value::Nil => {}
        Value::String(s) => {
            let (x, y) = match &*s.to_str()? {
                "center" | "centre" => (0.5, 0.5),
                "top" => (0.5, 0.2),
                "bottom" => (0.5, 0.85),
                "top-left" => (0.0, 0.0),
                "top-right" => (1.0, 0.0),
                "bottom-left" => (0.0, 1.0),
                "bottom-right" => (1.0, 1.0),
                "left" => (0.0, 0.5),
                "right" => (1.0, 0.5),
                o => anyhow::bail!("window.position: unknown {o:?}"),
            };
            w.x = x;
            w.y = y;
        }
        Value::Table(p) => {
            w.x = num(&p, "x")?.unwrap_or(w.x);
            w.y = num(&p, "y")?.unwrap_or(w.y);
        }
        o => anyhow::bail!("window.position: unexpected {}", o.type_name()),
    }
    if let Some(off) = t.get::<Option<Table>>("offset")? {
        w.offset_x = num(&off, "x")?.unwrap_or(0.0);
        w.offset_y = num(&off, "y")?.unwrap_or(0.0);
    }
    match t.get::<Option<String>>("screen")?.as_deref() {
        None => {}
        Some("mouse") => w.screen = ScreenSel::Mouse,
        Some("main") | Some("primary") => w.screen = ScreenSel::Main,
        Some(o) => anyhow::bail!("window.screen: expected mouse/main, got {o:?}"),
    }
    Ok(w)
}

fn parse_preview(v: Value, base: &PreviewCfg) -> anyhow::Result<PreviewCfg> {
    let mut p = base.clone();
    match v {
        Value::Nil => {}
        Value::Boolean(b) => p.visible = b,
        Value::Table(t) => {
            if let Some(w) = num(&t, "width")? {
                p.width = w.clamp(0.1, 0.9);
            }
            if let Some(v) = t.get::<Option<bool>>("visible")? {
                p.visible = v;
            }
        }
        o => anyhow::bail!("preview: unexpected {}", o.type_name()),
    }
    Ok(p)
}
