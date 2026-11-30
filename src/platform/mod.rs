//! Per-OS glue behind one interface:
//!
//! - macOS keeps a single non-activating AppKit panel alive and orders it in
//!   and out (`KEEPS_WINDOW`), with Carbon global hotkeys.
//! - Linux opens a Wayland layer-shell overlay on every show and closes it on
//!   hide (the app itself keeps running), and registers hotkeys and layer
//!   rules with Hyprland when it's the compositor.

use crate::config::WindowCfg;

#[cfg(target_os = "macos")]
pub mod clipboard_macos;
#[cfg(target_os = "macos")]
mod hotkeys_macos;
#[cfg(target_os = "macos")]
pub mod login_macos;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use hotkeys_macos::Hotkeys;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "linux")]
mod hyprland;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

/// What a picker wants from the window when it opens.
pub struct ShowRequest {
    pub window: WindowCfg,
    pub blur: bool,
}

/// Make sure GUI-launched processes (launchd / systemd give us a bare PATH)
/// can still find Homebrew and ~/.local/bin tools that Lua configs shell out to.
pub fn fix_path() {
    let home = crate::paths::home();
    let mut parts: Vec<String> = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let mut extras = vec![home.join(".local/bin").to_string_lossy().to_string()];
    if cfg!(target_os = "macos") {
        extras.push("/opt/homebrew/bin".into());
        extras.push("/opt/homebrew/sbin".into());
    }
    for extra in ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
        extras.push(extra.into());
    }
    for extra in extras {
        if !parts.contains(&extra) {
            parts.push(extra);
        }
    }
    // SAFETY: called once at startup before any other threads exist.
    unsafe { std::env::set_var("PATH", parts.join(":")) };
}
