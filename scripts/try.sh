#!/bin/sh
# Run flick-blood in the isolated sway of scripts/nested.sh, with its own HOME.
#
#   scripts/try.sh HOME_DIR ARGS...      e.g. scripts/try.sh /tmp/fl daemon
set -eu
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
home=$1; shift
exec env -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u XDG_CONFIG_HOME -u XDG_STATE_HOME -u FLICK_CONFIG \
  WAYLAND_DISPLAY="$(cat "$root/build/nested/display")" HOME="$home" "$root/build/flick-blood" "$@"
