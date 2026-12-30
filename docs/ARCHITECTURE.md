# flick in Blood

A rewrite of flick (the Rust version is on `master`) in [Blood](https://github.com/anomalyco/blood) 0.0.25. Same config,
same Lua API, same CLI. The Rust source is the spec: when in doubt, do what it did. Read it with
`git show master:src/ui.rs` and so on.

## Status

Linux and macOS (Apple Silicon, 15 or later) work: the pickers, config, command line, `agent` and `clip`. Not done:

- Linux packages: CI and `install.sh` only do the Mac app. Most of the README still describes the Rust version.
- SVG icons, and colour emoji on Linux (they're drawn in the text's colour).
- Memory on Linux: about 83 MB against the Rust version's 72 MB (PSS, hidden).

`.github/workflows/macos.yml` builds, signs and notarizes "Flick Blood.app" on every push, and `scripts/test-macos.sh` uses
it there with a real keyboard and mouse. The app and pictures of it are the run's artifacts.

## Packages

| Folder | Package | What | May use |
|---|---|---|---|
| `core/` | `flick.core` | types, matcher, key names, text editing, markdown. Pure: `caps: []` | std |
| `sys/` | `flick.sys` | paths, log, processes, files, SQLite, HTTP, hashes. No Lua, no UI | std, core |
| `lua/` | `flick.lua` | Lua 5.4.9 (`vendor/`, C) behind a C shim; the `flick.*` API; the config reader | core, sys |
| `mac/` | `flick.mac` | AppKit behind `shim.m`: pasteboard, login items, panel placement, blur | core, sys |
| `agent/` | `flick.agent` | the pi hook and Rex watcher script, built into the binary | std |
| `app/` | `flick` | CLI, IPC, agent, clip, the launcher and its window | all, ui |
| `pkg/` | Blood's `ui` | fetched by `scripts/deps.sh` at a pinned tag, gitignored. Changes go in `patches/*.patch` | |

## Threads

- **UI** (main): owns the window and all launcher state. Never blocks on Lua, files or processes.
- **Lua**: one thread, one VM. Takes `flick.lua.Request`s from a channel in order.
- **IPC**: one listener; each connection hands a command to the UI and waits for its one-line reply.
- **Watch**: polls the config folder's mtimes twice a second.
- **Images**: decodes and scales icons and previews.
- **Hyprland** (Linux): re-applies layer rules after `configreloaded`.

Every other thread talks to the UI the same way (`Outbox` in `app/daemon.blood`): push onto `Channel<Event>`, then write
one byte to a socket the window watches (`Window.watch_fd`). The UI drains the channel, then draws.

`app/launcher.blood` is the state and every decision, `app/layout.blood` turns it into rectangles and text, and
`app/window.blood` draws those. The first two need no window, so that's where the tests are.

## Window

One window for the app's lifetime, hidden and shown (`set_visible`), so opening costs a frame and not GPU start-up.

- **Linux:** `Window.open_layer`, all four edges anchored, overlay layer, exclusive keyboard, zone -1. It covers the
  output; the panel is drawn inside it and a click outside dismisses. The layer namespace is the window's title:
  `flick-blood-blur` or `flick-blood`, matched by Hyprland layer rules.
- **macOS:** a non-activating key-capable `FloatingPanel` the size of the panel, placed by `flick.mac`. The app is an
  accessory (no Dock icon).

The app runs its own loop over `Window.poll_window` and reads raw `HostEvent`s for the keyboard (`EV_KEY`,
`EV_TEXT`). `ui.Scene` is only for drawing and the mouse. `HostEvent.mods`: bit 0 Cmd, 1 Shift, 2 Alt, 3 Ctrl, and on
Linux the host swaps them: Ctrl arrives as bit 0 and Super as bit 3. Undo that in one place.

## Speed

Targets on the development PC, optimized build. Each is measured, not assumed; miss one and say so.

| What | Target |
|---|---|
| Toggle to first frame, daemon running | under 16 ms |
| Keystroke to frame, 5000 rows | under 8 ms, worst case |
| Scoring 5000 rows | under 1 ms |
| Daemon start to ready | under 250 ms |
| Idle CPU while hidden | 0 |
| Memory, speed and binary size | better than the Rust version, measured the same way |

Never wait for Lua to show the window: draw cached rows at once, then replace them when the reload lands.

## Side by side with the Rust version

Until this replaces it, the binary is `flick-blood`, the app is `Flick Blood.app`
(`com.aaronshahriari.flick-blood`), and the socket and log are `~/.cache/flick/flick-blood.{sock,log}`. Config, cache
and state folders are shared. All of it comes from `flick.sys.NAME`.

## Testing on Linux without touching the desktop

`scripts/nested.sh start` runs a headless sway of its own, and `scripts/try.sh HOME_DIR ARGS...` runs flick-blood in it;
use its `WAYLAND_DISPLAY` with `wtype` and `grim`. Keep a `wtype -s 86400000 a` running: without a keyboard, sway takes
focus away and the panel closes. **Never**
stop, restart or replace the installed `flick`, its services, or files in `~/.config/flick`, `~/.local/bin`,
`~/.cache/flick` or `~/.local/state`. Tests set `HOME` (and `XDG_*`) to a temp folder.
