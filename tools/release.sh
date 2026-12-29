#!/bin/sh
set -e
cd "$(dirname "$0")/.."
OUT=target/publish
IN=target/installed
BUILT=target/public/release

export CARGO_TARGET_DIR=target/public
export CFLAGS="/d1trimfile:$(cygpath -w "$HOME")\\"
export RUSTFLAGS="--remap-path-prefix=$(cygpath -w "$HOME")=home --remap-path-prefix=$(cygpath -w "$PWD")=valoclip"

if [ "$1" = test ]; then
  exec cargo test --release --workspace
fi

rm -rf "$OUT" "$IN"
mkdir -p "$OUT" "$IN/app"
cargo build --release --locked --workspace
cp $BUILT/valoclip.exe vendor/mpv/libmpv-2.dll vendor/ffmpeg/ffmpeg.exe tools/licenses.txt "$IN/app/"
cp $BUILT/valoclip-setup.exe "$IN/Update.exe"
$BUILT/pack.exe "$IN" "$OUT"
cp $BUILT/valoclip-setup.exe "$OUT/ValoClip-Setup.exe"

if grep -a -q -i "users.$(basename "$HOME")" "$IN/app/valoclip.exe" "$IN/Update.exe"; then
  echo "the programs still have a personal path in them"
  exit 1
fi
