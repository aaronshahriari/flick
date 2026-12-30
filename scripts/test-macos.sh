#!/bin/bash
# Use the app on a Mac the way a person would, with its own HOME, and take pictures.
#
#   scripts/test-macos.sh "Flick Blood.app" PICTURES_DIR
#
# Types and clicks for real, so it's for a CI machine, and the terminal needs Accessibility.
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
flick="$1/Contents/MacOS/flick-blood"
pics=$2
mkdir -p "$pics"
real_home=$HOME
HOME=$(mktemp -d)
export HOME
unset XDG_CONFIG_HOME XDG_STATE_HOME FLICK_CONFIG
mkdir -p "$HOME/.config" "$HOME/.local/bin"
cp -R "$root/scripts/demo" "$HOME/.config/flick"
log="$HOME/.cache/flick/flick-blood.log"
failed=0

is() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: expected '$3', got '$2'"; failed=1; fi; }
has() { case $2 in *"$3"*) echo "ok    $1" ;; *) echo "FAIL  $1: no '$3' in '$2'"; failed=1 ;; esac; }
keys() { osascript -e "tell application \"System Events\" to $1" || { echo "FAIL  can't press keys: $1"; failed=1; }; sleep 0.4; }
picture() { screencapture -x "$pics/$1.png" || echo "no picture $1"; }
frames() { grep -c 'first frame' "$log"; }
click() { "$HOME/click" "$1" "$2"; sleep 0.5; }

cat > "$HOME/click.swift" <<'S'
import CoreGraphics
import Foundation
let at = CGPoint(x: Double(CommandLine.arguments[1])!, y: Double(CommandLine.arguments[2])!)
for (type, wait) in [(CGEventType.mouseMoved, 50000), (.leftMouseDown, 50000), (.leftMouseUp, 50000)] as [(CGEventType, UInt32)] {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: at, mouseButton: .left)!.post(tap: .cghidEventTap)
    usleep(wait)
}
S
swiftc -o "$HOME/click" "$HOME/click.swift" || failed=1
# Stripes, so what's see-through, blurred or left over at the corners shows.
python3 - "$HOME/stripes.png" <<'P'
import struct, sys, zlib
w, h = 1024, 768
row = lambda y: b"\0" + b"".join(b"\xff\x50\x20" if (x + y) // 32 % 2 else b"\xff\xff\xff" for x in range(w))
part = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    + part(b"IDAT", zlib.compress(b"".join(row(y) for y in range(h)))) + part(b"IEND", b""))
P
osascript -e "tell application \"System Events\" to set picture of every desktop to \"$HOME/stripes.png\"" || true

"$flick" daemon 2>"$pics/stderr.txt" &
daemon=$!
for _ in $(seq 50); do [ "$("$flick" list 2>/dev/null)" = "demo chat" ] && break; sleep 0.1; done
is "the config loads" "$("$flick" list)" "demo chat"

"$flick" open demo; sleep 1; picture 1-open
keys 'keystroke "lua ref"'; picture 2-search
keys 'key code 125'; keys 'key code 126'; keys 'keystroke "o" using control down'; picture 3-error
keys 'key code 36'
is "Enter runs the action" "$(cat "$HOME/chosen" 2>/dev/null)" "Lua 5.4 reference manual"
sleep 0.3; picture 4-closed

n=$(frames)
keys 'keystroke "g" using {command down, control down, option down}'; sleep 0.4; picture 5-hotkey
is "the global hotkey opens it" "$(frames)" "$((n + 1))"
keys 'key code 53'

printf 'pasted é\nsecond line' | pbcopy
"$flick" open chat; sleep 0.6
keys 'keystroke "hello "'; keys 'keystroke "v" using command down'; keys 'keystroke "o" using option down'; picture 6-chat
keys 'key code 36'
is "compose, paste and Option characters" "$(cat "$HOME/sent" 2>/dev/null)" "hello pasted é
second lineø"

"$flick" open demo; sleep 0.6
click 300 259
is "a click on a row opens it" "$(cat "$HOME/chosen")" "Hyprland wiki"
"$flick" open demo; sleep 0.6; click 512 660; picture 7-clicked-outside
n=$(frames); "$flick" toggle demo; sleep 0.6
is "a click outside closes it" "$(frames)" "$((n + 1))"
"$flick" hide

"$flick" clip watch 2>/dev/null &
watcher=$!
sleep 1; printf 'copied text' | pbcopy; sleep 1.2
has "the clipboard is recorded" "$(cat "$("$flick" clip path)")" '"text":"copied text"'
printf 'something else' | pbcopy; sleep 1.2
"$flick" clip copy 1; is "an entry goes back on the clipboard" "$(pbpaste)" "copied text"
kill $watcher

ln -s "$flick" "$HOME/.local/bin/flick-blood"
is "through a symlink" "$("$HOME/.local/bin/flick-blood" list)" "demo chat"
"$flick" hide; sleep 1
cpu() { ps -o time= -p $daemon | awk -F: '{print $1 * 60 + $2}'; }
a=$(cpu); sleep 10; used=$(echo "$(cpu) - $a" | bc)
# Looking at the config folder twice a second takes a little.
is "hardly any CPU while hidden ($used s in 10 s)" "$(echo "$used <= 0.05" | bc)" 1
ps -o rss= -p $daemon | awk '{print "      memory: " int($1/1024) " MB resident"}'
footprint $daemon 2>/dev/null | grep -i 'phys_footprint:' | head -1
"$flick" quit; sleep 0.5
if kill -0 $daemon 2>/dev/null; then echo "FAIL  quit"; failed=1; kill $daemon; else echo "ok    quit"; fi

# Login items only work for an app in /Applications, under the real HOME.
installed="/Applications/$(basename "$1")"
rm -rf "$installed"; cp -R "$1" "$installed"
item() { HOME=$real_home "$installed/Contents/MacOS/flick-blood" "$@" 2>&1; }
is "the login item starts off" "$(item service status)" "service off"
is "it can be turned on" "$(item service on)" "service on"
sleep 3; has "it started the daemon, which says there's no config" "$(item open web)" "config error: can't read"
is "it can be turned off" "$(item service off)" "service off"
is "so can the clipboard's" "$(item clip service on; item clip service off)" "clipboard on
clipboard off"
item quit; rm -rf "$installed"
echo "--- log"; cat "$log"
exit $failed
