//! A tiny line protocol over a Unix socket, so anything (skhd, Hammerspoon,
//! Karabiner, a shell script) can drive the running daemon:
//!
//!   flick open web            show the "web" picker
//!   flick open web "rust"     ...with a query typed in
//!   flick toggle web          show, or hide if it's already showing
//!   flick hide | reload | quit | list

use crate::paths;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum Command {
    Open { picker: String, query: Option<String> },
    Toggle { picker: String },
    Hide,
    Reload,
    Quit,
    List,
}

impl Command {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let arg = |i: usize| args.get(i).cloned();
        match args.first().map(String::as_str) {
            Some("open") => Ok(Command::Open {
                picker: arg(1).ok_or("usage: open <picker> [query]")?,
                query: arg(2),
            }),
            Some("toggle") => Ok(Command::Toggle {
                picker: arg(1).ok_or("usage: toggle <picker>")?,
            }),
            Some("hide") => Ok(Command::Hide),
            Some("reload") => Ok(Command::Reload),
            Some("quit") => Ok(Command::Quit),
            Some("list") => Ok(Command::List),
            Some(other) => Err(format!("unknown command {other:?}")),
            None => Err("empty command".into()),
        }
    }
}

/// Wire format: one JSON array of strings per line.
pub fn send(args: &[String]) -> anyhow::Result<String> {
    let mut stream = UnixStream::connect(paths::socket_path()).map_err(|e| {
        anyhow::anyhow!("flick daemon isn't running ({e}); start it with `flick daemon`")
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let line = serde_json::to_string(args)?;
    stream.write_all(line.as_bytes())?;
    stream.write_all(b"\n")?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    Ok(reply.trim_end().to_string())
}

pub fn is_running() -> bool {
    UnixStream::connect(paths::socket_path()).is_ok()
}

pub type Responder = smol::channel::Sender<String>;

/// Accept connections on a background thread; each parsed command goes to
/// the UI over `tx` along with a channel for the reply line.
pub fn serve(tx: smol::channel::Sender<(Command, Responder)>) -> anyhow::Result<()> {
    let path = paths::socket_path();
    std::fs::remove_file(&path).ok();
    let listener = UnixListener::bind(&path)?;
    std::thread::Builder::new()
        .name("flick-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                std::thread::spawn(move || handle(stream, tx));
            }
        })?;
    Ok(())
}

fn handle(stream: UnixStream, tx: smol::channel::Sender<(Command, Responder)>) {
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let reply = match serde_json::from_str::<Vec<String>>(line.trim())
        .map_err(|e| e.to_string())
        .and_then(|args| Command::parse(&args))
    {
        Ok(cmd) => {
            let (rtx, rrx) = smol::channel::bounded(1);
            if tx.send_blocking((cmd, rtx)).is_err() {
                "err daemon shutting down".to_string()
            } else {
                rrx.recv_blocking()
                    .unwrap_or_else(|_| "err no reply".to_string())
            }
        }
        Err(e) => format!("err {e}"),
    };
    let mut stream = &stream;
    stream.write_all(reply.as_bytes()).ok();
    stream.write_all(b"\n").ok();
}
