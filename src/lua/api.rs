//! `flick.*` functions implemented in Rust: process spawning, files, JSON,
//! SQLite, HTTP, hashing. Kept dependency-light and synchronous; they run on
//! the Lua thread, never the UI thread.

use crate::paths;
use mlua::{Lua, LuaSerdeExt, MultiValue, Result as LuaResult, SerializeOptions, Table, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub fn install(lua: &Lua, config_dir: &Path) -> LuaResult<()> {
    let flick = lua.create_table()?;

    flick.set("os", std::env::consts::OS)?; // "macos" | "linux"
    flick.set("home", paths::home().to_string_lossy().to_string())?;
    flick.set("config_dir", config_dir.to_string_lossy().to_string())?;
    flick.set("cache_dir", paths::cache_dir().to_string_lossy().to_string())?;
    flick.set("state_dir", paths::state_dir().to_string_lossy().to_string())?;
    // This binary, for running `flick …` subcommands without relying on PATH.
    if let Ok(exe) = std::env::current_exe() {
        flick.set("exe", exe.to_string_lossy().to_string())?;
    }

    flick.set(
        "log",
        lua.create_function(|_, msg: String| {
            crate::log(&format!("[lua] {msg}"));
            Ok(())
        })?,
    )?;

    flick.set(
        "expand",
        lua.create_function(|_, p: String| Ok(expand(&p).to_string_lossy().to_string()))?,
    )?;

    // ── processes ────────────────────────────────────────────────────────
    flick.set(
        "open",
        lua.create_function(|_, (target, opts): (String, Option<Table>)| {
            let cmd = open_command(&target, opts.as_ref())?;
            spawn_detached(cmd).map_err(mlua::Error::external)
        })?,
    )?;

    // spawn(cmd, {input=, cwd=, env=}). `input` goes to the child's stdin,
    // written from the reaper thread so a big write never blocks Lua.
    flick.set(
        "spawn",
        lua.create_function(|_, (spec, opts): (Value, Option<Table>)| {
            let input = match &opts {
                Some(o) => o.get::<Option<mlua::String>>("input")?,
                None => None,
            };
            let cmd = build_command(spec, opts.as_ref())?;
            let input = input.map(|s| s.as_bytes().to_vec());
            spawn_detached_input(cmd, input).map_err(mlua::Error::external)
        })?,
    )?;

    // Wrap text in bracketed-paste markers so a terminal program reads its
    // newlines as data, not as Enter. No trailing CR: the caller adds one to
    // submit.
    flick.set(
        "bracketed_paste",
        lua.create_function(|lua, text: mlua::String| {
            let mut out = Vec::with_capacity(text.as_bytes().len() + 12);
            out.extend_from_slice(b"\x1b[200~");
            out.extend_from_slice(&text.as_bytes());
            out.extend_from_slice(b"\x1b[201~");
            lua.create_string(out)
        })?,
    )?;

    // run(cmd, opts) -> stdout, exit_code, stderr. Blocks the Lua thread (not
    // the UI), so it's fine for quick commands inside sources.
    flick.set(
        "run",
        lua.create_function(|lua, (spec, opts): (Value, Option<Table>)| {
            let input = match &opts {
                Some(o) => o.get::<Option<mlua::String>>("input")?,
                None => None,
            };
            let mut cmd = build_command(spec, opts.as_ref())?;
            cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = cmd.spawn().map_err(mlua::Error::external)?;
            if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
                stdin.write_all(&input.as_bytes()).ok();
            }
            let out = child.wait_with_output().map_err(mlua::Error::external)?;
            Ok((
                lua.create_string(&out.stdout)?,
                out.status.code().unwrap_or(-1),
                lua.create_string(&out.stderr)?,
            ))
        })?,
    )?;

    flick.set(
        "osascript",
        lua.create_function(|lua, (src, lang): (String, Option<String>)| {
            if !cfg!(target_os = "macos") {
                return Err(mlua::Error::external("flick.osascript is macOS-only"));
            }
            let mut cmd = Command::new("/usr/bin/osascript");
            if let Some(lang) = lang {
                cmd.arg("-l").arg(lang);
            }
            let out = cmd
                .arg("-e")
                .arg(src)
                .stdin(Stdio::null())
                .output()
                .map_err(mlua::Error::external)?;
            Ok((
                lua.create_string(out.stdout.trim_ascii_end())?,
                out.status.code().unwrap_or(-1),
            ))
        })?,
    )?;

    flick.set(
        "notify",
        lua.create_function(|_, (title, body): (String, Option<String>)| {
            let body = body.unwrap_or_default();
            let cmd = if cfg!(target_os = "macos") {
                let script = format!(
                    "display notification {} with title {}",
                    applescript_str(&body),
                    applescript_str(&title)
                );
                let mut cmd = Command::new("/usr/bin/osascript");
                cmd.arg("-e").arg(script);
                cmd
            } else {
                let mut cmd = Command::new("notify-send");
                cmd.arg("--app-name=flick").arg(&title).arg(&body);
                cmd
            };
            spawn_detached(cmd).map_err(mlua::Error::external)?;
            Ok(())
        })?,
    )?;

    // ── files ────────────────────────────────────────────────────────────
    flick.set(
        "read_file",
        lua.create_function(|lua, p: String| match std::fs::read(expand(&p)) {
            Ok(bytes) => Ok(Value::String(lua.create_string(&bytes)?)),
            Err(_) => Ok(Value::Nil),
        })?,
    )?;

    flick.set(
        "write_file",
        lua.create_function(|_, (p, data): (String, mlua::String)| {
            let path = expand(&p);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(mlua::Error::external)?;
            }
            std::fs::write(path, data.as_bytes()).map_err(mlua::Error::external)
        })?,
    )?;

    flick.set(
        "exists",
        lua.create_function(|_, p: String| Ok(expand(&p).exists()))?,
    )?;

    flick.set(
        "mtime",
        lua.create_function(|_, p: String| {
            Ok(std::fs::metadata(expand(&p))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64()))
        })?,
    )?;

    flick.set(
        "list_dir",
        lua.create_function(|_, p: String| {
            let mut names: Vec<String> = std::fs::read_dir(expand(&p))
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            Ok(names)
        })?,
    )?;

    flick.set(
        "mkdir",
        lua.create_function(|_, p: String| {
            std::fs::create_dir_all(expand(&p)).map_err(mlua::Error::external)
        })?,
    )?;

    // ── encoding / hashing ───────────────────────────────────────────────
    flick.set(
        "url_encode",
        lua.create_function(|_, s: String| Ok(url_encode(&s)))?,
    )?;
    flick.set(
        "sha1",
        lua.create_function(|_, s: mlua::String| {
            Ok(sha1_smol::Sha1::from(&*s.as_bytes()).digest().to_string())
        })?,
    )?;
    flick.set(
        "md5",
        lua.create_function(|_, s: mlua::String| Ok(format!("{:x}", md5::compute(&*s.as_bytes()))))?,
    )?;

    // ── json ─────────────────────────────────────────────────────────────
    let json = lua.create_table()?;
    json.set(
        "decode",
        lua.create_function(|lua, s: mlua::String| json_to_lua(lua, &s.as_bytes()))?,
    )?;
    json.set(
        "read",
        lua.create_function(|lua, p: String| match std::fs::read(expand(&p)) {
            Ok(bytes) => json_to_lua(lua, &bytes),
            Err(_) => Ok(Value::Nil),
        })?,
    )?;
    json.set(
        "encode",
        lua.create_function(|lua, (v, pretty): (Value, Option<bool>)| {
            let value: serde_json::Value = lua.from_value(v)?;
            let s = if pretty.unwrap_or(false) {
                serde_json::to_string_pretty(&value)
            } else {
                serde_json::to_string(&value)
            };
            s.map_err(mlua::Error::external)
        })?,
    )?;
    flick.set("json", json)?;

    // ── sqlite ───────────────────────────────────────────────────────────
    // sqlite(path, sql, params?, opts?) -> array of row tables.
    // By default the DB (plus any -journal/-wal) is snapshotted to a temp dir
    // first: browsers keep their DBs locked mid-transaction, and reading the
    // live file can hit half-written pages. On APFS the copy is a clonefile,
    // so it's ~free even for a 100MB History. opts.copy = false reads the
    // live file in immutable mode instead.
    flick.set(
        "sqlite",
        lua.create_function(
            |lua, (p, sql, params, opts): (String, String, Option<Vec<Value>>, Option<Table>)| {
                let copy = match &opts {
                    Some(o) => o.get::<Option<bool>>("copy")?.unwrap_or(true),
                    None => true,
                };
                sqlite_query(lua, &expand(&p), &sql, params.unwrap_or_default(), copy)
                    .map_err(mlua::Error::external)
            },
        )?,
    )?;

    // ── http ─────────────────────────────────────────────────────────────
    let http = lua.create_table()?;
    http.set(
        "get",
        lua.create_function(|lua, (url, opts): (String, Option<Table>)| {
            let timeout = match &opts {
                Some(o) => o.get::<Option<f64>>("timeout")?.unwrap_or(5.0),
                None => 5.0,
            };
            let mut req = ureq::get(&url).timeout(Duration::from_secs_f64(timeout));
            if let Some(headers) = opts.as_ref().map(|o| o.get::<Option<Table>>("headers")) {
                if let Some(headers) = headers? {
                    for pair in headers.pairs::<String, String>() {
                        let (k, v) = pair?;
                        req = req.set(&k, &v);
                    }
                }
            }
            match req.call() {
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.into_string().unwrap_or_default();
                    Ok((Value::String(lua.create_string(body)?), status))
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let body = resp.into_string().unwrap_or_default();
                    Ok((Value::String(lua.create_string(body)?), code))
                }
                Err(_) => Ok((Value::Nil, 0)),
            }
        })?,
    )?;
    flick.set("http", http)?;

    // ── clipboard (pbcopy/pbpaste, wl-copy/wl-paste, xclip) ─────────────
    let clipboard = lua.create_table()?;
    clipboard.set(
        "set",
        lua.create_function(|_, text: mlua::String| {
            let mut child = clipboard_command(true)
                .stdin(Stdio::piped())
                .spawn()
                .map_err(mlua::Error::external)?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(&text.as_bytes()).ok();
            }
            child.wait().ok();
            Ok(())
        })?,
    )?;
    clipboard.set(
        "get",
        lua.create_function(|lua, ()| {
            let out = clipboard_command(false)
                .output()
                .map_err(mlua::Error::external)?;
            lua.create_string(&out.stdout)
        })?,
    )?;
    flick.set("clipboard", clipboard)?;

    lua.globals().set("flick", flick)?;
    Ok(())
}

