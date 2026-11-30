//! `flick clip …`: clipboard history on macOS.
//!
//! macOS can't tell anyone the clipboard changed, so `flick clip watch` reads
//! the pasteboard's change counter twice a second (one integer, no prompt) and
//! reads the contents only when it moves. Entries go to
//! ~/.local/state/flick/clipboard-history.json, newest first, in the shape
//! Omarchy writes on Linux, so lua/clip.lua reads either file.
//!
//! The watcher runs as a Flick.app login item, so macOS asks about clipboard
//! access for Flick once, not for some helper process.

// Linux has no watcher, so recording and restoring go unused there.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use crate::paths;
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const USAGE: &str = "\
flick clip — clipboard history (macOS)

USAGE:
  flick clip service on|off|status  record the clipboard from login on
                                    (a Flick.app login item)
  flick clip watch                  record the clipboard until stopped
  flick clip copy N                 put entry N back on the clipboard
  flick clip paste N                copy entry N and press ⌘V in the app in
                                    front (Flick needs Accessibility)
  flick clip delete N               forget entry N
  flick clip clear                  forget everything
  flick clip path                   print the history file

Entries are numbered from 0, newest first. Load the picker in init.lua with
require(\"clip\").setup().

Skipped: anything a password manager marks concealed or transient
(org.nspasteboard.ConcealedType and friends), blank text, text over 1 MB,
images over 32 MB. Keeps the newest 300. A PNG that a screenshot tool copies
from a scratch folder (~/Library, temp) is saved as an image, so the history
keeps it after the tool replaces the file.

On Linux, Omarchy keeps the history; the picker reads its file instead.";

const MAX_ENTRIES: usize = 300;
const MAX_TEXT: usize = 1 << 20;
pub const MAX_IMAGE: usize = 32 << 20;
const POLL: Duration = Duration::from_millis(500);

/// What's on the clipboard, as far as the history cares.
#[derive(Debug, Clone, PartialEq)]
pub enum Clip {
    Text(String),
    /// file:// URLs, as Finder puts them on the pasteboard.
    Files(Vec<String>),
    /// PNG bytes.
    Image(Vec<u8>),
}

/// One history entry. Copied files are stored as text, one file:// URL per
/// line, like Omarchy does. `time` is Unix seconds.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Entry {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<u64>,
    },
    Image {
        path: String,
        mime: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<u64>,
    },
}

impl Entry {
    fn same(&self, other: &Entry) -> bool {
        match (self, other) {
            (Entry::Text { text: a, .. }, Entry::Text { text: b, .. }) => a == b,
            (Entry::Image { path: a, .. }, Entry::Image { path: b, .. }) => a == b,
            _ => false,
        }
    }

    fn to_clip(&self) -> anyhow::Result<Clip> {
        Ok(match self {
            Entry::Text { text, .. } => match file_urls(text) {
                Some(urls) => Clip::Files(urls),
                None => Clip::Text(text.clone()),
            },
            Entry::Image { path, .. } => {
                Clip::Image(std::fs::read(path).with_context(|| format!("can't read {path}"))?)
            }
        })
    }
}

/// Text that is only file:// URLs, one per line.
fn file_urls(text: &str) -> Option<Vec<String>> {
    let urls: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    (!urls.is_empty() && urls.iter().all(|u| u.starts_with("file://"))).then_some(urls)
}

pub fn history_path() -> PathBuf {
    paths::state_dir().join("clipboard-history.json")
}

fn images_dir() -> PathBuf {
    paths::state_dir().join("clipboard-images")
}

pub fn main(args: &[String]) -> anyhow::Result<()> {
    match args.first().map(String::as_str) {
        Some("watch") => watch(),
        Some("service") => service(args.get(1).map(String::as_str)),
        Some("copy") => restore(index(args)?, false),
        Some("paste") => restore(index(args)?, true),
        Some("delete") => {
            let i = index(args)?;
            edit(|h| {
                if i < h.len() {
                    h.remove(i);
                }
            })
        }
        Some("clear") => edit(Vec::clear),
        Some("path") => {
            println!("{}", history_path().display());
            Ok(())
        }
        Some("-h" | "--help" | "help") | None => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => bail!("unknown clip command {other:?}\n\n{USAGE}"),
    }
}

fn index(args: &[String]) -> anyhow::Result<usize> {
    let cmd = &args[0];
    args.get(1)
        .with_context(|| format!("usage: flick clip {cmd} N"))?
        .parse()
        .with_context(|| format!("flick clip {cmd}: N is an entry number, 0 is the newest"))
}

// ── the history file ────────────────────────────────────────────────────

fn load() -> Vec<Entry> {
    let path = history_path();
    let Ok(bytes) = std::fs::read(&path) else { return vec![] };
    match serde_json::from_slice(&bytes) {
        Ok(h) => h,
        Err(e) => {
            // Keep what we can't read instead of overwriting it.
            let bad = path.with_extension("json.bad");
            std::fs::rename(&path, &bad).ok();
            crate::log(&format!("clip: {} unreadable ({e}); moved to {}", path.display(), bad.display()));
            vec![]
        }
    }
}

