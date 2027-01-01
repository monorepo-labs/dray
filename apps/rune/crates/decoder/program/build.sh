#!/usr/bin/env bash
# The program that decodes, against the libraries `../libs` made.
#
#   build.sh <media-libs> <out-dir>
#
# Leaves <out-dir>/dray-media: for both chips on a Mac, where it looks for the
# libraries in ../Frameworks, as in the app, and then in lib beside it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
libs="$(cd "$1" && pwd)"
mkdir -p "$2"
flags=(-std=c11 -O2 -Wall -Wextra -Wno-unused-parameter -fstack-protector-strong -I"$libs/include" -L"$libs/lib")
with=(-lavformat -lavcodec -lswscale -lswresample -lavutil)
if [ "$(uname -s)" = Darwin ]; then
  export MACOSX_DEPLOYMENT_TARGET=11.0
  flags+=(-arch arm64 -arch x86_64 -Wl,-rpath,@executable_path/../Frameworks -Wl,-rpath,@executable_path/lib)
  with+=(-framework VideoToolbox -framework CoreMedia -framework CoreFoundation)
else
  flags+=(-D_GNU_SOURCE "-Wl,-rpath,\$ORIGIN/lib")
  with+=(-lpthread)
fi
cc "${flags[@]}" ${CFLAGS:-} -o "$2/dray-media" "$here/dray-media.c" "${with[@]}"
