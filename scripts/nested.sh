#!/bin/sh
# An isolated headless sway for UI tests. It never touches the real session.
#
#   scripts/nested.sh start   print the WAYLAND_DISPLAY to use
#   scripts/nested.sh stop    stop the one started from this checkout
set -eu
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
dir=$root/build/nested
mkdir -p "$dir"
case ${1:-} in
start)
  cat > "$dir/config" <<EOF
output HEADLESS-1 resolution 1600x1000
xwayland disable
default_border none
exec echo \$WAYLAND_DISPLAY > $dir/display
EOF
  rm -f "$dir/display"
  env -u DISPLAY -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 \
    setsid sway --unsupported-gpu -c "$dir/config" > "$dir/log" 2>&1 &
  echo $! > "$dir/pid"
  for _ in $(seq 50); do [ -s "$dir/display" ] && break; sleep 0.1; done
  cat "$dir/display" ;;
stop) kill "$(cat "$dir/pid")"; rm "$dir/pid" ;;
*) sed -n '2,6p' "$0"; exit 1 ;;
esac
