//! Hyprland layer rules for the overlay, through `hyprctl eval` (Hyprland's
//! Lua API): no open/close animation, and blur behind the translucent panel
//! when the theme asks for it. They're runtime state that a Hyprland config
//! reload wipes, so a thread watches Hyprland's event socket and re-applies
//! them after every `configreloaded`.
//!
//! Hotkeys are not ours to register: bind `flick toggle <picker>` in the
//! Hyprland config.

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Layer-shell namespaces for the overlay, picked per picker by `theme.blur`.
pub const NAMESPACE: &str = "flick";
pub const NAMESPACE_BLUR: &str = "flick-blur";

pub fn active() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

/// Apply the layer rules now and after every Hyprland config reload.
pub fn start() {
    apply_rules();
    std::thread::Builder::new()
        .name("flick-hyprland".into())
        .spawn(watch_events)
        .ok();
}

fn apply_rules() {
    let rules = [
        format!(
            "hl.layer_rule({{ match = {{ namespace = {} }}, no_anim = true }})",
            lua_str(&format!("^{NAMESPACE}$"))
        ),
        // ignore_alpha: only blur behind the panel, not the transparent
        // backdrop that covers the rest of the screen.
        format!(
            "hl.layer_rule({{ match = {{ namespace = {} }}, no_anim = true, blur = true, ignore_alpha = 0 }})",
            lua_str(&format!("^{NAMESPACE_BLUR}$"))
        ),
    ];
    for rule in rules {
        if let Err(e) = eval(&rule) {
            crate::log(&format!("hyprland: layer rule failed: {e}"));
        }
    }
}

fn watch_events() {
    let Some(path) = socket2_path() else { return };
    // Hyprland can be briefly unavailable (e.g. while it starts); keep trying.
    loop {
        if let Ok(stream) = UnixStream::connect(&path) {
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                if line.starts_with("configreloaded>>") {
                    apply_rules();
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
        if !path.exists() {
            return;
        }
    }
}

fn socket2_path() -> Option<PathBuf> {
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)?;
    Some(runtime.join("hypr").join(sig).join(".socket2.sock"))
}

fn eval(code: &str) -> Result<(), String> {
    let out = Command::new("hyprctl")
        .arg("eval")
        .arg(code)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("hyprctl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    if out.status.success() && !text.starts_with("error") {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("{} {}", text.trim(), err.trim()).trim().to_string())
    }
}

fn lua_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
