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

"$flick" open demo; sleep 0.4
osascript -e 'tell application "Finder" to activate' >/dev/null; sleep 0.8; picture 7-other-app

"$flick" clip watch 2>/dev/null &
watcher=$!
sleep 1; printf 'copied text' | pbcopy; sleep 1.2
has "the clipboard is recorded" "$(cat "$("$flick" clip path)")" '"text":"copied text"'
printf 'something else' | pbcopy; sleep 1.2
"$flick" clip copy 1; is "an entry goes back on the clipboard" "$(pbpaste)" "copied text"
kill $watcher

for s in service "clip service"; do echo "      $s status: $("$flick" $s status 2>&1)"; done
ln -s "$flick" "$HOME/.local/bin/flick-blood"
is "through a symlink" "$("$HOME/.local/bin/flick-blood" list)" "demo chat"
"$flick" hide; sleep 1
a=$(ps -o time= -p $daemon); sleep 10; is "no CPU while hidden (10 s)" "$(ps -o time= -p $daemon)" "$a"
ps -o rss= -p $daemon | awk '{print "      memory: " int($1/1024) " MB resident"}'
footprint $daemon 2>/dev/null | grep -i 'phys_footprint:' | head -1
"$flick" quit; sleep 0.5
if kill -0 $daemon 2>/dev/null; then echo "FAIL  quit"; failed=1; kill $daemon; else echo "ok    quit"; fi
echo "--- log"; cat "$log"
exit $failed
