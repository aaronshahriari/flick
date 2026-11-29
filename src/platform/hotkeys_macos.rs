//! Global hotkeys via Carbon's RegisterEventHotKey (the `global-hotkey`
//! crate). No Accessibility permission needed.

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::HashMap;

pub struct Hotkeys {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    map: HashMap<u32, String>,
}

impl Hotkeys {
    pub fn new() -> Self {
        let manager = match GlobalHotKeyManager::new() {
            Ok(m) => Some(m),
            Err(e) => {
                crate::log(&format!("global hotkeys unavailable: {e}"));
                None
            }
        };
        Self {
            manager,
            registered: vec![],
            map: HashMap::new(),
        }
    }

    /// Forward key-down events (as hotkey ids) to `tx`. Call once.
    pub fn listen(tx: smol::channel::Sender<u32>) {
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            if ev.state == HotKeyState::Pressed {
                tx.try_send(ev.id).ok();
            }
        }));
    }

    /// Replace all bindings. Returns one message per binding that failed.
    pub fn apply(&mut self, binds: &[(String, String)]) -> Vec<String> {
        let Some(manager) = &self.manager else {
            return vec!["no hotkey manager".into()];
        };
        if !self.registered.is_empty() {
            manager.unregister_all(&self.registered).ok();
        }
        self.registered.clear();
        self.map.clear();

        let mut errors = vec![];
        for (spec, picker) in binds {
            let parsed: Result<HotKey, String> =
                expand(spec).parse::<HotKey>().map_err(|e| e.to_string());
            match parsed {
                Ok(hk) => match manager.register(hk) {
                    Ok(()) => {
                        self.registered.push(hk);
                        self.map.insert(hk.id(), picker.clone());
                    }
                    Err(e) => errors.push(format!("{spec} -> {picker}: {e}")),
                },
                Err(e) => errors.push(format!("{spec}: {e}")),
            }
        }
        errors
    }

    pub fn picker_for(&self, id: u32) -> Option<String> {
        self.map.get(&id).cloned()
    }
}

/// "hyper+g" -> "cmd+ctrl+alt+g", "meh+x" -> "ctrl+alt+shift+x". Also accepts
/// "-" as a separator so hotkeys can be written like in-picker keys.
fn expand(spec: &str) -> String {
    let sep = if spec.contains('+') { '+' } else { '-' };
    spec.split(sep)
        .map(|t| match t.trim().to_lowercase().as_str() {
            "hyper" => "cmd+ctrl+alt".to_string(),
            "meh" => "ctrl+alt+shift".to_string(),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join("+")
}
