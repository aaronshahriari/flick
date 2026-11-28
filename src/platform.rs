//! The few AppKit calls GPUI doesn't expose: run as a menu-bar-less agent,
//! show/hide the panel without destroying it, and place it on the right
//! screen. GPUI already creates `WindowKind::PopUp` windows as a
//! non-activating NSPanel at popup level that joins every Space, which is
//! exactly the Spotlight/Raycast behaviour: it takes keyboard focus without
//! stealing activation from the app you were in.

use crate::config::{ScreenSel, WindowCfg};
use cocoa::base::{NO, YES, id, nil};
use cocoa::foundation::{NSPoint, NSRect, NSSize};
use objc::{class, msg_send, sel, sel_impl};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// No Dock icon, no menu bar, no Cmd-Tab entry.
pub fn set_accessory_policy() {
    unsafe {
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        // NSApplicationActivationPolicyAccessory
        let _: () = msg_send![app, setActivationPolicy: 1isize];
    }
}

fn ns_window(window: &gpui::Window) -> Option<id> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(h) => unsafe {
            let view = h.ns_view.as_ptr() as id;
            let w: id = msg_send![view, window];
            (w != nil).then_some(w)
        },
        _ => None,
    }
}

/// The visible frame (minus menu bar and Dock) of the target screen, in
/// AppKit coordinates (origin bottom-left of the primary screen).
fn screen_frame(sel: ScreenSel) -> Option<NSRect> {
    unsafe {
        let screens: id = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![screens, count];
        if count == 0 {
            return None;
        }
        let pick = match sel {
            ScreenSel::Main => 0,
            ScreenSel::Mouse => {
                let mouse: NSPoint = msg_send![class!(NSEvent), mouseLocation];
                (0..count)
                    .find(|&i| {
                        let s: id = msg_send![screens, objectAtIndex: i];
                        let f: NSRect = msg_send![s, frame];
                        mouse.x >= f.origin.x
                            && mouse.x < f.origin.x + f.size.width
                            && mouse.y >= f.origin.y
                            && mouse.y < f.origin.y + f.size.height
                    })
                    .unwrap_or(0)
            }
        };
        let s: id = msg_send![screens, objectAtIndex: pick];
        Some(msg_send![s, visibleFrame])
    }
}

fn frame_for(cfg: &WindowCfg) -> Option<NSRect> {
    let vf = screen_frame(cfg.screen)?;
    let w = (cfg.width as f64).min(vf.size.width);
    let h = (cfg.height as f64).min(vf.size.height);
    let x = vf.origin.x + (vf.size.width - w) * cfg.x as f64 + cfg.offset_x as f64;
    // cfg.y counts down from the top; AppKit's y counts up from the bottom.
    let top = vf.origin.y + vf.size.height - (vf.size.height - h) * cfg.y as f64
        - cfg.offset_y as f64;
    Some(NSRect::new(NSPoint::new(x, top - h), NSSize::new(w, h)))
}

/// Size and place the panel per `cfg`, then bring it up with keyboard focus.
pub fn show(window: &gpui::Window, cfg: &WindowCfg) {
    let Some(w) = ns_window(window) else { return };
    unsafe {
        if let Some(frame) = frame_for(cfg) {
            let _: () = msg_send![w, setFrame: frame display: YES animate: NO];
        }
        let _: () = msg_send![w, makeKeyAndOrderFront: nil];
    }
}

pub fn hide(window: &gpui::Window) {
    let Some(w) = ns_window(window) else { return };
    unsafe {
        let _: () = msg_send![w, orderOut: nil];
    }
}

/// Make sure GUI-launched processes (launchd gives us a bare PATH) can still
/// find Homebrew and ~/.local/bin tools that Lua configs shell out to.
pub fn fix_path() {
    let home = crate::paths::home();
    let mut parts: Vec<String> = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    for extra in [
        home.join(".local/bin").to_string_lossy().to_string(),
        "/opt/homebrew/bin".to_string(),
        "/opt/homebrew/sbin".to_string(),
        "/usr/local/bin".to_string(),
        "/usr/bin".to_string(),
        "/bin".to_string(),
        "/usr/sbin".to_string(),
        "/sbin".to_string(),
    ] {
        if !parts.contains(&extra) {
            parts.push(extra);
        }
    }
    // SAFETY: called once at startup before any other threads exist.
    unsafe { std::env::set_var("PATH", parts.join(":")) };
}
