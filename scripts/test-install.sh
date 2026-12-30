#!/bin/bash
# On a CI Mac: install the build from run $FLICK_RUN beside the released Rust version, the way a person
# would, and check that neither gets in the other's way.
set -u
cd "$(dirname "$0")/.."
failed=0
is() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: expected '$3', got '$2'"; failed=1; fi; }
has() { case $2 in *"$3"*) echo "ok    $1" ;; *) echo "FAIL  $1: no '$3' in '$2'"; failed=1 ;; esac; }
wait_for() { for _ in $(seq 60); do [ "$("$@" list 2>/dev/null)" = web ] && break; sleep 0.25; done; "$@" list 2>&1; }
old=$HOME/.local/bin/flick new=$HOME/.local/bin/flick-blood

curl -fsSL https://github.com/aaronshahriari/flick/raw/master/install.sh | sh -s -- --service
is "the Rust version runs" "$(wait_for "$old")" web
before=$(shasum /Applications/Flick.app/Contents/MacOS/flick "$HOME/.config/flick/init.lua"; readlink "$old")

out=$(sh install.sh --service 2>&1) || failed=1
echo "$out" | sed 's/^/      /'
has "it warns about shared hotkeys" "$out" "flick quit"
has "it keeps the config" "$out" "yours, unchanged"
is "the Blood version runs from its login item" "$(wait_for "$new")" web
is "the Rust version still runs" "$("$old" list)" web
is "two daemons" "$(pgrep -x flick | wc -l | tr -d ' ') $(pgrep -x flick-blood | wc -l | tr -d ' ')" "1 1"
"$new" open web >/dev/null; sleep 1
has "opening one opens only that one" "$(tail -3 "$HOME/.cache/flick/flick-blood.log")" "first frame"
"$new" hide

pid=$(pgrep -x flick-blood)
sh install.sh >/dev/null 2>&1 || failed=1
is "an update starts it again" "$(wait_for "$new")" web
if [ "$(pgrep -x flick-blood)" != "$pid" ]; then echo "ok    on the new version"; else echo "FAIL  the old process is still there"; failed=1; fi

gh run download "$FLICK_RUN" --name Flick-Blood-arm64 --dir "$RUNNER_TEMP/dl"
sh install.sh --uninstall
is "uninstalled" "$(ls -d "/Applications/Flick Blood.app" "$new" 2>/dev/null; pgrep -x flick-blood)" ""
(cd "$RUNNER_TEMP/dl" && zip -q ../browser.zip *)
sh install.sh --from "$RUNNER_TEMP/browser.zip" >/dev/null || failed=1
open "/Applications/Flick Blood.app"
is "from a browser download, opened like any app" "$(wait_for "$new")" web
sed -i '' 's/^./x/' "$RUNNER_TEMP/dl/Flick-Blood-arm64.zip.sha256"; (cd "$RUNNER_TEMP/dl" && zip -q ../bad.zip *)
has "a damaged download is refused" "$(sh install.sh --from "$RUNNER_TEMP/bad.zip" 2>&1)" "damaged"
sh install.sh --uninstall

sudo chmod a-w,g-w /Applications && sudo chown root /Applications
sh install.sh --service >/dev/null || failed=1
is "without rights to /Applications it goes in ~/Applications" "$(ls -d "$HOME/Applications/Flick Blood.app"; wait_for "$new")" "$HOME/Applications/Flick Blood.app
web"
sh install.sh --uninstall
is "and is removed from there" "$(ls -d "$HOME/Applications/Flick Blood.app" 2>/dev/null)" ""

is "the Rust version is as it was" "$(shasum /Applications/Flick.app/Contents/MacOS/flick "$HOME/.config/flick/init.lua"; readlink "$old")" "$before"
is "and running" "$("$old" list)" web
exit $failed
