#!/bin/sh
# Fetch the pinned build dependencies:
#
#   pkg/          Blood's own `ui` package and what it needs, from the Blood
#                 release tag. They are workspace members (not downloaded
#                 packages) so patches/ can apply and so the Linux host can see
#                 wgpu headers outside /usr/local.
#   .deps/wgpu/   wgpu-native (Linux only; macOS draws with Metal).
#   .deps/clang   the compiler wrapper to use as BLOOD_CC (Linux only).
#
# Both directories are gitignored. Safe to run again: it only does what's missing.
set -eu
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
cd "$root"

BLOOD_TAG=v0.0.25
BLOOD_REV=427981f4d5a53da52eaa1f70b75170bd23c2de46
PKGS="abi color gpu motion ui"

stamp="$BLOOD_REV+$(cat patches/*.patch 2>/dev/null | cksum)"
if [ "$(cat pkg/.rev 2>/dev/null)" != "$stamp" ]; then
  rm -rf pkg .deps/blood
  mkdir -p .deps
  git -c advice.detachedHead=false clone -q --depth 1 --branch "$BLOOD_TAG" --filter=blob:none --sparse \
    https://github.com/anomalyco/blood .deps/blood
  case $(git -C .deps/blood rev-parse HEAD) in
    "$BLOOD_REV") ;;
    *) echo "deps: $BLOOD_TAG is not $BLOOD_REV any more; refusing" >&2; exit 1 ;;
  esac
  # shellcheck disable=SC2046
  git -C .deps/blood sparse-checkout set $(printf 'pkg/%s ' $PKGS)
  mkdir pkg
  for p in $PKGS; do cp -R ".deps/blood/pkg/$p" pkg/; done
  rm -rf .deps/blood
  # Their tests need packages flick doesn't use; the manifests want the files to exist.
  find pkg -name '*_tests.blood' -exec sh -c 'for f; do : > "$f"; done' _ {} +
  find pkg -name package.blood -exec sed -i.bak '/^ *test_deps:/d' {} +
  find pkg -name '*.bak' -delete
  for p in patches/*.patch; do
    [ -f "$p" ] && patch -s -p1 < "$p"
  done
  echo "$stamp" > pkg/.rev
fi

[ "$(uname -s)" = Linux ] || exit 0

WGPU_TAG=v29.0.1.1
case $(uname -m) in
  x86_64)  arch=x86_64;  sum=95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a ;;
  aarch64) arch=aarch64; sum=015fcdf1dbae82e614a783cc38017e5399ae0927a889fe9b69c9b664bc61b47a ;;
  *) echo "deps: no wgpu-native for $(uname -m)" >&2; exit 1 ;;
esac
if [ "$(cat .deps/wgpu/.tag 2>/dev/null)" != "$WGPU_TAG" ]; then
  rm -rf .deps/wgpu
  mkdir -p .deps/wgpu
  curl -fsSL -o .deps/wgpu.zip \
    "https://github.com/gfx-rs/wgpu-native/releases/download/$WGPU_TAG/wgpu-linux-$arch-release.zip"
  echo "$sum  .deps/wgpu.zip" | sha256sum -c - >/dev/null
  unzip -qo .deps/wgpu.zip -d .deps/wgpu
  rm .deps/wgpu.zip
  # Keep only the static library, so flick is one file.
  rm -f .deps/wgpu/lib/*.so
  echo "$WGPU_TAG" > .deps/wgpu/.tag
fi

cat > .deps/clang <<EOF
#!/bin/sh
exec clang -DUI_LINUX_HAS_WGPU=1 -I"$root/.deps/wgpu/include" -L"$root/.deps/wgpu/lib" "\$@"
EOF
chmod +x .deps/clang
