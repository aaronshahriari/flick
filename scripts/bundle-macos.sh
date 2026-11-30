#!/bin/sh
# Wrap a flick binary in Flick.app.
#
#   scripts/bundle-macos.sh BINARY OUT_DIR [VERSION]
#
# Writes OUT_DIR/Flick.app with the binary, icon, default config
# (Contents/Resources/config) and the login-item plists that `flick service`,
# `flick agent service` and `flick clip service` register. Signing is the caller's job.
set -eu
bin=$1
out=$2
version=${3:-0.0.0}
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)

app="$out/Flick.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Library/LaunchAgents"
sed "s/@VERSION@/$version/g" "$root/macos/Info.plist" > "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"
cp "$bin" "$app/Contents/MacOS/flick"
chmod +x "$app/Contents/MacOS/flick"
cp "$root/assets/Flick.icns" "$app/Contents/Resources/Flick.icns"
cp -R "$root/config" "$app/Contents/Resources/config"
cp "$root/macos/com.aaronshahriari.flick.plist" \
   "$root/macos/com.aaronshahriari.flick.agent-watch.plist" \
   "$root/macos/com.aaronshahriari.flick.clip-watch.plist" \
   "$app/Contents/Library/LaunchAgents/"
echo "$app"
