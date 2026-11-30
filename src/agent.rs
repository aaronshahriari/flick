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
                                         (systemd on Linux, a Flick.app login
                                         item on macOS)

In pi, alt-t (or /flick) turns flick on for that session. The hook then
writes the agent's last reply to ~/.cache/flick/agents/ on its own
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
        Some("supervise") => supervise(),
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
        return Ok(newest_rex(PathBuf::from(p)));
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("REX_BIN_DIR").into_iter().map(PathBuf::from).collect();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.into_iter()
        .map(|d| d.join("rex"))
        .find(|p| p.is_file())
        .map(newest_rex)
        .context("can't find rex. Run this from a Rex terminal, or set FLICK_REX=/path/to/rex")
}

/// Rex Server keeps each update in its own `…/Versions/<build>/` directory,
/// and an old build's rex doesn't get the new server's events. Given a path
/// inside one build, use the same file in the newest build that has it.
fn newest_rex(p: PathBuf) -> PathBuf {
    let parts: Vec<_> = p.components().collect();
    let Some(i) = parts.iter().rposition(|c| c.as_os_str() == "Versions") else { return p };
    if i + 2 >= parts.len() {
        return p;
    }
    let versions: PathBuf = parts[..=i].iter().collect();
    let rest: PathBuf = parts[i + 2..].iter().collect();
    let Ok(rd) = std::fs::read_dir(&versions) else { return p };
    rd.flatten()
        .filter_map(|e| {
            let build: u64 = e.file_name().to_str()?.parse().ok()?;
            let c = e.path().join(&rest);
            c.is_file().then_some((build, c))
        })
        .max_by_key(|(build, _)| *build)
        .map(|(_, c)| c)
        .unwrap_or(p)
}

#[cfg(test)]
mod tests {
    use super::newest_rex;

    #[test]
    fn picks_the_newest_rex_build() {
        let root = std::env::temp_dir().join(format!("flick-rex-{}", std::process::id()));
        for b in ["2116", "2147", "999", "notes"] {
            let d = root.join("Versions").join(b).join("Rex Server.app/Contents/MacOS");
            std::fs::create_dir_all(&d).unwrap();
            if b != "notes" {
                std::fs::write(d.join("rex"), "").unwrap();
            }
        }
        let old = root.join("Versions/2116/Rex Server.app/Contents/MacOS/rex");
        let got = newest_rex(old);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(got, root.join("Versions/2147/Rex Server.app/Contents/MacOS/rex"));
        assert_eq!(newest_rex("/usr/bin/rex".into()), std::path::PathBuf::from("/usr/bin/rex"));
    }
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
    // --refresh: keep the hosts already listed, just restart the watcher.
    let refresh = args.iter().any(|a| a == "--refresh");
    let mut hosts: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !matches!(*a, "--remove" | "--refresh"))
        .collect();
    if hosts.is_empty() && !refresh {
        hosts.push("local");
    }
    if refresh && std::env::consts::OS != "macos" {
        return Ok(()); // systemd units already point at the installed binary
    }
    if let Some(bad) = hosts.iter().find(|h| h.is_empty() || h.contains(['/', ' ', '@'])) {
        bail!("{bad:?}: use a `rex hosts` label or local");
    }
    let flick = std::env::current_exe()?;
    let rex = if remove || refresh { rex_bin().unwrap_or_default() } else { rex_bin()? };
    match std::env::consts::OS {
        "macos" => launchd(&hosts, remove, &flick, &rex, refresh),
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

/// macOS: one login item inside Flick.app (`flick agent supervise`) runs a
/// watcher per host listed in ~/.cache/flick/agent-hosts.
#[cfg(target_os = "macos")]
fn launchd(hosts: &[&str], remove: bool, _flick: &Path, rex: &Path, refresh: bool) -> anyhow::Result<()> {
    use crate::platform::login_macos::{self as login, AGENT_WATCH};
    let (old_rex, mut list) = read_hosts();
    for h in login::remove_legacy() {
        if !list.contains(&h) {
            list.push(h);
        }
    }
    if !refresh {
        for h in hosts {
            let h = h.to_string();
            if remove {
                list.retain(|x| *x != h);
                println!("removed {h}");
            } else if !list.contains(&h) {
                list.push(h);
            }
        }
    }
    let rex = if rex.as_os_str().is_empty() { old_rex.unwrap_or_default() } else { rex.to_path_buf() };
    let mut body = String::from("# Written by `flick agent service`. rex=, then one Rex host per line.\n");
    body.push_str(&format!("rex={}\n", rex.display()));
    for h in &list {
        body.push_str(h);
        body.push('\n');
    }
    write(&hosts_file(), &body)?;
    if list.is_empty() {
        login::disable(AGENT_WATCH)?;
        println!("watcher off");
        return Ok(());
    }
    let st = login::enable(AGENT_WATCH)?;
    println!("watcher {} ({})", st.describe(), list.join(" "));
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn launchd(_: &[&str], _: bool, _: &Path, _: &Path, _: bool) -> anyhow::Result<()> {
    bail!("launchd is macOS-only")
}

fn hosts_file() -> PathBuf {
    paths::cache_dir().join("agent-hosts")
}

/// (rex path, hosts) from ~/.cache/flick/agent-hosts.
fn read_hosts() -> (Option<PathBuf>, Vec<String>) {
    let mut rex = None;
    let mut hosts = vec![];
    for line in std::fs::read_to_string(hosts_file()).unwrap_or_default().lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line.strip_prefix("rex=") {
            Some(p) if !p.is_empty() => rex = Some(PathBuf::from(p)),
            Some(_) => {}
            None => hosts.push(line.to_string()),
        }
    }
    (rex, hosts)
}

/// The macOS login item: run `flick agent watch HOST` for every listed host
/// and restart each one 15s after it exits. Exits 0 (and launchd leaves it
/// alone) when there are no hosts.
fn supervise() -> anyhow::Result<()> {
    let (rex, hosts) = read_hosts();
    if hosts.is_empty() {
        return Ok(());
    }
    let flick = std::env::current_exe()?;
    let threads: Vec<_> = hosts
        .into_iter()
        .map(|host| {
            let flick = flick.clone();
            let rex = rex.clone();
            std::thread::spawn(move || loop {
                let log = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(paths::cache_dir().join(format!("agent-watch-{host}.log")));
                let mut cmd = Command::new(&flick);
                cmd.args(["agent", "watch", &host]);
                if let Some(r) = &rex {
                    cmd.env("FLICK_REX", r);
                }
                if let Ok(f) = log {
                    if let Ok(f2) = f.try_clone() {
                        cmd.stdout(f2);
                    }
                    cmd.stderr(f);
                }
                cmd.status().ok();
                std::thread::sleep(std::time::Duration::from_secs(15));
            })
        })
        .collect();
    for t in threads {
        t.join().ok();
    }
    Ok(())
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
