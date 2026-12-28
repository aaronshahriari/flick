# Interfaces between packages

The contract the packages are written against. Names and shapes here are fixed; helpers are up to each package.
`needs`/`fails` rows may be added where Blood requires them. If something here can't work in Blood, change it in the
smallest way and say so in your report.

## Settings

Every field of `Theme`, `WindowCfg`, `PreviewCfg`, `InputCfg` and `PickerSpec` in `core/config.blood` can be set from
Lua under its own name, globally or per picker (`matched` is `match` in Lua, as in the Rust version). `flick.lua` reads
all of them, `app/` honours all of them, and a config that sets none of the new ones looks exactly as it does today.

## flick.core (pure)

`model.blood` and `config.blood` exist. Add:

```
// keys.blood
fn normalize_key(k: str) -> str                     // "Alt+Return" -> "alt-enter"; port of lua::normalize_key
fn pretty_key(k: str, mac: bool) -> str             // both versions of ui.rs pretty_key
fn parse_builtin(s: str) -> Option<Builtin>
fn default_keys() -> Vec<KeyBind>
fn parse_color(s: str) -> Option<Rgba>              // #rgb #rrggbb #rrggbbaa
struct HotkeyCombo { cmd, ctrl, alt, shift: bool, key: str }      // key is normalized: "g", "space", "f5"
fn parse_hotkey(spec: str) -> Option<HotkeyCombo>   // "hyper+g" (cmd+ctrl+alt), "meh+x" (ctrl+alt+shift), "+" or "-"

// matcher.blood, over Blood's `fuzzy` package. fzf syntax: terms, 'exact, ^prefix, suffix$, !not. Smart case.
struct Span { start: u64, end: u64 }                // byte range
fn Matcher.new() -> Matcher
fn Matcher.set_query(mut m: Matcher, q: str)
fn Matcher.is_empty(m: Matcher) -> bool
fn Matcher.score(mut m: Matcher, item: Item) -> Option<i64>        // Some(0) when the query is empty
fn Matcher.highlights(mut m: Matcher, item: Item) -> Vec<Span>     // within title, runs merged

// edit.blood: the text box, pure. Byte cursors, always on a char boundary.
struct Edit { text: str, cursor: u64 }
fn Edit.key(mut e: Edit, key: str, compose: bool) -> bool          // the keys of ui.rs edit_key except paste; false: not an editing key
fn Edit.insert(mut e: Edit, s: str)
fn paste_text(s: str, compose: bool) -> str                        // newline/tab clean-up of ui.rs paste

// markdown.blood, over Blood's `md` package; the same subset and result as markdown.rs
struct Run { len: u64, bold, italic, code: bool }                  // byte lengths, cover the text
enum Block { Text { kind: TextKind, indent: u8, text: str, runs: Vec<Run> }, Code {..}, Rule, ... }   // mirror markdown.rs
fn parse_markdown(src: str) -> Vec<Block>

// command.blood
enum Command { Open { picker, query: Option<str> }, Toggle { picker }, Hide, Reload, Quit, List }
fn parse_command(args: Vec<str>) -> Result<Command, str>
fn encode_args(args: Vec<str>) -> str       // one JSON array of strings, no newline: the wire format of ipc.rs
fn decode_args(line: str) -> Result<Vec<str>, str>
```

## flick.sys

