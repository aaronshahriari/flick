//! `flick agent …`: packaging for the agent picker. The hook and the watcher
//! are plain files embedded here; this only puts them where they run. Flick
//! itself never talks to Rex or reads a harness transcript.

use crate::paths;
use anyhow::{Context, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

const PI_HOOK: &str = include_str!("../agent/pi.ts");
const WATCH: &str = include_str!("../agent/watch.lua");

pub const USAGE: &str = "\
flick agent — reply to coding agents running in Rex

USAGE:
  flick agent install pi [--host HOST]   install the pi hook here, or on a Rex host
  flick agent watch [HOST]               open flick when an agent on HOST finishes
                                         or needs you (no HOST, or local: this
                                         machine's Rex server)
  flick agent service [--remove] [HOST…] run `watch` at login, one per host
                                         (systemd on Linux, launchd on macOS)

The hook writes the agent's last reply to ~/.cache/flick/agents/ on its own
machine. The watcher runs where flick runs, copies that file over with
`rex cp`, and runs `flick open agent <key>`. Load the picker in init.lua with
require(\"agent\").setup(). Only pi has a hook so far.

rex is found through FLICK_REX, then REX_BIN_DIR (set inside Rex terminals),
then PATH. `service` saves the path it found, so run it from a Rex terminal
if rex isn't on your PATH.";

pub fn main(args: &[String]) -> anyhow::Result<()> {
    match args.first().map(String::as_str) {
        Some("install") => install(&args[1..]),
        Some("watch") => watch(host_arg(args.get(1).map(String::as_str))),
        Some("service") => service(&args[1..]),
        Some("-h" | "--help" | "help") | None => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => bail!("unknown agent command {other:?}\n\n{USAGE}"),
    }
}

/// "local" (or nothing) is this machine's Rex server.
fn host_arg(h: Option<&str>) -> Option<&str> {
    h.filter(|h| !h.is_empty() && *h != "local")
}

/// The rex CLI. Services and launchd start us with a bare PATH, and on macOS
/// rex usually isn't on it, so `service` bakes in what this finds.
fn rex_bin() -> anyhow::Result<PathBuf> {
    if let Some(p) = std::env::var_os("FLICK_REX") {
        return Ok(PathBuf::from(p));
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("REX_BIN_DIR").into_iter().map(PathBuf::from).collect();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.into_iter()
        .map(|d| d.join("rex"))
        .find(|p| p.is_file())
        .context("can't find rex. Run this from a Rex terminal, or set FLICK_REX=/path/to/rex")
}

fn install(args: &[String]) -> anyhow::Result<()> {
    let mut harness = None;
    let mut host = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--host" | "-S" => host = Some(it.next().context("--host needs a value")?.clone()),
            h if harness.is_none() => harness = Some(h.to_string()),
            other => bail!("unexpected argument {other:?}"),
        }
    }
    let (rel, body) = match harness.as_deref() {
        Some("pi") => (".pi/agent/extensions/flick.ts", PI_HOOK),
        Some(h @ ("claude" | "codex")) => bail!("no {h} hook yet; only pi so far"),
        Some(h) => bail!("unknown harness {h:?}; try pi"),
        None => bail!("usage: flick agent install pi [--host HOST]"),
    };

    let Some(host) = host_arg(host.as_deref()) else {
        let path = paths::home().join(rel);
        write(&path, body)?;
        println!("installed {}", path.display());
        println!("new pi sessions pick it up; running ones need /reload");
        return Ok(());
    };

    // Build the same tree in a temp dir and merge it into the host's home,
    // so missing directories get created there too.
    let tmp = std::env::temp_dir().join(format!("flick-agent-{}", std::process::id()));
    let top = rel.split('/').next().unwrap_or(rel);
    write(&tmp.join(rel), body)?;
    let status = Command::new(rex_bin()?)
        .args(["-S", host, "cp", "-r"])
        .arg(tmp.join(top))
        .arg(":~/")
        .status()
        .context("can't run rex");
    std::fs::remove_dir_all(&tmp).ok();
    if !status?.success() {
        bail!("rex cp to {host} failed");
    }
    println!("installed {host}:~/{rel}");
    println!("new pi sessions pick it up; running ones need /reload");
    Ok(())
}

/// Replace this process with `rex do` running the watcher, so a service
/// manager sees rex itself and restarts it when the host drops.
fn watch(host: Option<&str>) -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt;

    crate::platform::fix_path();
    let rex = rex_bin()?;
    let script = paths::cache_dir().join("agent-watch.lua");
    write(&script, WATCH)?;
    let cache = paths::cache_dir().join("agents");
    std::fs::create_dir_all(&cache)?;
    let flick = std::env::current_exe()?;

    let mut cmd = Command::new(&rex);
    if let Some(h) = host {
        cmd.args(["-S", h]);
    }
    cmd.args(["do", "--all"])
        .arg(&script)
        .arg(format!("cache={}", cache.display()))
        .arg(format!("flick={}", flick.display()))
        .arg(format!("rex={}", rex.display()));
    if let Some(h) = host {
        cmd.arg(format!("host={h}"));
    }
    Err(cmd.exec()).with_context(|| format!("can't run {}", rex.display()))
}

/// Install (or `--remove`) a login service per host that runs `flick agent
/// watch HOST` and restarts it when it exits.
fn service(args: &[String]) -> anyhow::Result<()> {
    let remove = args.iter().any(|a| a == "--remove");
    let mut hosts: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--remove")
        .collect();
    if hosts.is_empty() {
        hosts.push("local");
    }
    if let Some(bad) = hosts.iter().find(|h| h.is_empty() || h.contains(['/', ' ', '@'])) {
        bail!("{bad:?}: use a `rex hosts` label or local");
    }
    let flick = std::env::current_exe()?;
    let rex = if remove { PathBuf::new() } else { rex_bin()? };
    match std::env::consts::OS {
        "macos" => launchd(&hosts, remove, &flick, &rex),
        "linux" => systemd(&hosts, remove, &flick, &rex),
        os => bail!("no login service for {os}; run `flick agent watch` yourself"),
    }
}

fn systemd(hosts: &[&str], remove: bool, flick: &Path, rex: &Path) -> anyhow::Result<()> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| paths::home().join(".config"))
        .join("systemd/user");
    let unit = dir.join("flick-agent-watch@.service");
    let units: Vec<String> = hosts.iter().map(|h| format!("flick-agent-watch@{h}.service")).collect();
    if remove {
        run(Command::new("systemctl").args(["--user", "disable", "--now"]).args(&units))?;
        println!("removed {}", units.join(" "));
        return Ok(());
    }
    write(
        &unit,
        &format!(
            "# Written by `flick agent service`. %i is a `rex hosts` label, or local.\n\
             [Unit]\n\
             Description=flick agent watcher (Rex host %i)\n\
             After=graphical-session.target\n\n\
             [Service]\n\
             Environment=FLICK_REX={rex}\n\
             ExecStart={flick} agent watch %i\n\
             # A host that drops, or isn't up yet, ends the watcher. Try again.\n\
             Restart=always\n\
             RestartSec=15\n\n\
             [Install]\n\
             WantedBy=graphical-session.target\n",
            rex = rex.display(),
            flick = flick.display(),
        ),
    )?;
    run(Command::new("systemctl").args(["--user", "daemon-reload"]))?;
    run(Command::new("systemctl").args(["--user", "enable", "--now"]).args(&units))?;
    println!("{}", unit.display());
    println!("running {}", units.join(" "));
    Ok(())
}

