# flick

A fast macOS launcher built on [GPUI](https://gpui.rs) (Zed's GPU UI framework)
where everything the launcher shows and does is defined in Lua.

The Rust side is a generic picker: a non-activating popup panel (like
Spotlight), a fuzzy-filtered virtual list (nucleo, fzf syntax), a preview pane
and a footer of key hints. Lua decides where items come from, what keys do and
what the preview shows.

## Run

```sh
cargo build --release
./target/release/flick daemon      # or: scripts/install.sh --agent (login agent)
flick toggle web                   # from skhd / Hammerspoon / a shell
```

- Config: `~/.config/flick/init.lua` (or `$FLICK_CONFIG`), the theme in
  `theme.lua` next to it, and picker modules under `~/.config/flick/lua/`. Saving any `.lua` file there reloads it.
- Log: `~/.cache/flick/flick.log` (Lua `print()` goes here too).
- CLI: `flick open <picker> [query]`, `toggle <picker>`, `hide`, `reload`,
  `list`, `quit`. It talks to the daemon over `~/.cache/flick/flick.sock`.

## Architecture

```
hotkey / CLI ──► UI thread (GPUI) ──requests──► Lua thread (mlua, Lua 5.4)
                 matching, render  ◄──items────  sources, actions, previews
```

Lua runs on its own thread, so a slow source never blocks typing or drawing.
Items are cached per picker and shown the moment the picker opens. Sources then
refresh in the background according to their `refresh` policy.

## Lua API

### Global options

```lua
flick.setup {
  theme = {
    background, foreground, muted, accent, selection, selection_foreground,
    border, match, preview_background, error,      -- "#rrggbb" / "#rrggbbaa"
    font, mono_font, font_size, input_font_size,
    row_height, radius, border_width, padding, icon_size,
    subtitle = "below" | "inline" | "hidden",
    blur = true,                                   -- native vibrancy behind translucent bg
  },
  window = {
    width, height,
    position = "center" | "top" | "bottom" | "top-left" | ... | { x = 0.5, y = 0.25 },
    offset = { x = 0, y = 0 },
    screen = "mouse" | "main",
  },
  preview = { width = 0.42, visible = true },
  -- Defaults: arrows, pageup/pagedown, cmd-up/cmd-down, escape. Add your own:
  keys = { ["ctrl-n"] = "down", ... },  -- down up page_down page_up first last
                                        -- close toggle_preview clear reload noop
  footer = true,                        -- key-hint bar at the bottom
  -- Per-picker overrides; win over the globals and the picker module.
  pickers = {
    web  = { hotkey = "hyper+g", preview = false, footer = false },
    clip = { preview = { width = 0.5 }, window = { position = "center" } },
  },  -- keys: hotkey, preview, footer, window, theme, prompt, placeholder
}
flick.bind("hyper+g", "web")           -- global hotkey ("hyper" = cmd+ctrl+alt, "meh" = ctrl+alt+shift)
```

### Pickers

```lua
flick.picker("name", {
  prompt = "❯", placeholder = "Search…",
  hotkey = "hyper+shift+g",

  -- One list...
  items = function(ctx) return { {title=..., ...}, ... } end,
  -- ...or several sources. A source with a prefix only joins in (alone) when
  -- the query starts with it, and is only loaded then.
  sources = {
    { name = "bookmarks", items = fn },
    { name = "history", prefix = "h:", items = fn, refresh = 60 },
  },
  -- refresh: "open" (default: reload on every open, showing the cached list
  -- meanwhile) | "never" (once per config load) | seconds.

  -- Extra rows computed from the typed text (not fuzzy-filtered). Return a
  -- list, or { items = {...}, exclusive = true } to hide the sources.
  query = function(q, ctx) return {...} end,
  query_position = "bottom" | "top",

  -- Keys -> functions. `enter` also runs with item == nil when nothing matches
  -- (use ctx.query). With a label, the key shows in the footer.
  actions = {
    enter = { label = "open", run = function(item, ctx) ... end },
    ["alt-enter"] = function(item, ctx) ... end,
  },

  preview = function(item, ctx)
    return { image = "/path.png", title = "...", text = "...", mono = false,
             meta = { {"kind", "bookmark"} } }
  end,

  window = {...}, theme = {...}, preview_window = {...},  -- per-picker overrides
})
```

**Items** are tables. The UI reads `title`, `subtitle`, `icon` (an image path,
or text such as an emoji or nerd-font glyph), `badge` and `match` (the text to
fuzzy-match instead of the title). Any other fields are yours: actions and
previews receive your original table.

With no `enter` action, flick opens `item.url` or `item.path`, or spawns
`item.cmd`.

**ctx** has `ctx.query`, `ctx.key` and `ctx.picker`. Its methods change what
happens after an action runs. By default the popup hides.
`ctx:keep_open()`, `ctx:set_query(q)`, `ctx:refresh()`, `ctx:open("picker", q)`.

### Helpers

| | |
|---|---|
| `flick.open(target, {app=, new=, background=, args={}})` | `/usr/bin/open` |
| `flick.spawn(cmd, {cwd=, env=})` | fire and forget. A string runs through `sh -c`; a table is argv |
| `flick.run(cmd, {input=, cwd=, env=})` | → `stdout, code, stderr` |
| `flick.osascript(src, lang?)` | → `stdout, code` |
| `flick.sqlite(path, sql, params?, {copy=true})` | → rows. Snapshots the DB first, so locked browser DBs work |
| `flick.http.get(url, {timeout=, headers=})` | → `body, status` |
| `flick.json.decode / encode / read(path)` | |
| `flick.read_file / write_file / exists / mtime / list_dir / mkdir / expand` | |
| `flick.clipboard.get / set` | |
| `flick.url_encode / sha1 / md5` | |
| `flick.notify(title, body)`, `flick.log(msg)` | |
| `flick.trim / split / starts_with / ends_with / walk` | |
| `flick.home / config_dir / cache_dir` | |

## Layout

```
src/
  main.rs      CLI + daemon wiring (window, IPC, hotkeys, config watcher)
  ui.rs        the launcher view: input, list, preview, footer, key handling
  lua/         Lua runtime thread, config parsing, flick.* API, prelude.lua
  matcher.rs   nucleo fuzzy matching + highlight ranges
  platform.rs  AppKit bits: accessory app, show/hide/position the panel
  hotkeys.rs   global hotkeys (Carbon, no Accessibility permission)
  ipc.rs       unix-socket command protocol
config/        example config (symlinked to ~/.config/flick)
```
