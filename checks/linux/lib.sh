# Shared by the checks: the screen, made-up repos, and a way to say what passed.
export DISPLAY=:99 LANG=C.UTF-8 HOME=/home/dev
unset WAYLAND_DISPLAY
failed=0
ok()   { echo "  ok    $1"; }
fail() { echo "  FAIL  $1"; failed=$((failed + 1)); }
# is <what was seen> <what is expected> <what it means>
is()   { if [ "$1" = "$2" ]; then ok "$3"; else fail "$3: got '$1', expected '$2'"; fi; }
done_() { [ "$failed" = 0 ] || echo "  $failed failed"; pkill -u dev Xvfb 2>/dev/null; exit "$failed"; }

screen() {
  Xvfb :99 -screen 0 1280x900x24 >/dev/null 2>&1 &
  sleep 1
  openbox >/dev/null 2>&1 &
  sleep 1
}

# A git repo nobody touched for two months, with a 30 MB build folder git ignores.
repo() {
  mkdir -p "$HOME/Developer/$1" && cd "$HOME/Developer/$1" || exit 1
  git init -q . && git config user.email dev@example.com && git config user.name dev
  echo x > a.txt && echo node_modules > .gitignore && git add . && git commit -qm first
  mkdir node_modules && head -c 30000000 /dev/urandom > node_modules/blob
  cd "$HOME" && find "$HOME/Developer/$1" -exec touch -h -d "60 days ago" {} +
}
there() { [ -d "$HOME/Developer/$1/node_modules" ] && echo there || echo gone; }
# Everything made before goes: each case starts from nothing.
fresh() { rm -rf "$HOME/Developer" "$HOME/.local/state/sparekit" "$HOME/.local/share/sparekit"; }
# The ids of the build folders the last scan offers, one a line.
offered() {
  sparekit scan "$HOME/Developer" --json 2>/dev/null | python3 -c '
import json, sys
for i in json.load(sys.stdin)["items"]:
    if i["kind"] == "build-dir" and i.get("removable"): print(i["id"])'
}

# The id of a window of this class, once it is on the screen; nothing after ten seconds.
window() {
  for _ in $(seq 1 40); do
    w=$(xdotool search --onlyvisible --class "$1" 2>/dev/null | tail -1)
    [ -n "$w" ] && { echo "$w"; return 0; }
    sleep 0.25
  done
  return 1
}
# press <window> <keys…>
press() { w=$1; shift; xdotool windowactivate --sync "$w" 2>/dev/null; sleep 0.5; xdotool key "$@"; }
picture() { import -window root "/out/$1.png" 2>/dev/null || true; }