fn launchd(hosts: &[&str], remove: bool, flick: &Path, rex: &Path) -> anyhow::Result<()> {
    let agents = paths::home().join("Library/LaunchAgents");
    let uid = String::from_utf8(Command::new("id").arg("-u").output()?.stdout)?;
    let domain = format!("gui/{}", uid.trim());
    let logs = paths::cache_dir();
    for host in hosts {
        let label = format!("com.flick.agent-watch.{host}");
        let plist = agents.join(format!("{label}.plist"));
        // Ignore "not loaded".
        Command::new("launchctl")
            .args(["bootout", &format!("{domain}/{label}")])
            .stderr(std::process::Stdio::null())
            .status()
            .ok();
        if remove {
            std::fs::remove_file(&plist).ok();
            println!("removed {label}");
            continue;
        }
        let x = |p: &Path| xml_escape(&p.to_string_lossy());
        write(
            &plist,
            &format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{flick}</string>
    <string>agent</string>
    <string>watch</string>
    <string>{host}</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>FLICK_REX</key>
    <string>{rex}</string>
  </dict>
  <key>RunAtLoad</key>
  <true/>
  <!-- A host that drops, or isn't up yet, ends the watcher. Try again. -->
  <key>KeepAlive</key>
  <true/>
  <key>ThrottleInterval</key>
  <integer>15</integer>
  <key>ProcessType</key>
  <string>Background</string>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
                flick = x(flick),
                rex = x(rex),
                host = xml_escape(host),
                log = x(&logs.join(format!("agent-watch-{host}.log"))),
            ),
        )?;
        run(Command::new("launchctl").args(["bootstrap", &domain]).arg(&plist))?;
        println!("running {label} ({})", plist.display());
    }
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn run(cmd: &mut Command) -> anyhow::Result<()> {
    let status = cmd.status().with_context(|| format!("can't run {cmd:?}"))?;
    if !status.success() {
        bail!("{cmd:?} failed");
    }
    Ok(())
}

fn write(path: &Path, body: &str) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, body).with_context(|| format!("can't write {}", path.display()))
}
