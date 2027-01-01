#!/usr/bin/env bash
# FFmpeg, cut down to the readers and decoders a Mac lacks, with dav1d in it for
# AV1. README.md says what is in it and how a release gets it.
#
#   build.sh <out-dir>
#
# Leaves <out-dir>/media-libs and its archive. On a Mac the libraries are for
# both chips. On Linux they are for this machine, for working on the program.
# Wants meson, ninja, nasm and pkg-config. SOURCES_DIR, where set, holds the
# archives already fetched.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ -n "${1:-}" ] || { echo "usage: $0 <out-dir>" >&2; exit 1; }
mkdir -p "$1"
out="$(cd "$1" && pwd)"
work="$out/work"
rm -rf "$work" "$out/media-libs"
mkdir -p "$work/from" "$out/media-libs"/{lib,licences}
mac=$([ "$(uname -s)" = Darwin ] && echo 1 || true)
jobs="${JOBS:-$(getconf _NPROCESSORS_ONLN)}"
export MACOSX_DEPLOYMENT_TARGET=11.0

sum() { if [ -n "$mac" ]; then shasum -a 256 "$1"; else sha256sum "$1"; fi | cut -d' ' -f1; }
while read -r name want url; do
  case "$name" in "#"* | "") continue ;; esac
  if [ -n "${SOURCES_DIR:-}" ]; then
    cp "$SOURCES_DIR/$name" "$work/from/$name"
  else
    curl -fsSL --retry 3 -o "$work/from/$name" "$url"
  fi
  got="$(sum "$work/from/$name")"
  [ "$got" = "$want" ] || { echo "$name is not the file SOURCES names: $got" >&2; exit 1; }
  tar -xf "$work/from/$name" -C "$work"
done < "$here/SOURCES"
ffmpeg="$(cd "$work"/ffmpeg-*/ && pwd)"
dav1d="$(cd "$work"/dav1d-*/ && pwd)"

# No GPL and nothing nonfree: `configure` leaves both out unless asked, and
# `--disable-autodetect` links no library that happens to be on the machine.
flags=(
  --disable-everything --disable-autodetect --disable-programs --disable-doc
  --disable-avdevice --disable-avfilter --disable-network --disable-debug
  --disable-static --enable-shared --enable-small --enable-pthreads
  --enable-libdav1d
  --enable-demuxer=matroska,avi,mov
  --enable-parser=h264,hevc,vp8,vp9,av1,mpeg4video,mjpeg,aac,mpegaudio,opus,vorbis,flac
  --enable-decoder=h264,hevc,vp8,vp9,libdav1d,mpeg4,msmpeg4v3,mjpeg
  --enable-decoder=aac,mp3float,opus,vorbis,flac,pcm_s16le,pcm_s24le,pcm_f32le,pcm_u8
)
[ -z "$mac" ] || flags+=(
  --enable-videotoolbox --enable-decoder=av1 --install-name-dir=@rpath
  --enable-hwaccel=h264_videotoolbox,hevc_videotoolbox,vp9_videotoolbox,av1_videotoolbox
)

one() { # <arch>, empty for this machine's
  local arch="$1" into="$work/into-${1:-here}"
  local meson=(--buildtype release --default-library static -Denable_tools=false -Denable_tests=false)
  local for_arch=()
  if [ -n "$arch" ]; then
    cat > "$work/$arch.ini" <<EOF
[binaries]
c = ['clang', '-arch', '$arch']
ar = 'ar'
strip = 'strip'
[host_machine]
system = 'darwin'
cpu_family = '$([ "$arch" = arm64 ] && echo aarch64 || echo x86_64)'
cpu = '$arch'
endian = 'little'
EOF
    meson+=(--cross-file "$work/$arch.ini")
    for_arch=(--arch="$arch" --target-os=darwin --enable-cross-compile --cc="clang -arch $arch")
  fi
  meson setup "$work/dav1d-$arch" "$dav1d" --prefix "$into" --libdir lib "${meson[@]}"
  ninja -C "$work/dav1d-$arch" -j "$jobs" install
  mkdir -p "$work/ffmpeg-$arch"
  (
    cd "$work/ffmpeg-$arch"
    PKG_CONFIG_LIBDIR="$into/lib/pkgconfig" "$ffmpeg/configure" --prefix="$into" --pkg-config=pkg-config \
      --pkg-config-flags=--static "${flags[@]}" ${for_arch[@]+"${for_arch[@]}"} || { tail -40 ffbuild/config.log; exit 1; }
    grep -q '^#define CONFIG_GPL 0' config.h && grep -q '^#define CONFIG_NONFREE 0' config.h
    grep -q '^#define FFMPEG_LICENSE "LGPL version 2.1 or later"' config.h
    make -s -j "$jobs"
    make -s install
  )
}

names=(avcodec avformat avutil swresample swscale)
if [ -n "$mac" ]; then
  for arch in arm64 x86_64; do one "$arch"; done
  for name in "${names[@]}"; do
    # Under the name the others ask for it by, which holds its major version.
    file="$(basename "$(otool -D "$work/into-arm64/lib/lib$name.dylib" | tail -1)")"
    lipo -create -output "$out/media-libs/lib/$file" "$work"/into-{arm64,x86_64}/lib/"$file"
    strip -x "$out/media-libs/lib/$file"
    ln -s "$file" "$out/media-libs/lib/lib$name.dylib"
    codesign --force -s - "$out/media-libs/lib/$file"
  done
  cp -R "$work/into-arm64/include" "$out/media-libs/"
else
  one ""
  for name in "${names[@]}"; do
    file="$(objdump -p "$work/into-here/lib/lib$name.so" | sed -n 's/ *SONAME *//p')"
    cp -L "$work/into-here/lib/$file" "$out/media-libs/lib/$file"
    strip --strip-unneeded "$out/media-libs/lib/$file"
    ln -s "$file" "$out/media-libs/lib/lib$name.so"
  done
  cp -R "$work/into-here/include" "$out/media-libs/"
fi
rm -rf "$out/media-libs/include/dav1d"
cp "$ffmpeg/COPYING.LGPLv2.1" "$out/media-libs/licences/FFmpeg.txt"
cp "$dav1d/COPYING" "$out/media-libs/licences/dav1d.txt"
{
  grep -v '^#' "$here/SOURCES"
  printf 'configure'
  printf ' %s' "${flags[@]}"
  echo
} > "$out/media-libs/BUILD.txt"

# The sources go out beside the libraries, as the LGPL asks.
cp "$work"/from/* "$out/"
tar -C "$out" -cJf "$out/media-libs.tar.xz" media-libs
ls -l "$out/media-libs/lib" "$out/media-libs.tar.xz"
sum "$out/media-libs.tar.xz"