/// Read, change, and write the history; then drop images nothing points at.
fn edit(f: impl FnOnce(&mut Vec<Entry>)) -> anyhow::Result<()> {
    let mut history = load();
    f(&mut history);
    history.truncate(MAX_ENTRIES);
    let json = serde_json::to_vec(&history)?;
    write_atomic(&history_path(), &json)?;
    prune_images(&history);
    Ok(())
}

fn prune_images(history: &[Entry]) {
    let keep: std::collections::HashSet<&str> = history
        .iter()
        .filter_map(|e| match e {
            Entry::Image { path, .. } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    let Ok(rd) = std::fs::read_dir(images_dir()) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "png") && !keep.contains(p.to_string_lossy().as_ref()) {
            std::fs::remove_file(&p).ok();
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes).with_context(|| format!("can't write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("can't write {}", path.display()))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Put `clip` at the top of the history. Something already there moves up
/// instead of showing twice.
pub fn record(clip: Clip) -> anyhow::Result<()> {
    let time = Some(now());
    let entry = match clip {
        Clip::Text(text) => {
            if text.trim().is_empty() || text.len() > MAX_TEXT {
                return Ok(());
            }
            Entry::Text { text, time }
        }
        Clip::Files(urls) => {
            if urls.is_empty() {
                return Ok(());
            }
            if let Some(png) = scratch_png(&urls) {
                return record(Clip::Image(png));
            }
            Entry::Text { text: urls.join("\n"), time }
        }
        Clip::Image(png) => {
            if png.is_empty() || png.len() > MAX_IMAGE {
                return Ok(());
            }
            let path = images_dir().join(format!("{}.png", sha1_smol::Sha1::from(&png).digest()));
            if !path.exists() {
                write_atomic(&path, &png)?;
            }
            Entry::Image { path: path.to_string_lossy().into_owned(), mime: "image/png".into(), time }
        }
    };
    edit(|h| {
        h.retain(|e| !e.same(&entry));
        h.insert(0, entry);
    })
}

/// Screenshot tools (Macshot, CleanShot, …) copy the PNG they just saved to
/// a scratch folder rather than the pixels, and replace it with the next
/// shot, so a history of paths ends up pointing at nothing. One PNG copied
/// from a scratch folder (~/Library, the temp dirs) is kept as an image.
/// PNGs copied anywhere else in Finder stay files.
fn scratch_png(urls: &[String]) -> Option<Vec<u8>> {
    let [url] = urls else { return None };
    let path = url_path(url)?;
    if !path.to_ascii_lowercase().ends_with(".png") {
        return None;
    }
    let library = format!("{}/Library/", paths::home().display());
    let temp = format!("{}/", std::env::temp_dir().display().to_string().trim_end_matches('/'));
    let scratch = path.starts_with(&library)
        || path.starts_with(&temp)
        || ["/tmp/", "/private/tmp/", "/var/folders/", "/private/var/folders/"]
            .iter()
            .any(|p| path.starts_with(p));
    if !scratch || std::fs::metadata(&path).ok()?.len() as usize > MAX_IMAGE {
        return None;
    }
    let png = std::fs::read(&path).ok()?;
    png.starts_with(b"\x89PNG\r\n\x1a\n").then_some(png)
}

/// file:///a%20b.png → /a b.png
fn url_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(h) = rest.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(h);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

// ── macOS: watch, copy, paste, login item ───────────────────────────────

#[cfg(target_os = "macos")]
fn watch() -> anyhow::Result<()> {
    use crate::platform::clipboard_macos::{self as pb, Read};

    // One watcher at a time. A second one (the login item while you run one
    // by hand) exits 0, so launchd doesn't keep restarting it.
    std::fs::create_dir_all(paths::state_dir())?;
    let lock_path = paths::state_dir().join("clip-watch.lock");
    let lock = std::fs::File::create(&lock_path)?;
    if lock.try_lock().is_err() {
        eprintln!("flick: a clipboard watcher is already running");
        return Ok(());
    }
    crate::log("clip: watching the clipboard");

    let mut last = None;
    let mut warned = false;
    loop {
        let count = pb::change_count();
        if last != Some(count) {
            last = Some(count);
            match pb::read() {
                Read::Clip(c) => {
                    if let Err(e) = record(c) {
                        crate::log(&format!("clip: {e:#}"));
                    }
                }
                Read::Skip => {}
                Read::Blocked if !warned => {
                    warned = true;
                    crate::log(
                        "clip: macOS returned nothing for the clipboard. Allow Flick to paste from \
                         other apps: System Settings → Privacy & Security → Paste from Other Apps",
                    );
                }
                Read::Blocked => {}
            }
        }
        std::thread::sleep(POLL);
    }
}

#[cfg(target_os = "macos")]
fn restore(i: usize, paste: bool) -> anyhow::Result<()> {
    use crate::platform::clipboard_macos as pb;
    let history = load();
    let entry = history.get(i).with_context(|| format!("no entry {i}; there are {}", history.len()))?;
    pb::write(&entry.to_clip()?)?;
    if !paste {
        return Ok(());
    }
    // Asks macOS for Accessibility (it shows its own prompt) the first time.
    if !pb::accessibility(true) {
        bail!(
            "copied, but can't press ⌘V: allow Flick in System Settings → Privacy & Security → \
             Accessibility"
        );
    }
    // Let the popup close and the app underneath get its keyboard back.
    std::thread::sleep(Duration::from_millis(150));
    pb::press_paste()
}

#[cfg(target_os = "macos")]
fn service(cmd: Option<&str>) -> anyhow::Result<()> {
    use crate::platform::login_macos::{self as login, CLIP_WATCH};
    match cmd {
        Some("on") => {
            let st = login::enable(CLIP_WATCH)?;
            println!("clipboard {}", st.describe());
            if st == login::Status::On {
                println!("history  {}", history_path().display());
            }
        }
        Some("off") => {
            login::disable(CLIP_WATCH)?;
            println!("clipboard off");
        }
        Some("status") | None => println!("clipboard {}", login::status(CLIP_WATCH)?.describe()),
        Some(other) => bail!("unknown clip service command {other:?}; on, off or status"),
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
const LINUX: &str = "flick's clipboard watcher is macOS-only. On Linux, Omarchy keeps the \
                     history (~/.local/state/omarchy/clipboard-history.json) and lua/clip.lua reads it";

#[cfg(not(target_os = "macos"))]
fn watch() -> anyhow::Result<()> {
    bail!(LINUX)
}

#[cfg(not(target_os = "macos"))]
fn restore(_: usize, _: bool) -> anyhow::Result<()> {
    bail!(LINUX)
}

#[cfg(not(target_os = "macos"))]
fn service(_: Option<&str>) -> anyhow::Result<()> {
    bail!(LINUX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_match_omarchy() {
        let json = r#"[
            {"type":"text","text":"hi"},
            {"type":"image","path":"/x.png","mime":"image/png","capturedAt":"Sunday 16:03"}
        ]"#;
        let h: Vec<Entry> = serde_json::from_str(json).unwrap();
        assert_eq!(h.len(), 2);
        let out = serde_json::to_string(&Entry::Text { text: "a".into(), time: Some(5) }).unwrap();
        assert_eq!(out, r#"{"type":"text","text":"a","time":5}"#);
    }

    #[test]
    fn scratch_pngs_become_images() {
        assert_eq!(url_path("file:///a%20b/c.png").as_deref(), Some("/a b/c.png"));
        assert_eq!(url_path("file://localhost/x.png").as_deref(), Some("/x.png"));
        assert_eq!(url_path("https://x/y.png"), None);

        let dir = std::env::temp_dir().join(format!("flick shot {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("shot 1.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\nrest").unwrap();
        let not_png = dir.join("fake.png");
        std::fs::write(&not_png, b"hello").unwrap();
        let url = |p: &Path| format!("file://{}", p.display().to_string().replace(' ', "%20"));

        assert_eq!(scratch_png(&[url(&png)]).as_deref(), Some(&b"\x89PNG\r\n\x1a\nrest"[..]));
        assert_eq!(scratch_png(&[url(&not_png)]), None, "not really a PNG");
        assert_eq!(scratch_png(&[url(&png), url(&png)]), None, "more than one file");
        assert_eq!(scratch_png(&["file:///Users/me/Pictures/x.png".into()]), None, "not scratch");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn history_dedups_caps_and_prunes() {
        let dir = std::env::temp_dir().join(format!("flick-clip-test-{}", std::process::id()));
        // SAFETY: the only test that reads XDG_STATE_HOME.
        unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };

        record(Clip::Text("a".into())).unwrap();
        record(Clip::Text("b".into())).unwrap();
        record(Clip::Text("a".into())).unwrap(); // moves up, no duplicate
        record(Clip::Text("  \n".into())).unwrap(); // blank: skipped
        record(Clip::Image(vec![1, 2, 3])).unwrap();
        let h = load();
        assert_eq!(h.len(), 3);
        let Entry::Image { path, .. } = &h[0] else { panic!() };
        assert!(Path::new(path).exists());
        assert!(matches!(&h[1], Entry::Text { text, .. } if text == "a"));

        edit(|h| {
            h.remove(0);
        })
        .unwrap();
        assert!(!Path::new(path).exists(), "unreferenced image is pruned");

        for i in 0..MAX_ENTRIES + 5 {
            record(Clip::Text(i.to_string())).unwrap();
        }
        assert_eq!(load().len(), MAX_ENTRIES);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn files_round_trip() {
        let e = Entry::Text { text: "file:///a/b.txt\nfile:///c".into(), time: None };
        assert_eq!(e.to_clip().unwrap(), Clip::Files(vec!["file:///a/b.txt".into(), "file:///c".into()]));
        let e = Entry::Text { text: "file:///a\nnot a url".into(), time: None };
        assert!(matches!(e.to_clip().unwrap(), Clip::Text(_)));
    }
}
