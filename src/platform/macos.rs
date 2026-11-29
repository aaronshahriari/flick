//! The few AppKit calls GPUI doesn't expose: run as a menu-bar-less agent,
//! show/hide the panel without destroying it, and place it on the right
//! screen. GPUI already creates `WindowKind::PopUp` windows as a
//! non-activating NSPanel at popup level that joins every Space, which is
//! exactly the Spotlight/Raycast behaviour: it takes keyboard focus without
//! stealing activation from the app you were in.

use super::ShowRequest;
use crate::config::{ScreenSel, WindowCfg};
use crate::ui::Launcher;
use cocoa::base::{NO, YES, id, nil};
use gpui::{
    AnyWindowHandle, App, AppContext, Application, Bounds, Entity, UniformListScrollHandle,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, px, size,
};
use cocoa::foundation::{NSPoint, NSRect, NSSize};
use objc::{class, msg_send, sel, sel_impl};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// One panel for the app's lifetime, ordered in and out.
pub const KEEPS_WINDOW: bool = true;

pub fn application() -> Application {
    Application::new()
}

/// Become a menu-bar-less agent and create the (hidden) panel up front.
pub fn init(launcher: &Entity<Launcher>, cx: &mut App) {
    set_accessory_policy();
    let bounds = Bounds::centered(None, size(px(760.), px(460.)), cx);
    let root = launcher.clone();
    cx.open_window(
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
        move |window, cx| {
            root.update(cx, |this, cx| this.attach(window, false, cx));
            root.clone()
        },
    )
    .expect("open window");
}

/// Size and place the panel per the picker's config, then bring it up with
/// keyboard focus.
pub fn show(launcher: &Entity<Launcher>, req: ShowRequest, cx: &mut App) {
    let (visible, handle, focus) = {
        let l = launcher.read(cx);
        (l.is_visible(), l.window(), l.focus_handle())
    };
    let (true, Some(handle)) = (visible, handle) else { return };
    handle
        .update(cx, |_, window, _cx| {
            window.set_background_appearance(if req.blur {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Transparent
            });
            show_panel(window, &req.window);
            window.focus(&focus);
        })
        .ok();
}

pub fn hide(handle: Option<AnyWindowHandle>, cx: &mut App) {
    let Some(handle) = handle else { return };
    handle.update(cx, |_, window, _| hide_panel(window)).ok();
}

pub fn scroll_handle(h: &UniformListScrollHandle) -> UniformListScrollHandle {
    h.clone()
}

/// No Dock icon, no menu bar, no Cmd-Tab entry.
fn set_accessory_policy() {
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

fn show_panel(window: &gpui::Window, cfg: &WindowCfg) {
    let Some(w) = ns_window(window) else { return };
    unsafe {
        if let Some(frame) = frame_for(cfg) {
            let _: () = msg_send![w, setFrame: frame display: YES animate: NO];
        }
        let _: () = msg_send![w, makeKeyAndOrderFront: nil];
    }
}

fn hide_panel(window: &gpui::Window) {
    let Some(w) = ns_window(window) else { return };
    unsafe {
        let _: () = msg_send![w, orderOut: nil];
    }
}

/// Update the launcher from an async task. gpui 0.2's `AsyncApp` returns a
/// `Result` (the app may be gone); gpui-ce's doesn't.
pub fn update_launcher<R>(
    launcher: &Entity<Launcher>,
    cx: &mut gpui::AsyncApp,
    f: impl FnOnce(&mut Launcher, &mut gpui::Context<Launcher>) -> R,
) -> Option<R> {
    launcher.update(cx, f).ok()
}