/// `flick.open(target, {app=, new=, background=, args={}})`. macOS goes
/// through `/usr/bin/open`. On Linux, `app` is a command to run with the
/// target (and `args`) as arguments; otherwise `xdg-open` picks the handler.
fn open_command(target: &str, opts: Option<&Table>) -> LuaResult<Command> {
    let app = match opts {
        Some(o) => o.get::<Option<String>>("app")?,
        None => None,
    };
    let args = match opts {
        Some(o) => o.get::<Option<Vec<String>>>("args")?.unwrap_or_default(),
        None => vec![],
    };
    if cfg!(target_os = "macos") {
        let mut cmd = Command::new("/usr/bin/open");
        if let Some(opts) = opts {
            if opts.get::<Option<bool>>("background")?.unwrap_or(false) {
                cmd.arg("-g");
            }
            if opts.get::<Option<bool>>("new")?.unwrap_or(false) {
                cmd.arg("-n");
            }
        }
        if let Some(app) = app {
            cmd.arg("-a").arg(app);
        }
        if !target.is_empty() {
            cmd.arg(target);
        }
        if !args.is_empty() {
            cmd.arg("--args").args(args);
        }
        return Ok(cmd);
    }
    let mut cmd = match app {
        Some(app) => {
            let mut cmd = Command::new(app);
            cmd.args(args);
            cmd
        }
        None => Command::new("xdg-open"),
    };
    if !target.is_empty() {
        cmd.arg(target);
    }
    Ok(cmd)
}

