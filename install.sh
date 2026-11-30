#!/bin/sh
# flick installer. Same script on macOS and Linux.
#
#   curl -fsSL https://raw.githubusercontent.com/aaronshahriari/flick/master/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/aaronshahriari/flick/master/install.sh | sh -s -- --service --agents
#   ./install.sh [--service] [--agents] [--clipboard] [--source]
#
# Piped, it downloads the release for this machine (`gh` when you are logged
# in, else curl). From a checkout, or with --source, it builds with cargo.
# macOS: installs Flick.app (signed and notarized) into /Applications, or
# ~/Applications, and links ~/.local/bin/flick to it. Linux: installs
# ~/.local/bin/flick. Writes $XDG_CONFIG_HOME/flick, or ~/.config/flick, if
# that path does not already exist.
#
#   --service   start the flick daemon at login
#               macOS: a Flick.app login item (System Settings → Login Items)
#               Linux: $XDG_CONFIG_HOME/systemd/user/flick.service
#   --agents    set up the agent picker: the pi hook, a login service that
#               watches this machine's Rex server, and lua/agent.lua
#   --clipboard set up the clipboard picker: lua/clip.lua, and on macOS a
#               login item that records the clipboard (Linux reads Omarchy's)
#   --source    build from source even when piped
#
# FLICK_GH       owner/repo for releases (default: aaronshahriari/flick)
# FLICK_VERSION  release tag (default: the latest release)
# FLICK_REPO     git url, for --source when piped
# FLICK_REF      branch or tag, for --source when piped (default: master)
set -eu

GH_REPO="${FLICK_GH:-aaronshahriari/flick}"
VERSION="${FLICK_VERSION:-}"
REPO_URL="${FLICK_REPO:-https://github.com/aaronshahriari/flick.git}"
REF="${FLICK_REF:-master}"

usage() {
  cat <<'EOF'
usage: install.sh [--service] [--agents] [--clipboard] [--source]

  installs flick (a release when piped, else built from source) and writes a
  default config to $XDG_CONFIG_HOME/flick or ~/.config/flick if you don't
  have one. macOS: /Applications/Flick.app, linked from ~/.local/bin/flick.
  Linux: ~/.local/bin/flick.

  --service  start flick at login (a Flick.app login item on macOS, a systemd user service on Linux)
  --agents   set up the agent picker: pi hook, Rex watcher at login, lua/agent.lua
  --clipboard  set up the clipboard picker: lua/clip.lua, and a clipboard watcher at login (macOS)
  --source   build with cargo instead of downloading a release
EOF
}

service=0
agents=0
clipboard=0
source_build=0
for arg in "$@"; do
  case $arg in
    --service) service=1 ;;
    --agents) agents=1 ;;
    --clipboard) clipboard=1 ;;
    --agent)
      echo "flick: --agent is now --service (start at login). --agents sets up the agent picker." >&2
      exit 1
      ;;
    --source) source_build=1 ;;
    -h|--help) usage; exit 0 ;;
    *)
      echo "flick: unknown option: $arg" >&2
      usage >&2
      exit 1
      ;;
  esac
done

# Piped `curl | sh` has no script path. A file next to Cargo.toml is a checkout.
piped() {
  case "$0" in
    sh|*/sh|bash|*/bash|dash|*/dash|zsh|*/zsh|ksh|*/ksh) return 0 ;;
  esac
  [ -f "$0" ] || return 0
  return 1
}

linux_lib_hint() {
  echo "  arch:   sudo pacman -S wayland libxkbcommon libxkbcommon-x11 libxcb fontconfig freetype2 vulkan-icd-loader pkgconf" >&2
  echo "  debian: sudo apt install libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libfontconfig1-dev libfreetype6-dev libvulkan-dev pkg-config" >&2
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

target() {
  case "$(uname -s)/$(uname -m)" in
    Darwin/arm64) echo aarch64-apple-darwin ;;
    Darwin/x86_64) echo x86_64-apple-darwin ;;
    Linux/x86_64) echo x86_64-unknown-linux-gnu ;;
    Linux/aarch64|Linux/arm64) echo aarch64-unknown-linux-gnu ;;
    *) return 1 ;;
  esac
}

