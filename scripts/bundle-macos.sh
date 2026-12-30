#!/bin/sh
# Wrap a flick-blood binary in "Flick Blood.app".
#
#   scripts/bundle-macos.sh BINARY OUT_DIR [VERSION]
#
# Writes "OUT_DIR/Flick Blood.app" with the binary, icon, default config
# (Contents/Resources/config) and the login-item plists that `flick-blood
# service`, `... agent service` and `... clip service` register. Signing is the caller's job.
set -eu
bin=$1
out=$2
version=${3:-0.0.0}
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)

app="$out/Flick Blood.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Library/LaunchAgents"
sed "s/@VERSION@/$version/g" "$root/macos/Info.plist" > "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"
cp "$bin" "$app/Contents/MacOS/flick-blood"
chmod +x "$app/Contents/MacOS/flick-blood"
cp "$root/assets/Flick.icns" "$app/Contents/Resources/Flick.icns"
cp -R "$root/config" "$app/Contents/Resources/config"
cp "$root"/macos/com.aaronshahriari.flick-blood*.plist "$app/Contents/Library/LaunchAgents/"
echo "$app"
