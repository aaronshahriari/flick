//! Login items through SMAppService (macOS 13+). The launchd plists ship
//! inside the signed Flick.app (Contents/Library/LaunchAgents) and the app
//! registers them itself, so they show up under System Settings → Login
//! Items as Flick's, instead of loose plists in ~/Library/LaunchAgents.

#![allow(deprecated)] // cocoa 0.26 points at objc2; macos.rs uses the same calls.

use anyhow::{Context, bail};
use cocoa::base::{BOOL, NO, id, nil};
use cocoa::foundation::NSString;
use objc::runtime::Class;
use objc::{class, msg_send, sel, sel_impl};
use std::ffi::CStr;
use std::os::raw::c_char;
use std::process::Command;

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

pub const DAEMON: &str = "com.aaronshahriari.flick";
pub const AGENT_WATCH: &str = "com.aaronshahriari.flick.agent-watch";
pub const CLIP_WATCH: &str = "com.aaronshahriari.flick.clip-watch";

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    On,
    NeedsApproval,
    NotFound,
}

impl Status {
    pub fn describe(&self) -> &'static str {
        match self {
            Status::Off => "off",
            Status::On => "on",
            Status::NeedsApproval => "waiting for approval in System Settings → General → Login Items",
            Status::NotFound => "not found: run Flick from /Applications/Flick.app",
        }
    }
}

/// When `flick` runs through a symlink (~/.local/bin/flick), re-exec the real
/// binary so AppKit and SMAppService see Flick.app as the main bundle.
pub fn exec_from_bundle() {
    use std::os::unix::process::CommandExt;
    let Ok(exe) = std::env::current_exe() else { return };
    let Ok(real) = exe.canonicalize() else { return };
    if real == exe || !real.to_string_lossy().contains(".app/Contents/MacOS/") {
        return;
    }
    let err = Command::new(&real).args(std::env::args_os().skip(1)).exec();
    eprintln!("flick: can't run {}: {err}", real.display());
}

fn service(label: &str) -> anyhow::Result<id> {
    let class = Class::get("SMAppService").context("login items need macOS 13 or later")?;
    unsafe {
        let bundle: id = msg_send![class!(NSBundle), mainBundle];
        let ident: id = msg_send![bundle, bundleIdentifier];
        if ident == nil {
            bail!("not running from Flick.app; reinstall with install.sh");
        }
        let name = NSString::alloc(nil).init_str(&format!("{label}.plist"));
        let svc: id = msg_send![class, agentServiceWithPlistName: name];
        if svc == nil {
            bail!("no {label}.plist in Flick.app");
        }
        Ok(svc)
    }
}

pub fn status(label: &str) -> anyhow::Result<Status> {
    let svc = service(label)?;
    let st: isize = unsafe { msg_send![svc, status] };
    Ok(match st {
        1 => Status::On,
        2 => Status::NeedsApproval,
        3 => Status::NotFound,
        _ => Status::Off,
    })
}

/// Register the login item, or restart it if it's already on (so a new
/// Flick.app takes over).
pub fn enable(label: &str) -> anyhow::Result<Status> {
    let svc = service(label)?;
    if status(label)? == Status::On {
        restart(label);
        return Ok(Status::On);
    }
    unsafe {
        let mut err: id = nil;
        let ok: BOOL = msg_send![svc, registerAndReturnError: &mut err];
        if ok == NO {
            let st = status(label)?;
            if st == Status::NeedsApproval {
                let _: () = msg_send![class!(SMAppService), openSystemSettingsLoginItems];
                return Ok(st);
            }
            bail!("can't register {label}: {}", describe(err));
        }
    }
    status(label)
}

pub fn disable(label: &str) -> anyhow::Result<()> {
    let svc = service(label)?;
    if status(label)? == Status::Off {
        return Ok(());
    }
    unsafe {
        let mut err: id = nil;
        let ok: BOOL = msg_send![svc, unregisterAndReturnError: &mut err];
        if ok == NO {
            bail!("can't unregister {label}: {}", describe(err));
        }
    }
    Ok(())
}

/// Restart a registered login item.
pub fn restart(label: &str) {
    Command::new("/bin/launchctl")
        .args(["kickstart", "-k", &format!("gui/{}/{label}", uid())])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok();
}

fn uid() -> u32 {
    unsafe extern "C" {
        fn getuid() -> u32;
    }
    unsafe { getuid() }
}

fn describe(err: id) -> String {
    if err == nil {
        return "unknown error".into();
    }
    unsafe {
        let d: id = msg_send![err, localizedDescription];
        let s: *const c_char = msg_send![d, UTF8String];
        CStr::from_ptr(s).to_string_lossy().into_owned()
    }
}

/// Unload and delete plists that older installers wrote into
/// ~/Library/LaunchAgents (com.flick.daemon, com.flick.agent-watch.HOST).
/// Returns the agent-watch hosts they had, so the new login item keeps them.
pub fn remove_legacy() -> Vec<String> {
    let dir = crate::paths::home().join("Library/LaunchAgents");
    let mut hosts = vec![];
    let Ok(rd) = std::fs::read_dir(&dir) else { return hosts };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(label) = name.strip_suffix(".plist") else { continue };
        if label != "com.flick.daemon" && !label.starts_with("com.flick.agent-watch.") {
            continue;
        }
        if let Some(h) = label.strip_prefix("com.flick.agent-watch.") {
            hosts.push(h.to_string());
        }
        Command::new("/bin/launchctl")
            .args(["bootout", &format!("gui/{}/{label}", uid())])
            .stderr(std::process::Stdio::null())
            .status()
            .ok();
        std::fs::remove_file(e.path()).ok();
        println!("removed old {}", e.path().display());
    }
    hosts
}
