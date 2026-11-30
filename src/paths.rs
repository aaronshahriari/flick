use std::path::PathBuf;

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// `$FLICK_CONFIG`, else `$XDG_CONFIG_HOME/flick/init.lua`, else
/// `~/.config/flick/init.lua`.
pub fn config_path() -> PathBuf {
    if let Some(p) = std::env::var_os("FLICK_CONFIG") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"));
    base.join("flick").join("init.lua")
}

pub fn cache_dir() -> PathBuf {
    let dir = home().join(".cache").join("flick");
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// `$XDG_STATE_HOME/flick`, else `~/.local/state/flick`. Kept data that isn't
/// config: the clipboard history.
pub fn state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state"));
    base.join("flick")
}

pub fn socket_path() -> PathBuf {
    cache_dir().join("flick.sock")
}

pub fn log_path() -> PathBuf {
    cache_dir().join("flick.log")
}
