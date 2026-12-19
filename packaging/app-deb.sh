#!/bin/sh
# Packs the desktop app as a .deb, beside the package of the two programs it runs with.
#   packaging/app-deb.sh <the built sparekit-app> <amd64|arm64> <folder to write into>
# The app is a window on the page the `sparekit` package serves, a tray icon and the scans
# on a timer; it finds `sparekit-mcp` next to itself, in /usr/bin.
set -eu
app=$1 arch=$2 out=$3
here=$(cd "$(dirname "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)
pkg=$out/sparekit-app_${version}_$arch
rm -rf "$pkg"
mkdir -p "$pkg/DEBIAN" "$pkg/usr/bin" "$pkg/usr/share/applications" "$pkg/usr/share/pixmaps" "$pkg/usr/share/doc/sparekit-app"
install -m 755 "$app" "$pkg/usr/bin/sparekit-app"
install -m 644 "$here/packaging/sparekit.desktop" "$pkg/usr/share/applications/sparekit.desktop"
install -m 644 "$here/crates/sparekit-app/icons/icon.png" "$pkg/usr/share/pixmaps/sparekit.png"
install -m 644 "$here/LICENSE" "$pkg/usr/share/doc/sparekit-app/copyright"
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: sparekit-app
Version: $version
Architecture: $arch
Maintainer: sparekit <support@bdtech.app>
Section: devel
Priority: optional
Homepage: https://github.com/yybd/sparekit
Depends: sparekit (= $version), libwebkit2gtk-4.1-0, libgtk-3-0, libayatana-appindicator3-1, zenity
Recommends: xdg-utils, wl-clipboard | xclip
Description: The sparekit desktop app
 The live page in a window, the scans on a timer, and a tray icon with the
 total that is safe to remove. Asks in a dialog before anything goes.
CONTROL
dpkg-deb --build --root-owner-group "$pkg" >/dev/null
rm -rf "$pkg"
echo "$pkg.deb"