fn clipboard_command(copy: bool) -> Command {
    if cfg!(target_os = "macos") {
        return Command::new(if copy { "/usr/bin/pbcopy" } else { "/usr/bin/pbpaste" });
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let mut cmd = Command::new(if copy { "wl-copy" } else { "wl-paste" });
        if !copy {
            cmd.arg("--no-newline");
        }
        return cmd;
    }
    let mut cmd = Command::new("xclip");
    cmd.args(["-selection", "clipboard"]);
    if !copy {
        cmd.arg("-o");
    }
    cmd
}

pub fn expand(p: &str) -> PathBuf {
    if p == "~" {
        return paths::home();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        return paths::home().join(rest);
    }
    PathBuf::from(p)
}

fn json_to_lua(lua: &Lua, bytes: &[u8]) -> LuaResult<Value> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(mlua::Error::external)?;
    lua.to_value_with(
        &value,
        SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false),
    )
}

/// A string runs through `/bin/sh -c`; a table is argv.
fn build_command(spec: Value, opts: Option<&Table>) -> LuaResult<Command> {
    let mut cmd = match spec {
        Value::String(s) => {
            let mut c = Command::new("/bin/sh");
            c.arg("-c").arg(s.to_str()?.to_string());
            c
        }
        Value::Table(t) => {
            let argv: Vec<String> = t.sequence_values::<String>().collect::<LuaResult<_>>()?;
            let (prog, args) = argv
                .split_first()
                .ok_or_else(|| mlua::Error::runtime("empty command"))?;
            let mut c = Command::new(prog);
            c.args(args);
            c
        }
        _ => return Err(mlua::Error::runtime("command must be a string or a table")),
    };
    if let Some(opts) = opts {
        if let Some(cwd) = opts.get::<Option<String>>("cwd")? {
            cmd.current_dir(expand(&cwd));
        }
        if let Some(env) = opts.get::<Option<Table>>("env")? {
            for pair in env.pairs::<String, String>() {
                let (k, v) = pair?;
                cmd.env(k, v);
            }
        }
    }
    Ok(cmd)
}