```
const NAME
fn home() -> str;  fn config_path() -> str;  fn cache_dir() -> str;  fn state_dir() -> str
fn socket_path() -> str;  fn log_path() -> str;  fn expand(p: str) -> str        // ~ and ~/
fn exe_path() -> str                         // absolute path of this binary
fn log(msg: str)                             // "[secs] msg" to stderr and the log file
fn fix_path()                                // platform::fix_path

struct Cmd { argv: Vec<str>, cwd: Option<str>, env: Vec<(str, str)>, input: Option<Vec<u8>> }
struct Output { stdout: Vec<u8>, stderr: Vec<u8>, code: i32 }      // code -1 when killed by a signal
fn run(cmd: Cmd) -> Output fails { Error }   // waits; input written without deadlocking on a full pipe
fn spawn(cmd: Cmd) -> i32 fails { Error }    // detached, stdout/stderr to /dev/null, reaped, returns the pid
struct OpenOpts { app: Option<str>, new: bool, background: bool, args: Vec<str> }
fn open_cmd(target: str, opts: OpenOpts) -> Cmd
fn notify_cmd(title: str, body: str) -> Cmd
fn clipboard_set(text: [u8]) fails { Error };  fn clipboard_get() -> Vec<u8> fails { Error }

fn read_file(p: str) -> Option<Vec<u8>>;  fn write_file(p: str, data: [u8]) fails { Error }   // makes parents
fn write_atomic(p: str, data: [u8]) fails { Error }
fn exists(p: str) -> bool;  fn mtime(p: str) -> Option<f64>;  fn list_dir(p: str) -> Vec<str>;  fn mkdir(p: str) fails { Error }
fn url_encode(s: [u8]) -> str;  fn sha1_hex(b: [u8]) -> str;  fn md5_hex(b: [u8]) -> str

enum Cell { Null, Int { v: i64 }, Real { v: f64 }, Text { v: Vec<u8> }, Blob { v: Vec<u8> } }
struct Rows { names: Vec<str>, rows: Vec<Vec<Cell>> }
fn sqlite_query(path: str, sql: str, params: Vec<Cell>, copy: bool) -> Rows fails { Error }

struct HttpReply { status: u16, body: Vec<u8> }
fn http_get(url: str, timeout_secs: f64, headers: Vec<(str, str)>) -> Option<HttpReply>       // None: no reply at all

struct Error { msg: str }                    // printed to users as is
```

## flick.lua

```
enum Request {
    Load
    Source { picker: str, source: u64, session: u64 }
    Query { picker: str, query: str, session: u64, seq: u64 }
    Action { picker: str, key: str, item: Option<ItemRef>, query: str, arg: Option<str>, session: u64 }
    Preview { picker: str, item: Option<ItemRef>, arg: Option<str>, session: u64 }
    Header { picker: str, arg: Option<str>, session: u64 }
}
enum Reply {     // echoes what the UI needs to match a reply to its request
    Load { result: Result<Config, str> }
    Source { picker: str, source: u64, session: u64, result: Result<Vec<Item>, str> }
    Query { picker: str, session: u64, seq: u64, result: Result<QueryResult, str> }
    Action { picker: str, session: u64, result: Result<Outcome, str> }
    Preview { picker: str, item: Option<ItemRef>, session: u64, result: Result<Option<Preview>, str> }
    Header { picker: str, session: u64, result: Result<Option<Header>, str> }
}
fn Runtime.new(config_path: str) -> Runtime
fn Runtime.handle(mut rt: Runtime, move req: Request) -> Reply      // never traps on bad Lua
fn Runtime.close(move rt: Runtime)
```

The request loop and its thread live in `app/`. `max_rows` stays in `WindowCfg`; the app turns it into a height.

## flick.mac (macOS only; every function exists on Linux too and does nothing or fails with a clear Error)

```
fn exec_from_bundle()                                              // login_macos.rs
enum LoginStatus { Off, On, NeedsApproval, NotFound };  fn LoginStatus.describe(s) -> str
fn login_status(label: str) -> LoginStatus fails { Error };  login_enable;  login_disable;  login_restart;  remove_legacy() -> Vec<str>
enum Clip { Text { text: str }, Files { urls: Vec<str> }, Image { png: Vec<u8> } }
enum PasteRead { Clip { clip: Clip }, Skip, Blocked }
fn pb_change_count() -> i64;  fn pb_read() -> PasteRead;  fn pb_write(clip: Clip) fails { Error }
fn accessibility(prompt: bool) -> bool;  fn press_paste() fails { Error }
struct Frame { x, y, w, h: f32 }                                   // what ui.Window.set_panel_origin / set_logical_size want
fn panel_frame(cfg: WindowCfg) -> Option<Frame>                    // macos.rs screen_frame + frame_for
fn set_accessory();  fn set_blur(window_handle: u64, on: bool, radius: f32)
fn key_code(key: str) -> Option<u32>                               // Carbon virtual key code for register_hotkey
```
