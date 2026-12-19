#!/bin/sh
# Inside the container, as root: installs the packages of this machine's kind, then runs
# each check as a plain user. A check that fails doesn't stop the others.
set -u
arch=$(dpkg --print-architecture)
dpkg -i /pkgs/sparekit_*_"$arch".deb /pkgs/sparekit-app_*_"$arch".deb >/tmp/dpkg.log 2>&1 || { cat /tmp/dpkg.log; echo "FAILED: the packages didn't install"; exit 1; }
echo "installed: $(sparekit --version), $arch"
chmod 777 /out
[ $# -gt 0 ] || set -- dialog app kdialog
bad=0
for c in "$@"; do
  echo "== $c"
  su dev -c "dbus-run-session -- sh /checks/$c.sh" || bad=$((bad + 1))
done
[ "$bad" = 0 ] && echo "ALL PASSED" || echo "FAILED: $bad check(s)"
exit "$bad"