# Fetch and unpack the release into $tmp. Sets built, config_src, and app on
# macOS. Returns non-zero when there's nothing to download, so the caller can
# build instead.
download() {
  t=$(target) || return 1
  case $t in
    *-apple-darwin) asset="Flick-$t.zip" ;;
    *) asset="flick-$t.tar.gz" ;;
  esac
  if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
    # Works for a private repo too.
    gh release download ${VERSION:+"$VERSION"} --repo "$GH_REPO" \
      --pattern "$asset" --pattern "$asset.sha256" --dir "$tmp" >/dev/null 2>&1 || return 1
  else
    if [ -n "$VERSION" ]; then
      base="https://github.com/$GH_REPO/releases/download/$VERSION"
    else
      base="https://github.com/$GH_REPO/releases/latest/download"
    fi
    curl -fsSL -o "$tmp/$asset" "$base/$asset" || return 1
    curl -fsSL -o "$tmp/$asset.sha256" "$base/$asset.sha256" || return 1
  fi
  if command -v sha256sum >/dev/null 2>&1; then
    sum="sha256sum -c"
  else
    sum="shasum -a 256 -c"
  fi
  (cd "$tmp" && $sum "$asset.sha256" >/dev/null) || {
    echo "flick: checksum mismatch for $asset" >&2
    exit 1
  }
  case $asset in
    *.zip)
      ditto -x -k "$tmp/$asset" "$tmp"
      app="$tmp/Flick.app"
      built="$app/Contents/MacOS/flick"
      config_src="$app/Contents/Resources/config"
      ;;
    *)
      tar -xzf "$tmp/$asset" -C "$tmp"
      built="$tmp/flick-$t/flick"
      config_src="$tmp/flick-$t/config"
      ;;
  esac
  printf '%-8s %s\n' release "${VERSION:-latest} ($t)"
}

build_from_source() {
  if piped; then
    command -v git >/dev/null 2>&1 || {
      echo "flick: git is required" >&2
      exit 1
    }
    git clone --depth 1 --branch "$REF" "$REPO_URL" "$tmp/flick"
    src="$tmp/flick"
  else
    src=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
    [ -f "$src/Cargo.toml" ] || {
      echo "flick: Cargo.toml not next to install.sh" >&2
      exit 1
    }
  fi

  command -v cargo >/dev/null 2>&1 || {
    echo "flick: cargo not found" >&2
    echo "  curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh" >&2
    exit 1
  }

  if [ "$(uname -s)" = Linux ]; then
    command -v pkg-config >/dev/null 2>&1 || {
      echo "flick: pkg-config not found" >&2
      linux_lib_hint
      exit 1
    }
    missing=""
    for pc in fontconfig freetype2 xcb xkbcommon xkbcommon-x11 wayland-client; do
      pkg-config --exists "$pc" 2>/dev/null || missing="$missing $pc"
    done
    if [ -n "$missing" ]; then
      echo "flick: missing$missing" >&2
      linux_lib_hint
      exit 1
    fi
  fi

  cargo build --release --manifest-path "$src/Cargo.toml"
  built="$src/target/release/flick"
  config_src="$src/config"
  if [ "$(uname -s)" = Darwin ]; then
    version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$src/Cargo.toml" | head -1)
    app=$("$src/scripts/bundle-macos.sh" "$built" "$tmp" "$version")
    # Ad-hoc: enough for login items on this Mac. Releases use a Developer ID.
    codesign --force --sign - "$app" >/dev/null
    built="$app/Contents/MacOS/flick"
  fi
}

if piped && [ "$source_build" -eq 0 ]; then
  if ! download; then
    echo "flick: no release binary to download; building from source" >&2
    build_from_source
  fi
else
  build_from_source
fi

bin="$HOME/.local/bin/flick"
mkdir -p "$HOME/.local/bin"
if [ -x "$bin" ]; then
  "$bin" quit >/dev/null 2>&1 || true
fi
if [ "$(uname -s)" = Darwin ]; then
  if [ -w /Applications ]; then apps=/Applications; else apps="$HOME/Applications"; fi
  mkdir -p "$apps"
  dest="$apps/Flick.app"
  rm -rf "$dest.new"
  ditto "$app" "$dest.new"
  rm -rf "$dest"
  mv "$dest.new" "$dest"
  ln -sfn "$dest/Contents/MacOS/flick" "$bin"
  printf '%-8s %s\n' app "$dest"
  printf '%-8s %s -> %s\n' binary "$bin" "$dest/Contents/MacOS/flick"
else
  cp "$built" "$bin.new"
  chmod +x "$bin.new"
  mv -f "$bin.new" "$bin"
  printf '%-8s %s\n' binary "$bin"
fi
# A release binary links the system's GUI libraries. Fail here, not at login.
"$bin" --help >/dev/null 2>&1 || {
  echo "flick: $bin doesn't run; missing libraries?" >&2
  if [ "$(uname -s)" = Linux ]; then linux_lib_hint; fi
  exit 1
}

if [ -n "${XDG_CONFIG_HOME:-}" ]; then
  config_dir="$XDG_CONFIG_HOME/flick"
else
  config_dir="$HOME/.config/flick"
fi
config_new=0
if [ -e "$config_dir" ] || [ -L "$config_dir" ]; then
  printf '%-8s %s (kept)\n' config "$config_dir"
else
  config_new=1
  mkdir -p "$(dirname "$config_dir")"
  cp -R "$config_src" "$config_dir"
  printf '%-8s %s\n' config "$config_dir"
fi

