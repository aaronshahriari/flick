#!/bin/sh
# Local entry. The curl-able installer is ../install.sh.
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
exec "$root/install.sh" "$@"
