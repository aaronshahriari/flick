mod agent;
mod clip;
mod config;
mod ipc;
mod lua;
mod markdown;
mod matcher;
mod model;
mod paths;
mod platform;
mod ui;

use gpui::{App, AppContext};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const USAGE: &str = "\
flick — a Lua-configured launcher

USAGE:
  flick [daemon]            run the launcher (once, at login)
  flick open <picker> [arg]  show a picker, with a query (or ctx.arg)
  flick toggle <picker>     show, or hide if already showing
  flick hide                hide the launcher
  flick reload              reload the Lua config
  flick list                list picker names
  flick agent ...           reply to coding agents in Rex (flick agent help)
  flick clip ...            clipboard history on macOS (flick clip help)
  flick service on|off|status  start flick at login (macOS: a Flick.app login item)
  flick quit                stop the daemon

open/toggle/reload start the daemon if it isn't running. Bind them in your
window manager, e.g. Hyprland: o.bind(\"SUPER + SPACE\", \"Flick\", \"flick toggle web\")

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
    #[cfg(target_os = "macos")]
    platform::login_macos::exec_from_bundle();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("daemon") | Some("run") => daemon(),
        Some("-h") | Some("--help") | Some("help") => println!("{USAGE}"),
        Some("service") => {
            if let Err(e) = service(args.get(1).map(String::as_str)) {
                eprintln!("flick: {e:#}");
                std::process::exit(1);
            }
        }
        Some("clip") => {
            if let Err(e) = clip::main(&args[1..]) {
                eprintln!("flick: {e:#}");
                std::process::exit(1);
            }
        }
        Some("agent") => {
            if let Err(e) = agent::main(&args[1..]) {
                eprintln!("flick: {e:#}");
                std::process::exit(1);
            }
        }
        Some(_) => match send_or_start(&args) {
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

/// `flick service on|off|status`: the daemon as a login item.
#[cfg(target_os = "macos")]
fn service(cmd: Option<&str>) -> anyhow::Result<()> {
    use platform::login_macos::{self as login, DAEMON};
    match cmd {
        Some("on") => {
            login::remove_legacy();
            println!("service {}", login::enable(DAEMON)?.describe());
        }
        Some("off") => {
            login::disable(DAEMON)?;
            println!("service off");
        }
        Some("status") | None => println!("service {}", login::status(DAEMON)?.describe()),
        Some(other) => anyhow::bail!("unknown service command {other:?}; on, off or status"),
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn service(_: Option<&str>) -> anyhow::Result<()> {
    anyhow::bail!("on Linux, run install.sh --service (a systemd user unit)")
}

/// Send a CLI command to the daemon, starting the daemon first if it isn't
/// running (so a key bound to `flick toggle web` works from a cold start).
/// `quit`, `hide` and `list` don't start one.
fn send_or_start(args: &[String]) -> anyhow::Result<String> {
    if ipc::is_running() || args[0] == "list" {
        return ipc::send(args);
    }
    if matches!(args[0].as_str(), "quit" | "hide") {
        return Ok("ok".into()); // nothing running, nothing to do
    }
    ipc::Command::parse(args).map_err(anyhow::Error::msg)?;
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(50));
        if ipc::is_running() {
            return ipc::send(args);
        }
    }
    anyhow::bail!("daemon didn't start; see {}", paths::log_path().display())
}

fn daemon() {
    if ipc::is_running() {
        eprintln!("flick: already running");
        std::process::exit(1);
    }
    platform::fix_path();
    let config_path = paths::config_path();
    log(&format!("starting, config {}", config_path.display()));

    platform::application().run(move |cx: &mut App| {
        let lua = lua::LuaHandle::spawn(config_path.clone());
        let launcher = cx.new(|cx| ui::Launcher::new(lua, cx));
        platform::init(&launcher, cx);

        // IPC: `flick open web` etc.
        let (ipc_tx, ipc_rx) = smol::channel::unbounded();
        if let Err(e) = ipc::serve(ipc_tx) {
            log(&format!("ipc: can't listen: {e}"));
        }
        let l = launcher.clone();
        cx.spawn(async move |cx| {
            let launcher = l;
            while let Ok((cmd, reply)) = ipc_rx.recv().await {
                let out = platform::update_launcher(&launcher, cx, |view, cx| view.command(cmd, cx))
                    .unwrap_or_else(|| "err shutting down".into());
                reply.try_send(out).ok();
            }
        })
        .detach();

        // Global hotkeys.
        let (hk_tx, hk_rx) = smol::channel::unbounded();
        platform::Hotkeys::listen(hk_tx);
        let l = launcher.clone();
        cx.spawn(async move |cx| {
            let launcher = l;
            while let Ok(id) = hk_rx.recv().await {
                platform::update_launcher(&launcher, cx, |view, cx| {
                    if let Some(picker) = view.hotkey_picker(id) {
                        view.command(ipc::Command::Toggle { picker }, cx);
                    }
                });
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
                platform::update_launcher(&launcher, cx, |view, cx| view.reload(cx));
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
