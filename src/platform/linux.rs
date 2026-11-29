//! Linux: a Wayland layer-shell overlay (via gpui-ce) instead of an AppKit
//! panel. Layer-shell surfaces sit above every window, take keyboard focus
//! while open and never show up in a task switcher or workspace, which is the
//! Spotlight behaviour we have on macOS.
//!
//! The overlay covers the whole output and is transparent; the launcher draws
//! its panel inside at the configured position (Wayland clients can't place
//! their own windows) and treats a click on the empty area as "dismiss". It is
//! opened on show and closed on hide; the app keeps running in between
//! (`QuitMode::Explicit`), so the Lua state and item caches survive.
//!
//! Without layer-shell (X11, GNOME) we fall back to an ordinary popup window.

use super::{ShowRequest, hyprland};
use crate::config::ScreenSel;
use crate::ui::Launcher;
use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    AnyWindowHandle, App, Application, Bounds, Entity, LinuxWindowBackground,
    QuitMode, UniformListScrollHandle, Window, WindowBounds, WindowKind, WindowOptions, point,
    px, size,
};

/// The overlay is created on every show and destroyed on hide.
pub const KEEPS_WINDOW: bool = false;

pub fn application() -> Application {
    gpui_platform::application().with_quit_mode(QuitMode::Explicit)
}

pub fn init(launcher: &Entity<Launcher>, cx: &mut App) {
    if hyprland::active() {
        hyprland::start();
    }
    // The compositor can close our surface on its own (output unplugged, ...).
    let weak = launcher.downgrade();
    cx.on_window_closed(move |cx, id| {
        if let Some(l) = weak.upgrade() {
            l.update(cx, |this, cx| {
                if this.window().is_some_and(|w| w.window_id() == id) {
                    this.detach(cx);
                }
            });
        }
    })
    .detach();
}

pub fn show(launcher: &Entity<Launcher>, req: ShowRequest, cx: &mut App) {
    let (visible, handle, focus) = {
        let l = launcher.read(cx);
        (l.is_visible(), l.window(), l.focus_handle())
    };
    if !visible {
        return;
    }
    let panel_size = size(px(req.window.width), px(req.window.height));

    // Already up (switching pickers, reloading): just keep focus. The overlay
    // re-lays the panel out on render; a fallback window gets resized.
    if let Some(handle) = handle {
        let overlay = launcher.read(cx).is_overlay();
        handle
            .update(cx, |_, window, cx| {
                if !overlay {
                    window.resize(panel_size);
                }
                window.focus(&focus, cx);
            })
            .ok();
        return;
    }

    let display_id = match req.window.screen {
        // Layer-shell's default output is the focused one, which is what
        // "the screen I'm working on" means on a tiling compositor.
        ScreenSel::Mouse => None,
        ScreenSel::Main => cx.primary_display().map(|d| d.id()),
    };
    let attach = |overlay: bool| {
        let root = launcher.clone();
        let focus = focus.clone();
        move |window: &mut Window, cx: &mut App| {
            root.update(cx, |this, cx| this.attach(window, overlay, cx));
            window.focus(&focus, cx);
            root.clone()
        }
    };

    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let options = WindowOptions {
            // 0x0 with all four edges anchored = "size me to the output".
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(0.), px(0.)),
            })),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: if req.blur {
                    hyprland::NAMESPACE_BLUR
                } else {
                    hyprland::NAMESPACE
                }
                .into(),
                layer: Layer::Overlay,
                anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                // Ignore other surfaces' exclusive zones (bars), like a
                // full-screen overlay should.
                exclusive_zone: Some(px(-1.)),
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
                ..Default::default()
            }),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id,
            app_id: Some("flick".into()),
            linux_window_background: LinuxWindowBackground::Transparent,
            ..Default::default()
        };
        match cx.open_window(options, attach(true)) {
            Ok(_) => return,
            Err(e) => crate::log(&format!("layer-shell overlay unavailable ({e}), using a window")),
        }
    }

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            display_id, panel_size, cx,
        ))),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id,
        app_id: Some("flick".into()),
        linux_window_background: if req.blur {
            LinuxWindowBackground::Blurred
        } else {
            LinuxWindowBackground::Transparent
        },
        ..Default::default()
    };
    if let Err(e) = cx.open_window(options, attach(false)) {
        crate::log(&format!("can't open window: {e}"));
        launcher.update(cx, |this, cx| this.detach(cx));
    }
}

pub fn hide(handle: Option<AnyWindowHandle>, cx: &mut App) {
    let Some(handle) = handle else { return };
    handle.update(cx, |_, window, _| window.remove_window()).ok();
}

pub fn scroll_handle(h: &UniformListScrollHandle) -> &UniformListScrollHandle {
    h
}

/// Wayland apps can't grab global keys. Bind `flick toggle <picker>` in the
/// compositor instead; `hotkey`s in the Lua config are ignored here.
pub struct Hotkeys {
    warned: bool,
}

impl Hotkeys {
    pub fn new() -> Self {
        Self { warned: false }
    }

    pub fn listen(_tx: smol::channel::Sender<u32>) {}

    pub fn apply(&mut self, binds: &[(String, String)]) -> Vec<String> {
        if binds.is_empty() || self.warned {
            return vec![];
        }
        self.warned = true;
        vec![format!(
            "ignored on Linux ({}); bind `flick toggle <picker>` in your compositor",
            binds.iter().map(|(k, p)| format!("{k} -> {p}")).collect::<Vec<_>>().join(", ")
        )]
    }

    pub fn picker_for(&self, _id: u32) -> Option<String> {
        None
    }
}

/// Update the launcher from an async task. gpui 0.2's `AsyncApp` returns a
/// `Result` (the app may be gone); gpui-ce's doesn't.
pub fn update_launcher<R>(
    launcher: &Entity<Launcher>,
    cx: &mut gpui::AsyncApp,
    f: impl FnOnce(&mut Launcher, &mut gpui::Context<Launcher>) -> R,
) -> Option<R> {
    Some(launcher.update(cx, f))
}
