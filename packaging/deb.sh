#!/bin/sh
# Packs sparekit and its MCP server as a .deb.
#   packaging/deb.sh <folder with the two programs> <amd64|arm64> <folder to write into>
# The version is the one the program says. Nothing is run at install: two files in /usr/bin.
set -eu
from=$1 arch=$2 out=$3
here=$(cd "$(dirname "$0")/.." && pwd)
version=$("$from/sparekit" --version | cut -d' ' -f2)
pkg=$out/sparekit_${version}_$arch
rm -rf "$pkg"
mkdir -p "$pkg/DEBIAN" "$pkg/usr/bin" "$pkg/usr/share/doc/sparekit"
install -m 755 "$from/sparekit" "$from/sparekit-mcp" "$pkg/usr/bin/"
install -m 644 "$here/LICENSE" "$pkg/usr/share/doc/sparekit/copyright"
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: sparekit
Version: $version
Architecture: $arch
Maintainer: sparekit <support@bdtech.app>
Section: devel
Priority: optional
Homepage: https://github.com/yybd/sparekit
Recommends: git
Suggests: zenity
Description: Frees disk and memory on a developer's machine without losing work
 Finds worktrees, build folders, caches, models and forgotten processes that
 are safe to remove, says why each is, and asks before anything goes.
 Includes the MCP server for coding agents.
CONTROL
dpkg-deb --build --root-owner-group "$pkg" >/dev/null
rm -rf "$pkg"
echo "$pkg.deb"
