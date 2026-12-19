#!/bin/sh
# Runs the checks of this folder on sparekit's packages, in a container.
#   checks/linux/run.sh <folder with sparekit_*.deb and sparekit-app_*.deb> [dialog|app|kdialog]...
# With no check named, all of them. Pictures of the screen go to $SPAREKIT_CHECKS_OUT, or
# to a new temp folder whose name is printed. Needs docker; removes nothing outside the
# container.
set -eu
[ $# -ge 1 ] || { sed -n 2,6p "$0"; exit 2; }
pkgs=$(cd "$1" && pwd); shift
here=$(cd "$(dirname "$0")" && pwd)
out=${SPAREKIT_CHECKS_OUT:-$(mktemp -d)}
mkdir -p "$out"
docker build -q -t sparekit-checks "$here" >/dev/null
echo "pictures: $out"
docker run --rm -v "$pkgs":/pkgs:ro -v "$here":/checks:ro -v "$out":/out sparekit-checks sh /checks/inside.sh "$@"
