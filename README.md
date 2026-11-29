<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/mark-dark.png">
    <img src="assets/mark-light.png" width="200" alt="flick">
  </picture>
</p>

<h1 align="center">flick</h1>

<p align="center">A fast launcher. Lua decides what it shows.</p>

<p align="center">
  <a href="LICENSE">MIT</a> · macOS · Linux · <a href="https://gpui.rs">GPUI</a>
</p>

---

```sh
curl -fsSL \
  https://github.com/aaronshahriari/flick/raw/master/install.sh \
  | sh
```

It downloads the release binary for your machine: macOS or Linux, arm64 or x86_64. Options go after `sh -s --`:

| | |
|---|---|
| `--service` | start flick at login |
| `--agents` | set up the agent picker (see Agents) |
| `--source` | build with cargo instead. `./install.sh` from a checkout always does |

A release is a `v*` tag: `git tag v0.2.0 && git push --tags`. CI builds every target and publishes them.

**Open** with `flick toggle web`. `open`, `toggle`, and `reload` start the daemon if it isn't running.

```
# Hyprland
bind = SUPER, G, exec, flick toggle web

# skhd
hyper - g : flick toggle web
```

macOS can bind in config: `hotkey = "hyper+g"`. No Accessibility permission. Linux ignores `hotkey`. Bind the CLI. `cmd` means Super.

Wayland draws a layer-shell overlay, or a normal window if the compositor has none. Click outside to dismiss.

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
`preview_down` `preview_up` `preview_page_down` `preview_page_up` `preview_top` `preview_bottom` scroll the pane, even while typing

`hyper` is cmd+ctrl+alt. `meh` is ctrl+alt+shift. `cmd`, `super`, and `win` are one key.

Override keys: `hotkey` `preview` `footer` `wrap` `window` `theme` `prompt` `placeholder` `keys` `input`.

**Preview.** `preview = { position = "side", width = 0.42, height = 0.72, scroll = true, visible = true }`. `"above"` stacks the pane over the input at `height` of the whole panel, shrinking if needed to fit a growing composer. This height also applies without a list. `scroll` defaults to on when above, off beside. Visibility inherits from the global config in all modes; use `pickers.agent.preview.visible = true` to opt in when previews are globally hidden. In a picker declaration, geometry goes in `preview_window`; `preview` is the callback.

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
  -- markdown = "…" wins over text. Parsed once per string.

  keys = { ["ctrl-n"] = "preview_down" },   -- over the global keys, this picker only
})
```

No `items`, `sources`, or `query`: no list. The panel is header, pane, input. `preview(nil, ctx)` fills the pane on open and on `ctx:refresh()`. The pane opens scrolled to the bottom.

```lua
flick.picker("agent", {
  preview_window = { position = "above", height = 0.72, scroll = true, visible = true },
  header = function(ctx) return { title = "pi", subtitle = ctx.arg } end,  -- or a string
  preview = function(_, ctx) return { markdown = read(ctx.arg) } end,
  input = { mode = "compose", newline = "shift-enter", placeholder = "Reply…", max_lines = 6 },
  keys = { ["ctrl-n"] = "preview_down", ["ctrl-p"] = "preview_up" },
  actions = {
    enter = function(_, ctx)
      flick.spawn({ "rex", "send", "-b", ctx.arg }, { input = flick.bracketed_paste(ctx.input) .. "\r" })
    end,
  },
})
```

Compose mode keeps typing in Rust: no Lua per key. `newline` inserts a line, Enter runs `enter` once with the whole text in `ctx.input`. Empty Enter does nothing. Paste keeps newlines. `flick open agent <id>` leaves the box empty and sets `ctx.arg`. While the box has text, another open of the same picker is ignored.

The header sits above the pane and does not scroll. It runs on open and on `ctx:refresh()`.

Titles are fuzzy-matched, fzf syntax. `match` matches something other than the title.

The UI reads `title`, `subtitle`, `icon` (image path, emoji, or a glyph), and `badge`. Other fields are yours. Actions and previews get your table back.

No `enter` action: flick opens `url` or `path`, or spawns `cmd`.

The popup hides after an action, unless you call `ctx:keep_open()`, `ctx:set_query(q)`, `ctx:refresh()`, or `ctx:open("picker", q)`. Also `ctx.query`, `ctx.input` (the same text), `ctx.arg` (from `flick open`), `ctx.key`, `ctx.picker`.

### Helpers

| | |
|---|---|
| `flick.os` | `"macos"` or `"linux"` |
| `flick.home` `config_dir` `cache_dir` | |
| `flick.open(target, {app=, new=, background=, args=})` | macOS `open`. Linux: `xdg-open`, or run `app` with `args` |
| `flick.spawn(cmd, {input=, cwd=, env=})` | a string runs in `sh -c`. a table is argv. `input` goes to stdin |
| `flick.bracketed_paste(text)` | `ESC[200~ text ESC[201~`, so a terminal reads newlines as data. No trailing CR |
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
| `flick open <picker> [arg]` | show. a filter picker types `arg`; a compose picker gets it as `ctx.arg` |
| `flick toggle <picker>` | show, or hide if it is showing |
| `flick hide` | |
| `flick reload` | reread config |
| `flick list` | picker names |
| `flick quit` | stop. a login service does not restart a clean exit |
| `flick agent ...` | see Agents |

---

## Agents

Reply to coding agents running in [Rex](https://www.superlogical.com/rex/docs/installation) from a popup. When an agent finishes or asks something, flick opens with its last reply. Type, Enter, and it lands in the agent's terminal as one message.

`install.sh --agents` does the local setup: the pi hook, a watcher for this machine's Rex server, and `lua/agent.lua`. By hand:

```sh
flick agent install pi              # this machine
flick agent install pi --host hp    # any `rex hosts` label, over rex cp
flick agent watch                   # where flick runs; one per host: flick agent watch hp
```

```lua
require("agent").setup()            -- init.lua
```

- The hook (`~/.pi/agent/extensions/flick.ts`) writes the last reply to `~/.cache/flick/agents/` on the agent's machine. Nothing outside a Rex terminal.
- The watcher is a Rex script. It runs where flick runs, hears done, error, and blocked (permission, question), copies the hook's file over with `rex cp`, and runs `flick open agent <key>`.
- Enter sends a Rex paste event, then Enter. Rex adds bracketed paste when the agent asked for it.
- At login: `flick agent service local hp` runs one watcher per host, restarted when a host drops. systemd on Linux, launchd on macOS. `--remove` undoes it.
- rex is found through `FLICK_REX`, then `REX_BIN_DIR` (set in Rex terminals), then `PATH`. `service` saves the path, so on macOS run it from a Rex terminal.

Only pi has a hook so far.

---

<p align="center"><a href="LICENSE">MIT</a> · Aaron Shahriari</p>