case "$(uname -s)" in
  Darwin)
    # Login items live in Flick.app and are registered through SMAppService.
    # `flick service on` also removes the ~/Library/LaunchAgents plists that
    # older installers wrote.
    if [ "$service" -eq 1 ] \
      || [ -f "$HOME/Library/LaunchAgents/com.flick.daemon.plist" ] \
      || "$bin" service status 2>/dev/null | grep -q '^service on$'; then
      "$bin" service on | sed 's/^service /service  /'
    fi
    ;;
  Linux)
    unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
    unit="$unit_dir/flick.service"
    if ! command -v systemctl >/dev/null 2>&1; then
      if [ "$service" -eq 1 ]; then
        echo "flick: systemctl not found; skipped login service" >&2
      fi
    elif [ "$service" -eq 1 ]; then
      mkdir -p "$unit_dir"
      cat > "$unit" <<EOF
[Unit]
Description=flick launcher
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=$bin daemon
Restart=on-failure
RestartSec=1
KillMode=process

[Install]
WantedBy=graphical-session.target
EOF
      systemctl --user daemon-reload
      systemctl --user enable flick.service
      if systemctl --user restart flick.service; then
        printf '%-8s %s\n' service flick.service
      else
        echo "flick: installed, but the service did not start" >&2
      fi
    elif [ -f "$unit" ]; then
      if systemctl --user restart flick.service; then
        printf '%-8s %s\n' service flick.service
      fi
    fi
    ;;
  *)
    if [ "$service" -eq 1 ]; then
      echo "flick: no login service for $(uname -s)" >&2
    fi
    ;;
esac

# The agent picker. Adds files; never edits a config you already have.
if [ "$agents" -eq 1 ]; then
  if [ ! -e "$config_dir/lua/agent.lua" ]; then
    mkdir -p "$config_dir/lua"
    cp "$config_src/lua/agent.lua" "$config_dir/lua/agent.lua"
    printf '%-8s %s\n' picker "$config_dir/lua/agent.lua"
  fi
  if ! grep -q 'require("agent")' "$config_dir/init.lua" 2>/dev/null; then
    if [ "$config_new" -eq 1 ]; then
      printf '\nrequire("agent").setup()\n' >> "$config_dir/init.lua"
    else
      printf '%-8s %s\n' todo "add require(\"agent\").setup() to $config_dir/init.lua"
    fi
  fi
  if command -v pi >/dev/null 2>&1 || [ -d "$HOME/.pi" ]; then
    "$bin" agent install pi >/dev/null
    printf '%-8s %s\n' "pi hook" "$HOME/.pi/agent/extensions/flick.ts"
  else
    printf '%-8s %s\n' "pi hook" "skipped (no pi). later: flick agent install pi"
  fi
  if "$bin" agent service local >/dev/null; then
    printf '%-8s %s\n' watcher "this machine's Rex server"
  else
    printf '%-8s %s\n' watcher "not started. from a Rex terminal: flick agent service local"
  fi
fi

# Keep an installed pi hook current.
if [ "$agents" -eq 0 ] && [ -f "$HOME/.pi/agent/extensions/flick.ts" ]; then
  "$bin" agent install pi >/dev/null && printf '%-8s %s\n' "pi hook" updated
fi

# macOS: keep an existing watcher running from the new Flick.app.
if [ "$agents" -eq 0 ] && [ "$(uname -s)" = Darwin ]; then
  if [ -s "$HOME/.cache/flick/agent-hosts" ] || ls "$HOME"/Library/LaunchAgents/com.flick.agent-watch.*.plist >/dev/null 2>&1; then
    "$bin" agent service --refresh >/dev/null && printf '%-8s %s\n' watcher restarted
  fi
fi

# The clipboard picker. Adds files; never edits a config you already have.
if [ "$clipboard" -eq 1 ]; then
  if [ ! -e "$config_dir/lua/clip.lua" ]; then
    mkdir -p "$config_dir/lua"
    cp "$config_src/lua/clip.lua" "$config_dir/lua/clip.lua"
    printf '%-8s %s\n' picker "$config_dir/lua/clip.lua"
  fi
  if ! grep -q 'require("clip")' "$config_dir/init.lua" 2>/dev/null; then
    if [ "$config_new" -eq 1 ]; then
      printf '\nrequire("clip").setup()\n' >> "$config_dir/init.lua"
    else
      printf '%-8s %s\n' todo "add require(\"clip\").setup() to $config_dir/init.lua"
    fi
  fi
  if [ "$(uname -s)" = Darwin ]; then
    "$bin" clip service on | sed 's/^clipboard /clip     /'
  else
    printf '%-8s %s\n' clip "reads Omarchy's history (~/.local/state/omarchy/clipboard-history.json)"
  fi
fi

# macOS: keep a running clipboard watcher on the new Flick.app.
if [ "$clipboard" -eq 0 ] && [ "$(uname -s)" = Darwin ]; then
  if "$bin" clip service status 2>/dev/null | grep -q '^clipboard on$'; then
    "$bin" clip service on >/dev/null && printf '%-8s %s\n' clip "watcher restarted"
  fi
fi

case ":${PATH:-}:" in
  *":$HOME/.local/bin:"*) ;;
  *) printf '%-8s add %s\n' PATH "$HOME/.local/bin" ;;
esac
