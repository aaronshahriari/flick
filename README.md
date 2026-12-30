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

> [!NOTE]
> This is the `blood` branch: flick rewritten in [Blood](https://github.com/anomalyco/blood). It installs beside the
> released Rust version, as its own app (**Flick Blood**) and command (`flick-blood`). It needs a Mac with Apple Silicon,
> macOS 15 or later, and [`gh`](https://cli.github.com) signed in to GitHub:
>
> ```sh
> curl -fsSL https://github.com/aaronshahriari/flick/raw/blood/install.sh | sh -s -- --service
> ```
>
> `--uninstall` removes it and leaves the Rust version and your config alone. The rest of this page describes the Rust
> version: the config and Lua are the same, and commands start with `flick-blood`. See
> [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for what's different.

flick is a popup you open with a key. What's in it is up to a few lines of Lua: your browser's bookmarks and history, your clipboard, a reply box for a coding agent, or anything you write yourself.

**What comes with it**

- **Web.** Bookmarks, history, open tabs, and search for Chrome, Brave, Edge, and Chromium.
- **Clipboard.** Everything you copied (text, images, files, screenshots), searchable.
- **Agents.** When a coding agent in [Rex](https://www.superlogical.com/rex/docs/installation) finishes or asks you something, flick pops up with its reply, and you answer from wherever you are.
- **Your own.** A picker is one Lua file. See [Write a picker](#write-a-picker).

## Install

```sh
curl -fsSL https://github.com/aaronshahriari/flick/raw/master/install.sh | sh
```

Add options after `sh -s --`, for example `| sh -s -- --service --clipboard --agents`:

| | |
|---|---|
| `--service` | start flick at login |
| `--clipboard` | set up the clipboard picker, and on macOS a clipboard recorder at login |
| `--agents` | set up the agent picker: the pi hook and a Rex watcher at login |
| `--source` | build with cargo instead of downloading. `./install.sh` from a checkout always does |

**What it installs**

| | macOS | Linux |
|---|---|---|
| App | `/Applications/Flick.app` (or `~/Applications`), signed and notarized | — |
| Command | `~/.local/bin/flick`, a link into the app | `~/.local/bin/flick` |
| Config | `~/.config/flick/`, only if you don't have one | same |
| Login items | inside Flick.app, listed in System Settings → General → Login Items | systemd user units |

macOS 13 or later. Linux needs Wayland or X11 libraries; the installer tells you which are missing.

**Upgrade:** run the same command again. It keeps your config, and restarts whatever login items you already have from the new version.

**Uninstall**

```sh
# macOS
flick service off; flick clip service off; flick agent service --remove local
rm -rf /Applications/Flick.app ~/.local/bin/flick ~/.pi/agent/extensions/flick.ts

# Linux
systemctl --user disable --now flick.service flick-agent-watch@local.service
rm -f ~/.local/bin/flick ~/.config/systemd/user/flick*.service ~/.pi/agent/extensions/flick.ts
```

`~/.config/flick`, `~/.cache/flick` and `~/.local/state/flick` are yours to delete.

## Open it

`flick toggle <picker>` opens a picker, or closes it if it's showing. It starts flick if it isn't running.

**macOS:** bind keys in `init.lua`. No Accessibility permission needed.

```lua
flick.bind("hyper+g", "web")     -- hyper = cmd+ctrl+alt
flick.bind("hyper+v", "clip")
```

**Linux:** bind the command in your compositor.

```
# Hyprland
bind = SUPER, G, exec, flick toggle web
bind = SUPER, V, exec, flick toggle clip
```

Escape or a click outside closes it. On Wayland it's a layer-shell overlay, or a normal window if the compositor has none.

---

## Pickers

Each one is a Lua file in [`config/lua/`](config/lua). A new config gets all three; load the ones you want from `init.lua`. To change one, edit your copy in `~/.config/flick/lua/`. Saving reloads flick.

<details>
<summary><b>Web</b>: bookmarks, history, open tabs, and search</summary>

<br>

[`config/lua/web.lua`](config/lua/web.lua) reads a Chromium-family browser profile.

```lua
-- init.lua
local web = require("web")
web.opts.app = "Brave Browser"
web.opts.profile = flick.home .. "/Library/Application Support/BraveSoftware/Brave-Browser/Default"
web.setup()
```

Type to search bookmarks. `h:` searches history. Anything else offers search rows, or an "Open" row when it looks like a URL. A `!bang` goes straight to DuckDuckGo.

| Key | |
|---|---|
| `enter` | open |
| `alt-enter` | replace the current tab (macOS) |
| `ctrl-t` | new window |
| `ctrl-y` | copy the URL |

**Options** (`web.opts`, before `setup()`):

| | |
|---|---|
| `app` | macOS: an app name, like `"Google Chrome"`. Linux: a command, like `"chromium"` |
| `profile` | the profile folder (it holds `Bookmarks`, `History`, `Favicons`) |
| `search` | search URL, `%s` is the query. Default DuckDuckGo |
| `engines` | search rows: `{ name, bang, icon }` |
| `app_mode` | bookmarks that open as an app window: `{ ["Spotify"] = true }` |
| `history_limit` | history rows read. Default 3000 |
| `open_tabs` | list open tabs. The browser must run with `--remote-debugging-port=9222` |
| `shots` | a folder of `sha1(url).png` screenshots for the preview |

**Profile folders.** Other profiles are `Profile 1`, `Profile 2`… next to `Default`.

| | macOS | Linux |
|---|---|---|
| Chrome | `~/Library/Application Support/Google/Chrome/Default` | `~/.config/google-chrome/Default` |
| Chromium | `~/Library/Application Support/Chromium/Default` | `~/.config/chromium/Default` |
| Brave | `~/Library/Application Support/BraveSoftware/Brave-Browser/Default` | `~/.config/BraveSoftware/Brave-Browser/Default` |
| Edge | `~/Library/Application Support/Microsoft Edge/Default` | `~/.config/microsoft-edge/Default` |

</details>

<details>
<summary><b>Clipboard</b>: everything you copied, searchable</summary>

<br>

[`config/lua/clip.lua`](config/lua/clip.lua). Text, images, screenshots, and copied files, newest first.

```sh
curl -fsSL https://github.com/aaronshahriari/flick/raw/master/install.sh | sh -s -- --clipboard
```

```lua
-- init.lua
local clip = require("clip")
clip.opts.paste = true   -- macOS: Enter also pastes. Default: Enter only copies
clip.setup()
```

| Key | |
|---|---|
| `enter` | macOS: copy (or paste, with `opts.paste`). Linux: paste |
| `ctrl-y` | copy |
| `ctrl-o` | open the image, file, or URL |
| `ctrl-d` | forget the entry (macOS) |

**macOS.** A login item (`flick clip watch`) records the clipboard to `~/.local/state/flick/clipboard-history.json` and keeps images in `clipboard-images/` beside it.

- **Allow it once.** macOS asks whether Flick may read the clipboard. Allow it, or set Flick to Allow in System Settings → Privacy & Security → Paste from Other Apps.
- **Paste needs Accessibility.** `opts.paste` presses ⌘V for you, which needs Accessibility for Flick. Without it, the entry is still copied.
- **Screenshot tools work.** Tools like Macshot or CleanShot copy a PNG from a temp folder and replace it with the next shot. flick keeps its own copy, so every screenshot stays in the history. A copied image file shows as an image.
- **Skipped:** passwords and anything an app marks concealed or transient ([nspasteboard.org](http://nspasteboard.org)), blank text, text over 1 MB, images over 32 MB. It keeps the newest 300.

```sh
flick clip service on|off|status   # the recorder at login
flick clip copy 0                  # newest entry back on the clipboard
flick clip clear                   # forget everything
```

**Linux.** [Omarchy](https://omarchy.org) already records the clipboard to `~/.local/state/omarchy/clipboard-history.json`. The picker reads that and uses Omarchy's paste commands. Set `clip.opts.history` to read another file in the same format.

</details>

<details>
<summary><b>Agents</b>: answer coding agents without switching windows</summary>

<br>

[`config/lua/agent.lua`](config/lua/agent.lua). When a coding agent in a [Rex](https://www.superlogical.com/rex/docs/installation) terminal finishes, fails, or asks you something, flick opens with its last reply. Type an answer and press Enter: it lands in the agent's terminal as one message, newlines and all.

Works with [pi](https://github.com/earendil-works/pi). The agent must run directly in a Rex terminal (not in tmux inside one).

**Set up.** Run this from a Rex terminal, so it can find `rex`:

```sh
curl -fsSL https://github.com/aaronshahriari/flick/raw/master/install.sh | sh -s -- --service --agents
```

```lua
-- init.lua
require("agent").setup()
```

Running pi sessions need `/reload`.

**Choose which sessions pop up.** It's off until you turn it on, per session. In pi press **`alt-t`** (or type `/flick`, `/flick on`, `/flick off`). pi says `flick: on for this session`, and the session remembers it across `/resume`. `FLICK_NOTIFY=1 pi` turns it on for every session. In Rex, `alt-t` needs Option to send Alt; `/flick` always works.

| Key | |
|---|---|
| `enter` | send |
| `shift-enter` | new line |
| `ctrl-n` `ctrl-p` | scroll the reply |
| `pageup` `pagedown` | scroll a page |
| `ctrl-r` | reload the reply |
| `escape` | close and drop the draft |

The header shows the session, the folder, and whether the agent is done, `needs an answer`, `needs permission`, or hit an `error`. A newer reply never replaces a draft you're typing.

**Agents on other machines.** Any `rex hosts` label works:

```sh
flick agent install pi --host hp   # put the hook on hp
flick agent service hp             # watch hp from here
```

**Try it without an agent.** In a Rex terminal:

```sh
id=${REX_BLOCK#block:}; mkdir -p ~/.cache/flick/agents
printf '{"harness":"test","cwd":"%s","markdown":"# Hi","at":%s}' "$PWD" "$(date +%s000)" \
  > ~/.cache/flick/agents/$id.json
printf '\e]7501;state=working:app=test\e\\'; sleep 1; printf '\e]7501;state=done:app=test\e\\'
```

**How it works**

```
pi ──hook──▶ ~/.cache/flick/agents/<block>.json      (only sessions you turned on)
   ──"done" (OSC 7501)──▶ Rex ──event──▶ watcher ──▶ flick open agent
                          Rex ◀──paste + Enter── picker ◀── you
```

- **Hook:** `~/.pi/agent/extensions/flick.ts` writes the last reply when a run settles.
- **Watcher:** a Rex script at login. It always uses the newest Rex Server build, so Rex updates don't break it.
- **Picker:** Enter sends your text to that terminal through Rex.

| | |
|---|---|
| `flick agent install pi [--host H]` | install the hook here, or on a Rex host |
| `flick agent watch [H]` | run a watcher in the foreground, to debug |
| `flick agent service [--remove] [H…]` | watchers at login: one per host on Linux, one for all hosts on macOS |

**Change the panel**

```lua
flick.setup {
  pickers = {
    agent = {
      window  = { width = 900, height = 700 },
      preview = { height = 0.8 },                -- the reply's share of the panel
      input   = { max_lines = 8, placeholder = "Say something…" },
    },
  },
}
```

</details>

---

## Config

`~/.config/flick/init.lua` (or `$FLICK_CONFIG`). Saving any `.lua` file in that folder reloads flick; errors show in the popup.

```
~/.config/flick/
├── init.lua       settings, and which pickers to load
├── theme.lua      colours, fonts, sizes
└── lua/           one file per picker: web.lua, clip.lua, agent.lua, yours
```

`require("web")` loads `lua/web.lua`. `require("themes.night")` loads `themes/night.lua`.

### Settings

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

## Write a picker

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

### Lua helpers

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
| `flick` | run flick (the login item does this) |
| `flick open <picker> [arg]` | show a picker. `arg` becomes the query, or `ctx.arg` |
| `flick toggle <picker>` | show, or hide if showing |
| `flick hide` | hide |
| `flick reload` | reread the config |
| `flick list` | picker names |
| `flick quit` | stop. The login item doesn't restart a clean quit |
| `flick service on\|off\|status` | macOS: start at login. Linux: `install.sh --service` |
| `flick clip …` | clipboard history. See [Clipboard](#pickers) |
| `flick agent …` | agent hook and watchers. See [Agents](#pickers) |

## Troubleshooting

| | |
|---|---|
| Logs | `~/.cache/flick/flick.log`, and `~/.cache/flick/agent-watch-*.log` |
| Nothing opens | `flick list` shows the pickers flick loaded. A Lua error shows in the popup and the log |
| Login items | System Settings → General → Login Items should list Flick. `flick service status` |
| Clipboard is empty | `flick clip service status`, then allow Flick under Privacy & Security → Paste from Other Apps |
| No agent popup | Turn it on in that pi session (`/flick on`). Then `ls ~/.cache/flick/agents`: `<id>.json` means the hook wrote, `local--<id>.json` means the watcher saw it |
| Security software | The macOS app is signed with Developer ID `Aaron Shahriari (DLL8574CCP)` and notarized by Apple. Endpoint tools (SentinelOne and the like) can allowlist that Team ID |

## Development

```sh
cargo build --release              # target/release/flick
./install.sh --service             # build, and on macOS bundle and install Flick.app
cargo test
```

macOS builds are wrapped by [`scripts/bundle-macos.sh`](scripts/bundle-macos.sh) into `Flick.app`: the binary, the icon, the default config, and the login-item plists in [`macos/`](macos). A source build is signed ad hoc.

**Releases.** Push a `v*` tag. [CI](.github/workflows/release.yml) builds macOS (arm64, x86_64) and Linux (x86_64, arm64), signs Flick.app with hardened runtime, notarizes and staples it, and publishes a GitHub release. Signing uses these repository secrets: `MACOS_CERT_P12`, `MACOS_CERT_PASSWORD`, `MACOS_SIGN_IDENTITY`, `ASC_KEY_ID`, `ASC_ISSUER_ID`, `ASC_KEY_P8`. Without them CI ships an ad-hoc signed app.

---

<p align="center"><a href="LICENSE">MIT</a> · Aaron Shahriari</p>
