<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/mark-dark.png">
    <img src="assets/mark-light.png" width="200" alt="flick">
  </picture>
</p>

<h1 align="center">flick</h1>

<p align="center">A fast launcher. Lua decides what it shows.</p>

<p align="center">
  <sub>
    <a href="LICENSE">MIT</a>
    &nbsp;·&nbsp; macOS
    &nbsp;·&nbsp; Linux
    &nbsp;·&nbsp; <a href="https://gpui.rs">GPUI</a>
  </sub>
</p>

---

<table>
<tr>
<td width="50%" valign="top">

**Install**

```sh
# binary, and a config if you don't have one
curl -fsSL https://raw.githubusercontent.com/aaronshahriari/flick/master/install.sh | sh

# also start at login
curl -fsSL https://raw.githubusercontent.com/aaronshahriari/flick/master/install.sh | sh -s -- --agent
```

Same command on macOS and Linux. From a checkout: `./install.sh`.

Needs [Rust](https://rustup.rs). On Linux, also `wayland libxkbcommon libxkbcommon-x11 libxcb fontconfig freetype2` and a Vulkan driver.

An existing config is left alone.

</td>
<td width="50%" valign="top">

**Open**

```sh
flick toggle web
```

`open`, `toggle`, and `reload` start the daemon if it isn't running.

```
# Hyprland
bind = SUPER, G, exec, flick toggle web

# skhd
hyper - g : flick toggle web
```

macOS can bind in config: `hotkey = "hyper+g"`. No Accessibility permission.
Linux ignores `hotkey`. Bind the CLI. `cmd` means Super.

Wayland draws a layer-shell overlay, or a normal window if the compositor has none. Click outside to dismiss.

</td>
</tr>
</table>

---

## Config

| | |
|---|---|
| Entry | `$FLICK_CONFIG`, else `$XDG_CONFIG_HOME/flick/init.lua`, else `~/.config/flick/init.lua` |
| Modules | beside `init.lua`, or under `lua/`. `require "web"` loads `lua/web.lua` |
| Log | `~/.cache/flick/flick.log`. Lua `print` goes here |
| Socket | `~/.cache/flick/flick.sock` |
| Binary | `~/.local/bin/flick` |

```
~/.config/flick/
├── init.lua       setup, and which pickers to load
├── theme.lua      colours, type, sizes
└── lua/
    └── web.lua    bookmarks, h: history, search
```

`themes/night.lua` is `require("themes.night")`. Saving any `.lua` here reloads. Errors show in the popup and the log.

The installer copies this tree. The shipped picker is `web`.

### init.lua

```lua
flick.setup {
  theme = require("theme"),
  window = {
    width = 760,
    max_rows = 5,                 -- or height = 560. a picker's own value wins
    position = "top",             -- center top bottom left right
                                  -- top-left top-right bottom-left bottom-right
                                  -- or { x = 0.5, y = 0.25 }   0 = edge, 1 = far edge
    offset = { x = 0, y = 0 },    -- px, after position
    screen = "mouse",             -- mouse | main
  },
  preview = { width = 0.42, visible = false },
  keys = { ["ctrl-n"] = "down", ["ctrl-p"] = "up" },
  footer = true,                  -- key-hint bar
  wrap = false,                   -- true: down on the last row jumps to the top
  pickers = {                     -- wins over the picker module
    web = { hotkey = "hyper+g", preview = false, footer = false },
  },
}

require("web").setup()
flick.bind("hyper+g", "web")      -- macOS. same as hotkey above
```

**Theme.** `"#rrggbb"` or `"#rrggbbaa"`. Below `ff` is see-through. `blur = true` blurs behind it. On Hyprland that also needs `decoration:blur`.

`background` `foreground` `muted` `accent` `selection` `selection_foreground` `border` `match` `preview_background` `error`
`font` `mono_font` `font_size` `input_font_size` `row_height` `subtitle` (`below` `inline` `hidden`) `icon_size` `radius` `border_width` `padding` `blur`

`font` is an installed family.

**Keys.** Defaults: arrows, page up/down, `cmd-up`, `cmd-down`, escape.
`down` `up` `page_down` `page_up` `first` `last` `close` `toggle_preview` `clear` `reload` `noop`

`hyper` is cmd+ctrl+alt. `meh` is ctrl+alt+shift. `cmd`, `super`, and `win` are one key.

Override keys: `hotkey` `preview` `footer` `wrap` `window` `theme` `prompt` `placeholder`.

### Picker

One file, loaded from `init.lua`.

```lua
flick.picker("name", {
  prompt = "❯",
  placeholder = "Search…",
  hotkey = "hyper+shift+g",       -- macOS only

  items = function(ctx) return { { title = "…", url = "…" } } end,
  -- or sources. a prefix source loads only when the query starts with it.
  sources = {
    { name = "bookmarks", items = fn },
    { name = "history", prefix = "h:", items = fn, refresh = 60 },
  },
  -- refresh: "open" (default: show the cache, then reload) | "never" | seconds

  query = function(q, ctx) return {} end,   -- extra rows, not fuzzy-matched
  query_position = "bottom",                -- or "top"
  -- { items = {...}, exclusive = true } hides the sources

  actions = {
    enter = { label = "open", run = function(item, ctx) end }, -- label shows in the footer
    ["alt-enter"] = function(item, ctx) end, -- enter also runs with item == nil; use ctx.query
  },

  preview = function(item, ctx)
    return { title = "…", text = "…", image = "/path.png", mono = false,
             meta = { { "kind", "bookmark" } } }
  end,
})
```

Titles are fuzzy-matched, fzf syntax. `match` matches something other than the title.

The UI reads `title`, `subtitle`, `icon` (image path, emoji, or a glyph), and `badge`. Other fields are yours. Actions and previews get your table back.

No `enter` action: flick opens `url` or `path`, or spawns `cmd`.

The popup hides after an action, unless you call `ctx:keep_open()`, `ctx:set_query(q)`, `ctx:refresh()`, or `ctx:open("picker", q)`. Also `ctx.query`, `ctx.key`, `ctx.picker`.

### Helpers

| | |
|---|---|
| `flick.os` | `"macos"` or `"linux"` |
| `flick.home` `config_dir` `cache_dir` | |
| `flick.open(target, {app=, new=, background=, args=})` | macOS `open`. Linux: `xdg-open`, or run `app` with `args` |
| `flick.spawn(cmd, {cwd=, env=})` | a string runs in `sh -c`. a table is argv |
| `flick.run(cmd, {input=, cwd=, env=})` | `stdout, code, stderr` |
| `flick.osascript(src)` | macOS |
| `flick.sqlite(path, sql, params)` | rows. snapshots first, so a locked browser DB works |
| `flick.http.get(url, {timeout=, headers=})` | `body, status` |
| `flick.json.decode` `encode` `read(path)` | |
| `flick.read_file` `write_file` `exists` `mtime` `list_dir` `mkdir` `expand` | |
| `flick.clipboard.get` `set` | |
| `flick.url_encode` `sha1` `md5` | |
| `flick.notify(title, body)` `flick.log(msg)` | |
| `flick.trim` `split` `starts_with` `ends_with` `walk` | |

On Linux those call `xdg-open`, `wl-copy` / `wl-paste` (or `xclip`), and `notify-send`.

---

## Commands

| | |
|---|---|
| `flick` | run the daemon |
| `flick open <picker> [query]` | show |
| `flick toggle <picker>` | show, or hide if it is showing |
| `flick hide` | |
| `flick reload` | reread config |
| `flick list` | picker names |
| `flick quit` | stop. a login service does not restart a clean exit |

---

<p align="center"><sub><a href="LICENSE">MIT</a> · 2026 Aaron Shahriari</sub></p>