/// Fire and forget. A thread reaps the child so it never lingers as a zombie.
fn spawn_detached(cmd: Command) -> std::io::Result<u32> {
    spawn_detached_input(cmd, None)
}

/// As `spawn_detached`, with `input` written to stdin and stdin then closed.
fn spawn_detached_input(mut cmd: Command, input: Option<Vec<u8>>) -> std::io::Result<u32> {
    let mut child = cmd
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let pid = child.id();
    let stdin = child.stdin.take();
    std::thread::spawn(move || {
        if let (Some(input), Some(mut stdin)) = (input, stdin) {
            stdin.write_all(&input).ok();
            drop(stdin);
        }
        child.wait().ok();
    });
    Ok(pid)
}

fn applescript_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn sqlite_query(
    lua: &Lua,
    path: &Path,
    sql: &str,
    params: Vec<Value>,
    copy: bool,
) -> anyhow::Result<MultiValue> {
    use rusqlite::{OpenFlags, types::ValueRef};

    let mut tmp_dir = None;
    let conn = if copy {
        let dir = std::env::temp_dir().join(format!(
            "flick-sqlite-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("db");
        std::fs::copy(path, &file)?;
        for suffix in ["-journal", "-wal", "-shm"] {
            let src = PathBuf::from(format!("{}{suffix}", path.display()));
            if src.exists() {
                std::fs::copy(&src, format!("{}{suffix}", file.display())).ok();
            }
        }
        tmp_dir = Some(dir);
        // Read-write on our private copy, so SQLite can roll back a hot
        // journal and give us the last committed state.
        rusqlite::Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_WRITE)?
    } else {
        let uri = format!("file:{}?immutable=1", uri_escape(&path.to_string_lossy()));
        rusqlite::Connection::open_with_flags(
            uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )?
    };

    let result = (|| -> anyhow::Result<Table> {
        let mut stmt = conn.prepare(sql)?;
        let names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
        let sql_params: Vec<rusqlite::types::Value> = params
            .into_iter()
            .map(|v| match v {
                Value::Integer(i) => rusqlite::types::Value::Integer(i),
                Value::Number(n) => rusqlite::types::Value::Real(n),
                Value::Boolean(b) => rusqlite::types::Value::Integer(b as i64),
                Value::String(s) => {
                    rusqlite::types::Value::Text(s.to_string_lossy().to_string())
                }
                _ => rusqlite::types::Value::Null,
            })
            .collect();
        let mut rows = stmt.query(rusqlite::params_from_iter(sql_params))?;
        let out = lua.create_table()?;
        let mut n = 0;
        while let Some(row) = rows.next()? {
            let t = lua.create_table()?;
            for (i, name) in names.iter().enumerate() {
                let v = match row.get_ref(i)? {
                    ValueRef::Null => continue,
                    ValueRef::Integer(i) => Value::Integer(i),
                    ValueRef::Real(f) => Value::Number(f),
                    ValueRef::Text(b) | ValueRef::Blob(b) => Value::String(lua.create_string(b)?),
                };
                t.raw_set(name.as_str(), v)?;
            }
            n += 1;
            out.raw_set(n, t)?;
        }
        Ok(out)
    })();

    drop(conn);
    if let Some(dir) = tmp_dir {
        std::fs::remove_dir_all(dir).ok();
    }
    Ok(MultiValue::from_vec(vec![Value::Table(result?)]))
}

fn uri_escape(p: &str) -> String {
    p.replace('%', "%25")
        .replace(' ', "%20")
        .replace('?', "%3f")
        .replace('#', "%23")
}
