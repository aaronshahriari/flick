#!/bin/sh
# Install the Blood version of flick on a Mac, beside the Rust version and without touching it.
#
#   curl -fsSL https://github.com/aaronshahriari/flick/raw/blood/install.sh | sh
#   curl -fsSL https://github.com/aaronshahriari/flick/raw/blood/install.sh | sh -s -- --service
#
#   --service     start it now and at every login
#   --clipboard   record the clipboard from login on, for the clip picker
#   --from ZIP    use a downloaded Flick-Blood-arm64.zip instead of fetching the newest build
#   --uninstall   remove it. Your config stays.
#
# Installs "/Applications/Flick Blood.app" and ~/.local/bin/flick-blood. The two versions have their
# own app, command, login items, socket and log. They share ~/.config/flick and the clipboard history.
#
# Builds come from GitHub Actions, which only hands them to signed-in users: this needs `gh auth
# login`, or a build you downloaded in the browser (--from).
set -eu

repo=aaronshahriari/flick
team=DLL8574CCP
app="/Applications/Flick Blood.app"
exe="$app/Contents/MacOS/flick-blood"
link="$HOME/.local/bin/flick-blood"
service=0 clipboard=0 uninstall=0 from=

die() { echo "flick-blood: $*" >&2; exit 1; }
say() { printf '%-10s %s\n' "$1" "$2"; }

while [ $# -gt 0 ]; do
  case $1 in
    --service) service=1 ;;
    --clipboard) clipboard=1 ;;
    --uninstall) uninstall=1 ;;
    --from) [ $# -gt 1 ] || die "--from needs a zip file"; from=$2; shift ;;
    *) die "unknown option $1" ;;
  esac
  shift
done

[ "$(uname -s)" = Darwin ] || die "this installs the Mac app. On Linux, build it: scripts/deps.sh, then blood build flick.main"
[ "$(uname -m)" = arm64 ] || die "needs a Mac with Apple Silicon"
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 15 ] || die "needs macOS 15 or later"

is_on() { "$exe" "$@" status 2>/dev/null | grep -q ' on$'; }

if [ "$uninstall" -eq 1 ]; then
  if [ -x "$exe" ]; then
    "$exe" service off >/dev/null 2>&1 || true
    "$exe" clip service off >/dev/null 2>&1 || true
    "$exe" quit >/dev/null 2>&1 || true
  fi
  rm -rf "$app"
  rm -f "$link"
  say removed "$app"
  exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

if [ -n "$from" ]; then
  [ -f "$from" ] || die "no file $from"
  ditto -x -k "$from" "$tmp"
else
  command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 ||
    die "sign in with \`gh auth login\` first, or download Flick-Blood-arm64 from the newest green run at
  https://github.com/$repo/actions/workflows/macos.yml?query=branch%3Ablood+is%3Asuccess
  and pass it with --from"
  run=${FLICK_RUN:-$(gh run list --repo "$repo" --workflow macos.yml --branch blood --status success --limit 1 --json databaseId --jq '.[0].databaseId')}
  [ -n "$run" ] || die "there's no finished build"
  gh run download "$run" --repo "$repo" --name Flick-Blood-arm64 --dir "$tmp" || die "can't download the build from run $run"
  say build "https://github.com/$repo/actions/runs/$run"
fi
# What the browser downloads is a zip with the app's zip and its checksum in it.
if [ -f "$tmp/Flick-Blood-arm64.zip" ]; then
  (cd "$tmp" && shasum -a 256 -c Flick-Blood-arm64.zip.sha256 >/dev/null) || die "the download is damaged"
  ditto -x -k "$tmp/Flick-Blood-arm64.zip" "$tmp"
fi
new="$tmp/Flick Blood.app"
[ -d "$new" ] || die "that isn't a Flick Blood download"
codesign --verify --strict -R="anchor apple generic and certificate leaf[subject.OU] = \"$team\"" "$new" 2>/dev/null ||
  die "the app isn't signed by its developer; not installing it"
spctl --assess --type execute "$new" 2>/dev/null || die "macOS doesn't accept the app's notarization; not installing it"

# Restart what was running, on the new version.
was_running=0
if [ -x "$exe" ]; then
  if is_on service; then service=1; fi
  if is_on clip service; then clipboard=1; fi
  if "$exe" list >/dev/null 2>&1; then was_running=1; fi
  "$exe" quit >/dev/null 2>&1 || true
fi
rm -rf "$app.new"
ditto "$new" "$app.new"
rm -rf "$app"
mv "$app.new" "$app"
mkdir -p "$(dirname "$link")"
ln -sfn "$exe" "$link"
say app "$app"
say command "$link"

config="${XDG_CONFIG_HOME:-$HOME/.config}/flick"
if [ -e "$config/init.lua" ]; then
  say config "$config (yours, unchanged)"
else
  mkdir -p "$config"
  cp -R "$app/Contents/Resources/config/." "$config/"
  say config "$config (new)"
fi

if [ "$service" -eq 1 ]; then say login "$("$exe" service on 2>&1)"; elif [ "$was_running" -eq 1 ]; then open "$app"; fi
if [ "$clipboard" -eq 1 ]; then say login "$("$exe" clip service on 2>&1)"; fi

if pgrep -x flick >/dev/null; then
  echo
  echo "The Rust version is running too. Both use the hotkeys in your config, so one key opens both."
  echo "Stop it with: flick quit"
fi
if [ "$service" -eq 0 ] && [ "$was_running" -eq 0 ]; then
  echo
  echo "Start it: open \"$app\""
  echo "Or now and at every login: \"$link\" service on"
fi
