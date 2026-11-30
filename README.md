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

It downloads the release for your machine: macOS or Linux, arm64 or x86_64. On macOS that's a signed, notarized `Flick.app` in `/Applications`, with `~/.local/bin/flick` linked to it; its login items show up under System Settings → Login Items (`flick service on|off|status`). Options go after `sh -s --`:

| | |
|---|---|
| `--service` | start flick at login |
| `--agents` | set up the agent picker. See [Agents](#examples) |
| `--clipboard` | set up the clipboard picker. See [Clipboard](#examples) |
| `--source` | build with cargo instead. `./install.sh` from a checkout always does |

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

## Examples

Each one is a Lua file in [`config/lua/`](config/lua). The installer copies them into a new config. Copy one into `~/.config/flick/lua/`, `require` it from `init.lua`, and change what you like.

<details>
<summary><b>Web</b>: bookmarks, history, open tabs, and search</summary>

<br>

[`config/lua/web.lua`](config/lua/web.lua). Reads a Chromium-family browser profile: Chrome, Chromium, Brave, Edge.

```lua
-- init.lua
local web = require("web")
web.opts.app = "Brave Browser"
web.opts.profile = flick.home .. "/Library/Application Support/BraveSoftware/Brave-Browser/Default"
web.setup()
```

Bind `flick toggle web`. Type to fuzzy-find bookmarks. `h:` searches history. Anything else offers search rows, or an "Open" row when it looks like a URL. A `!bang` goes straight to DuckDuckGo.

| Key | |
|---|---|
| `enter` | open |
| `alt-enter` | replace the current tab (macOS) |
| `ctrl-t` | new window |
| `ctrl-y` | copy the URL |

**`web.opts`**, set before `setup()`:

| | |
|---|---|
| `app` | macOS: an app for `open -a`, like `"Google Chrome"`. Linux: a command, like `"chromium"` |
| `profile` | the profile directory. It holds `Bookmarks`, `History`, `Favicons` |
| `search` | search URL. `%s` is the query. Default DuckDuckGo |
| `engines` | search rows: `{ name, bang, icon }`. The bang rides along to DuckDuckGo |
| `app_mode` | bookmark names that open as an app window: `{ ["Spotify"] = true }` |
| `history_limit` | rows read from history. Default 3000 |
| `open_tabs` | list open tabs. Needs the browser started with `--remote-debugging-port=9222` |
| `shots` | a directory of `sha1(url).png` screenshots for the preview |

Profile directories:

| | macOS | Linux |
|---|---|---|
| Chrome | `~/Library/Application Support/Google/Chrome/Default` | `~/.config/google-chrome/Default` |
| Chromium | `~/Library/Application Support/Chromium/Default` | `~/.config/chromium/Default` |
| Brave | `~/Library/Application Support/BraveSoftware/Brave-Browser/Default` | `~/.config/BraveSoftware/Brave-Browser/Default` |
| Edge | `~/Library/Application Support/Microsoft Edge/Default` | `~/.config/microsoft-edge/Default` |

Another profile is `Profile 1`, `Profile 2`… beside `Default`.

Size, keys, and preview go through `pickers.web` like any picker:

```lua
flick.setup { pickers = { web = { window = { width = 900, max_rows = 8 }, preview = true } } }
```

</details>

<details>
<summary><b>Agents</b>: reply to coding agents running in Rex</summary>

<br>

[`config/lua/agent.lua`](config/lua/agent.lua). When a coding agent in a [Rex](https://www.superlogical.com/rex/docs/installation) terminal finishes or asks you something, flick opens with its last reply. Read it, type an answer, press Enter. The answer lands in the agent's terminal as one message, newlines and all. You never leave what you were doing.

Works with [pi](https://github.com/earendil-works/pi) today. The agent has to run directly in a Rex terminal, not in tmux inside one.

**Set up**

```sh
curl -fsSL https://github.com/aaronshahriari/flick/raw/master/install.sh | sh -s -- --service --agents
```

`--agents` installs the pi hook, starts a watcher for this machine's Rex server at login, and adds `lua/agent.lua`. It never edits a config you already have. Add the picker yourself:

```lua
-- init.lua
require("agent").setup()
```

Pi sessions that are already running need `/reload`. On macOS, run the installer from a Rex terminal, so it can find `rex`.

**Pick which sessions pop up.** It's off for every session until you turn it on. In pi, press `alt-t` (or `/flick`, `/flick on`, `/flick off`) to toggle flick for that session. pi says `flick: on for this session`, and the session remembers it across `/resume`. Turning it off, or quitting pi, deletes the reply file, so the watcher skips that terminal. `FLICK_NOTIFY=1 pi` starts with it on.

**Use**

| Key | |
|---|---|
| `enter` | send the reply |
| `shift-enter` | new line |
| `ctrl-n` `ctrl-p` | scroll the reply. `cmd-n` `cmd-p` too |
| `pageup` `pagedown` | scroll a page |
| `ctrl-r` | reload the reply |
| `escape` | close. The draft is dropped |

The header shows the session, the folder, and a badge: the agent's name when it's done, or `needs an answer`, `needs permission`, or `error`. It opens for those states only. A password prompt never opens it.

Empty Enter does nothing. While you're writing, another agent finishing doesn't replace your draft. Paste keeps newlines.

**Agents on other machines**

Any `rex hosts` label works. Install the hook there, and run a watcher for it here, where flick runs:

```sh
flick agent install pi --host hp
flick agent service local hp      # one watcher per host, restarted when a host drops
```

**Change it**

```lua
flick.setup {
  pickers = {
    agent = {
      window  = { width = 900, height = 700, position = "center" },
      preview = { height = 0.8 },                -- the reply's share of the panel
      input   = { max_lines = 8, placeholder = "Say something…" },
      keys    = { ["ctrl-j"] = "preview_down", ["ctrl-k"] = "preview_up" },
      theme   = { font_size = 15 },
      footer  = true,
    },
  },
}
```

Defaults: 760×620, the reply takes 72%, and the box grows to 6 lines.

**Try it without an agent.** In any Rex terminal, pretend to be one:

```sh
id=${REX_BLOCK#block:}; mkdir -p ~/.cache/flick/agents
printf '{"harness":"test","cwd":"%s","markdown":"# Hi\\n\\nReply with `echo hello`","at":%s}' \
  "$PWD" "$(date +%s000)" > ~/.cache/flick/agents/$id.json
printf '\e]7501;state=done:app=test\e\\'
```

flick opens. Your reply runs in that terminal. To go again, change state first: `printf '\e]7501;state=working:app=test\e\\'`, then the `done` line.

**How it works**

```
agent machine                                where flick runs
pi ──hook──▶ ~/.cache/flick/agents/<block>.json
   ──OSC 7501 "done"──▶ Rex ──event──▶ watcher ──rex cp──▶ flick open agent <key>
                        Rex ◀──paste + Enter── picker ◀── you
```

- **Hook.** `~/.pi/agent/extensions/flick.ts`. In a session you turned on with `alt-t`, when a run settles, it writes the last reply to `~/.cache/flick/agents/`. It does nothing outside Rex.
- **Watcher.** A Rex script that runs where flick runs, one per host. It copies the hook's file over and opens the picker.
- **Picker.** Reads that file. Enter sends a Rex paste event, then Enter. Rex adds bracketed paste when the agent asked for it, so newlines stay inside one message.

| | |
|---|---|
| `flick agent install pi [--host H]` | install the hook here, or on a Rex host |
| `flick agent watch [H]` | run a watcher in the foreground |
| `flick agent service [--remove] [H…]` | watchers at login. systemd on Linux, launchd on macOS |

rex is found through `FLICK_REX`, then `REX_BIN_DIR` (set in Rex terminals), then `PATH`.

**When nothing opens**

```sh
ls ~/.cache/flick/agents/        # <id>.json: the hook wrote. local--<id>.json: the watcher copied
journalctl --user -u flick-agent-watch@local -f    # Linux
tail -f ~/.cache/flick/agent-watch-local.log      # macOS
```

**Remove**

```sh
flick agent service --remove local
rm ~/.pi/agent/extensions/flick.ts
```

</details>

<details>
<summary><b>Clipboard</b>: everything you copied, searchable</summary>

<br>

[`config/lua/clip.lua`](config/lua/clip.lua). Text, images, and copied files, newest first. Type to filter.

**Set up**

```sh
curl -fsSL https://github.com/aaronshahriari/flick/raw/master/install.sh | sh -s -- --clipboard
```

```lua
-- init.lua
local clip = require("clip")
clip.opts.paste = true -- macOS: Enter pastes too. Default: Enter only copies
clip.setup()
```

Bind `flick toggle clip`.

| Key | |
|---|---|
| `enter` | macOS: copy, or paste with `opts.paste`. Linux: paste |
| `ctrl-y` | copy |
| `ctrl-o` | open the image, the file, or the URL |
| `ctrl-d` | forget the entry (macOS) |

**macOS.** `--clipboard` runs `flick clip service on`: a Flick.app login item, `flick clip watch`, that records the clipboard into `~/.local/state/flick/clipboard-history.json`. macOS has no "clipboard changed" event, so it checks the pasteboard's change counter twice a second and reads the contents only when it moves.

- **Privacy.** Newer macOS asks before an app reads the clipboard. The question names Flick. Allow it, or set Flick to Allow under System Settings → Privacy & Security → Paste from Other Apps. A source build is signed ad hoc, so macOS may ask again after a rebuild.
- **Paste.** `opts.paste` copies the entry and then presses ⌘V for you. That needs Accessibility for Flick. macOS asks the first time. Without it, the entry is still copied.
- **Skipped.** Passwords, and anything else an app marks as concealed or transient ([nspasteboard.org](http://nspasteboard.org)). Blank text, text over 1 MB, images over 32 MB. It keeps the newest 300.

```sh
flick clip service on|off|status
flick clip copy 0        # newest entry back on the clipboard
flick clip clear
```

**Linux.** Omarchy already records the clipboard into `~/.local/state/omarchy/clipboard-history.json`. The picker reads that file and uses Omarchy's paste and open commands. Point `clip.opts.history` at another file in the same format to use something else.

</details>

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
    ├── web.lua    bookmarks, h: history, search
    └── agent.lua  reply to coding agents in Rex
```

`themes/night.lua` is `require("themes.night")`. Saving any `.lua` here reloads. Errors show in the popup and the log.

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
`cursor` (`bar` `block` `underline`)

`font` is an installed family. Every key works globally, per picker (`theme = {...}` in the picker), or in `pickers.<name>.theme`:

```lua
flick.setup { theme = { cursor = "block" }, pickers = { agent = { theme = { cursor = "bar" } } } }
```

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

Titles are fuzzy-matched, fzf syntax. `match` matches something other than the title.

The UI reads `title`, `subtitle`, `icon` (image path, emoji, or a glyph), and `badge`. Other fields are yours. Actions and previews get your table back.

No `enter` action: flick opens `url` or `path`, or spawns `cmd`.

The popup hides after an action, unless you call `ctx:keep_open()`, `ctx:set_query(q)`, `ctx:refresh()`, or `ctx:open("picker", q)`. Also `ctx.query`, `ctx.input` (the same text), `ctx.arg` (from `flick open`), `ctx.key`, `ctx.picker`.

**No list.** Leave out `items`, `sources`, and `query`. The panel is a header, a pane, and the input. `preview(nil, ctx)` fills the pane on open and on `ctx:refresh()`, and it opens scrolled to the bottom. With `input.mode = "compose"` the input is a multi-line box. A scratch pad:

```lua
local NOTES = flick.expand("~/notes.md")

flick.picker("notes", {
  header = { title = "Notes", subtitle = "~/notes.md", badge = "md" },  -- or a function(ctx), or a string
  preview_window = { position = "above", visible = true },
  preview = function() return { markdown = flick.read_file(NOTES) or "" } end,
  input = { mode = "compose", newline = "shift-enter", placeholder = "Add a note…", max_lines = 6 },
  keys = { ["ctrl-n"] = "preview_down", ["ctrl-p"] = "preview_up" },
  actions = {
    enter = function(_, ctx)
      flick.write_file(NOTES, (flick.read_file(NOTES) or "") .. "\n" .. ctx.input .. "\n")
      ctx:set_query("")          -- clear the box
      ctx:refresh()              -- reread the pane, stay open
    end,
  },
})
```

Compose mode keeps typing in Rust: no Lua per key. `newline` inserts a line. Enter runs `enter` once, with the whole text in `ctx.input`. Empty Enter does nothing. Paste keeps newlines. `flick open notes <arg>` leaves the box empty and sets `ctx.arg`. While the box has text, another open of the same picker is ignored.

The header sits above the pane and does not scroll. It runs on open and on `ctx:refresh()`.

### Helpers

| | |
|---|---|
| `flick.os` | `"macos"` or `"linux"` |
| `flick.home` `config_dir` `cache_dir` `state_dir` | |
| `flick.exe` | this flick binary, for running `flick …` from an action |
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
| `flick agent …` | the agent picker's hook and watchers. See [Agents](#examples) |
| `flick clip …` | clipboard history on macOS. See [Clipboard](#examples) |

A release is a `v*` tag: `git tag v0.2.0 && git push --tags`. CI builds every target and publishes them.

---

<p align="center"><a href="LICENSE">MIT</a> · Aaron Shahriari</p>
