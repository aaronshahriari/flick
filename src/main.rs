mod config;
mod hotkeys;
mod ipc;
mod lua;
mod matcher;
mod model;
mod paths;
mod platform;
mod ui;

use gpui::{
    App, AppContext, Application, Bounds, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, px, size,
};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const USAGE: &str = "\
flick — a Lua-configured launcher

USAGE:
  flick [daemon]            run the launcher (once, at login)
  flick open <picker> [q]   show a picker, optionally with a query
  flick toggle <picker>     show, or hide if already showing
  flick hide | reload | list | quit

Config: $FLICK_CONFIG or ~/.config/flick/init.lua
Log:    ~/.cache/flick/flick.log";

pub fn log(msg: &str) {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("[{secs}] {msg}\n");
    eprint!("{line}");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths::log_path())
    {
        f.write_all(line.as_bytes()).ok();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("daemon") | Some("run") => daemon(),
        Some("-h") | Some("--help") | Some("help") => println!("{USAGE}"),
        Some(_) => match ipc::send(&args) {
            Ok(reply) => {
                if let Some(err) = reply.strip_prefix("err ") {
                    eprintln!("flick: {err}");
                    std::process::exit(1);
                }
                if reply != "ok" {
                    println!("{reply}");
                }
            }
            Err(e) => {
                eprintln!("flick: {e}");
                std::process::exit(1);
            }
        },
    }
}

fn daemon() {
    if ipc::is_running() {
        eprintln!("flick: already running");
        std::process::exit(1);
    }
    platform::fix_path();
    let config_path = paths::config_path();
    log(&format!("starting, config {}", config_path.display()));

    Application::new().run(move |cx: &mut App| {
        platform::set_accessory_policy();
        let lua = lua::LuaHandle::spawn(config_path.clone());

        let bounds = Bounds::centered(None, size(px(760.), px(460.)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: None,
                    focus: false,
                    show: false,
                    kind: WindowKind::PopUp,
                    is_movable: false,
                    is_resizable: false,
                    is_minimizable: false,
                    window_background: WindowBackgroundAppearance::Blurred,
                    app_id: Some("flick".into()),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| ui::Launcher::new(lua, window, cx)),
            )
            .expect("open window");

        // IPC: `flick open web` etc.
        let (ipc_tx, ipc_rx) = smol::channel::unbounded();
        if let Err(e) = ipc::serve(ipc_tx) {
            log(&format!("ipc: can't listen: {e}"));
        }
        cx.spawn(async move |cx| {
            while let Ok((cmd, reply)) = ipc_rx.recv().await {
                let out = window
                    .update(cx, |view, window, cx| view.command(cmd, window, cx))
                    .unwrap_or_else(|e| format!("err {e}"));
                reply.try_send(out).ok();
            }
        })
        .detach();

        // Global hotkeys.
        let (hk_tx, hk_rx) = smol::channel::unbounded();
        hotkeys::Hotkeys::listen(hk_tx);
        cx.spawn(async move |cx| {
            while let Ok(id) = hk_rx.recv().await {
                window
                    .update(cx, |view, window, cx| {
                        if let Some(picker) = view.hotkey_picker(id) {
                            view.command(ipc::Command::Toggle { picker }, window, cx);
                        }
                    })
                    .ok();
            }
        })
        .detach();

        // Reload when any .lua file in the config dir changes.
        let (watch_tx, watch_rx) = smol::channel::unbounded::<()>();
        if let Some(dir) = config_path.parent() {
            watch(dir.to_path_buf(), watch_tx);
        }
        cx.spawn(async move |cx| {
            while watch_rx.recv().await.is_ok() {
                log("config changed, reloading");
                window
                    .update(cx, |view, window, cx| view.reload(window, cx))
                    .ok();
            }
        })
        .detach();
    });
}

/// Poll mtimes; cheap, and avoids a file-watcher dependency.
fn watch(dir: PathBuf, tx: smol::channel::Sender<()>) {
    std::thread::Builder::new()
        .name("flick-watch".into())
        .spawn(move || {
            let mut last = stamp(&dir);
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let now = stamp(&dir);
                if now != last {
                    last = now;
                    if tx.send_blocking(()).is_err() {
                        return;
                    }
                }
            }
        })
        .ok();
}

fn stamp(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let mut out = vec![];
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && depth < 3 {
                stack.push((p, depth + 1));
            } else if p.extension().is_some_and(|x| x == "lua")
                && let Ok(m) = e.metadata().and_then(|m| m.modified())
            {
                out.push((p, m));
            }
        }
    }
    out.sort();
    out
}
