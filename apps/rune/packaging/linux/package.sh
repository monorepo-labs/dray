#!/usr/bin/env bash
# Packs what compile.sh built into the two files Dray ships on Linux, named as
# today's are: Dray_<version>_<arch>.deb and .AppImage.
#
#   package.sh <bin> <out>
#
# <bin> holds dray-app, dray-cli, dray-island and LICENCES.txt. The arch is
# read off the app. Needs dpkg-deb, mksquashfs, patchelf, curl.
set -euo pipefail
. "$(dirname "$0")/../env.sh"
bin=$(cd "$1" && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)

# Debian's name for the arch and the AppImage's own, which today's files use.
case "$(readelf -h "$bin/dray-app" | sed -n 's/.*Machine: *//p')" in
  *X86-64*) deb=amd64 image=amd64 machine=x86_64 lib=x86_64-linux-gnu
    runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  *AArch64*) deb=arm64 image=aarch64 machine=aarch64 lib=aarch64-linux-gnu
    runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "no Linux package for $bin/dray-app" >&2; exit 1 ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# What both hold, laid out as under /. The three binaries sit together: the app
# starts Dray Island and installs its CLI from beside itself.
root=$work/root
install -Dm755 -t "$root/usr/bin" "$bin/dray-app" "$bin/dray-cli" "$bin/dray-island"
install -Dm644 "$here/linux/Dray.desktop" "$root/usr/share/applications/$NAME.desktop"
icons=$root/usr/share/icons/hicolor
install -Dm644 "$tauri/icons/32x32.png" "$icons/32x32/apps/dray-app.png"
install -Dm644 "$tauri/icons/128x128.png" "$icons/128x128/apps/dray-app.png"
install -Dm644 "$tauri/icons/128x128@2x.png" "$icons/256x256@2/apps/dray-app.png"
install -Dm644 "$bin/LICENCES.txt" "$root/usr/share/doc/dray/copyright"
# `install` stamps them now. The app and its server tell each other's build by
# their binary's time, so it is the build's.
touch -r "$bin/dray-app" "$root/usr/bin/dray-app"

# --- the .deb: the shipped package's name, so apt replaces it ----------------
pkg=$work/deb
cp -a "$root" "$pkg"
mkdir "$pkg/DEBIAN"
# What the app opens itself first, then what the browser's engine needs once it
# is fetched, which no package brings in. GStreamer plays videos. The last line
# is the stable app's: a reader who leaves Beta gets it by `dpkg -i`, which
# fetches nothing, so what it needs must still be there.
depends="libc6 (>= 2.35), ca-certificates, fontconfig, libasound2t64 | libasound2,
 libfreetype6, libvulkan1, libwayland-client0, libx11-6, libxkbcommon0, libxkbcommon-x11-0,
 gstreamer1.0-plugins-base, gstreamer1.0-plugins-good,
 libnspr4, libnss3, libatk1.0-0t64 | libatk1.0-0, libatk-bridge2.0-0t64 | libatk-bridge2.0-0,
 libatspi2.0-0t64 | libatspi2.0-0, libcairo2, libcups2t64 | libcups2, libgbm1,
 libpango-1.0-0, libxcomposite1, libxdamage1, libxfixes3, libxrandr2,
 libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0"
cat > "$pkg/DEBIAN/control" <<EOF
Package: dray
Version: $VERSION
Architecture: $deb
Installed-Size: $(du -sk --exclude=DEBIAN "$pkg" | cut -f1)
Maintainer: Dray
Section: devel
Priority: optional
Homepage: https://www.drayhq.com
Depends: $depends
Description: $SUMMARY
EOF
# The browser's sandbox on Ubuntu 24.04, for the .deb alone: an AppImage may not
# write in /etc.
install -Dm644 "$here/linux/deb/apparmor-profile" "$pkg/usr/share/dray/apparmor-profile"
install -m755 "$here/linux/deb/postinst" "$here/linux/deb/postrm" "$pkg/DEBIAN/"
install -m644 "$here/linux/deb/triggers" "$pkg/DEBIAN/"
sed -i "s/@VERSION@/$VERSION/" "$pkg/DEBIAN/postrm"
(cd "$pkg" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
dpkg-deb --root-owner-group -Zxz --build "$pkg" "$out/${NAME}_${VERSION}_$deb.deb"

# --- the AppImage ------------------------------------------------------------
dir=$work/AppDir
cp -a "$root" "$dir"
# A link, so nothing is added to the environment that the server and every
# agent would then inherit.
ln -s usr/bin/dray-app "$dir/AppRun"
ln -s "usr/share/applications/$NAME.desktop" "$dir/$NAME.desktop"
cp "$tauri/icons/128x128@2x.png" "$dir/dray-app.png"
ln -s dray-app.png "$dir/.DirIcon"
notices=$dir/usr/share/doc/dray/copyright
rule=$(printf '=%.0s' $(seq 80))
{ printf '\n%s\nThe AppImage runtime\n%s\n\n' "$rule" "$rule"; cat "$here/linux/runtime-LICENSE"; } >> "$notices"
# The keyboard libraries, which a minimal desktop may lack. The rest of what it
# opens is on the AppImage project's list of what every desktop has, and must
# match its drivers.
for so in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
  found=$(find "/usr/lib/$lib" "/lib/$lib" -name "$so" 2>/dev/null | head -1)
  [ -n "$found" ] || { echo "$so for $machine is not on this machine" >&2; exit 1; }
  found=$(readlink -f "$found")
  install -Dm644 "$found" "$dir/usr/lib/$so"
  patchelf --set-rpath '$ORIGIN' "$dir/usr/lib/$so"
  printf '\n%s\n%s\n%s\n\n' "$rule" "$so" "$rule" >> "$notices"
  cat "/usr/share/doc/$(dpkg -S "$found" | cut -d: -f1)/copyright" >> "$notices"
done
for exe in dray-app dray-island; do
  patchelf --set-rpath '$ORIGIN/../lib' "$dir/usr/bin/$exe"
done
touch -r "$bin/dray-app" "$dir/usr/bin/dray-app"

# The static runtime, so the file opens where no libfuse2 is installed.
runtime=${APPIMAGE_RUNTIME:-$out/runtime-$machine}
[ -f "$runtime" ] || curl -fsSL -o "$runtime" \
  "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$machine"
echo "$runtime_sha  $runtime" | sha256sum -c --quiet -
mksquashfs "$dir" "$work/app.squashfs" -root-owned -noappend -comp zstd -Xcompression-level 19 -quiet -no-progress
cat "$runtime" "$work/app.squashfs" > "$out/${NAME}_${VERSION}_$image.AppImage"
chmod 755 "$out/${NAME}_${VERSION}_$image.AppImage"

ls -l "$out"/*.deb "$out"/*.AppImage
