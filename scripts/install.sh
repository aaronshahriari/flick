#!/bin/zsh
# Build flick in release mode, install it to ~/.local/bin, and (with --agent)
# register a login agent so the daemon is always running.
#
#   scripts/install.sh           build + install the binary
#   scripts/install.sh --agent   ...and install/restart the LaunchAgent
set -euo pipefail

repo="${0:A:h:h}"
bin="$HOME/.local/bin/flick"
label="com.aaron.flick"
plist="$HOME/Library/LaunchAgents/$label.plist"

cargo build --release --manifest-path "$repo/Cargo.toml"
mkdir -p "${bin:h}"
# Stop a running daemon first so the new binary is what comes back up.
"$bin" quit 2>/dev/null || true
cp "$repo/target/release/flick" "$bin"
print "installed $bin"

if [[ "${1:-}" != "--agent" ]]; then
  # Agent already set up: bring the daemon back on the new binary.
  if [[ -f "$plist" ]]; then
    launchctl kickstart -k "gui/$UID/$label" && print "restarted $label"
  fi
  exit 0
fi

cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>$label</string>
  <!-- flick launcher daemon (~/personal/projects/flick). Config lives in
       ~/.config/flick/init.lua; drive it with \`flick toggle <picker>\`. -->
  <key>ProgramArguments</key>
  <array>
    <string>$bin</string>
    <string>daemon</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <!-- Restart on crash, but not after \`flick quit\` (clean exit). -->
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>StandardOutPath</key>
  <string>/tmp/flick.out.log</string>
  <key>StandardErrorPath</key>
  <string>/tmp/flick.err.log</string>
</dict>
</plist>
PLIST

launchctl bootout "gui/$UID/$label" 2>/dev/null || true
launchctl bootstrap "gui/$UID" "$plist"
print "loaded $label"
