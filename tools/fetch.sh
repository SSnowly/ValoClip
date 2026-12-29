#!/bin/sh
set -e
cd "$(dirname "$0")/.."
MIRROR=https://github.com/SSnowly/ValoClip/releases/latest/download

FFMPEG=vendor/ffmpeg/ffmpeg.exe
FFMPEG_SHA=04e1307997530f9cf2fe35cba2ca7e8875ca91da02f89d6c7243df819c94ad00
FFMPEG_URL=https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-win32-x64.gz

MPV=vendor/mpv/libmpv-2.dll
MPV_SHA=0cdea144d82472c0fa7b74e6184d30cbea123d2bcad9f4f8dec9bded4fccb62a
MPV_URL=https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/mpv-dev-x86_64-20261210-git-afd386480c.7z

good() { [ -f "$1" ] && echo "$2 *$1" | sha256sum -c --quiet 2>/dev/null; }
get() { curl -fsSL --retry 3 -o "$1" "$2"; }

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
mkdir -p vendor/ffmpeg vendor/mpv

if ! good $FFMPEG $FFMPEG_SHA; then
  get "$TMP/ffmpeg.gz" $FFMPEG_URL || get "$TMP/ffmpeg.gz" $MIRROR/ffmpeg.exe.gz
  gzip -dc "$TMP/ffmpeg.gz" > $FFMPEG
  good $FFMPEG $FFMPEG_SHA || { rm $FFMPEG; echo "ffmpeg isn't the expected file"; exit 1; }
fi

if ! good $MPV $MPV_SHA; then
  if get "$TMP/mpv.7z" $MPV_URL; then
    if command -v 7z >/dev/null; then 7z e -y -o"$TMP" "$TMP/mpv.7z" libmpv-2.dll >/dev/null
    else (cd "$TMP" && /c/Windows/System32/tar.exe -xf mpv.7z libmpv-2.dll); fi
    mv "$TMP/libmpv-2.dll" $MPV
  else
    get "$TMP/mpv.gz" $MIRROR/libmpv-2.dll.gz
    gzip -dc "$TMP/mpv.gz" > $MPV
  fi
  good $MPV $MPV_SHA || { rm $MPV; echo "libmpv isn't the expected file"; exit 1; }
fi
echo "ffmpeg and libmpv are ready"
