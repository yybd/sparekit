#!/bin/sh
# Installs sparekit and its MCP server on Linux, from a version's release on GitHub.
#
#   curl -fsSL https://raw.githubusercontent.com/yybd/sparekit/main/install.sh | sh
#
# Into ~/.local/bin, with no sudo. SPAREKIT_BIN names another folder; SPAREKIT_VERSION a
# version other than the latest, as `v0.1.0`. The file is checked against its sha256 first.
set -eu

case "$(uname -s)" in
  Linux) ;;
  *) echo "sparekit: this script installs the Linux files. On macOS, see the README." >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=aarch64 ;;
  *) echo "sparekit: there is no file for $(uname -m)." >&2; exit 1 ;;
esac

releases=https://github.com/yybd/sparekit/releases
version=${SPAREKIT_VERSION:-latest}
if [ "$version" = latest ]; then from=$releases/latest/download; else from=$releases/download/$version; fi
name=sparekit-linux-$arch
bin=${SPAREKIT_BIN:-$HOME/.local/bin}

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cd "$dir"
curl -fsSL -O "$from/$name.tar.gz" -O "$from/$name.tar.gz.sha256" || {
  echo "sparekit: couldn't download $name.tar.gz from $from" >&2
  exit 1
}
sha256sum -c "$name.tar.gz.sha256" >/dev/null
tar -xzf "$name.tar.gz"
mkdir -p "$bin"
install -m 755 "$name/sparekit" "$name/sparekit-mcp" "$bin/"

echo "Installed $("$bin/sparekit" --version) in $bin"
case ":$PATH:" in
  *":$bin:"*) ;;
  *) echo "$bin is not in PATH: add it to run sparekit by name." ;;
esac
echo "Look first:        $bin/sparekit scan"
echo "Connect an agent:  claude mcp add --scope user sparekit -- $bin/sparekit-mcp"
