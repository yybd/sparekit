# The desktop app, from its package: its window shows the page, and its button asks in
# the system's dialog before anything goes.
. /checks/lib.sh
export WEBKIT_DISABLE_COMPOSITING_MODE=1
screen

# Where the page's button is: the one wide, dark box inside the window. "x y", or nothing.
button() {
  import -window root /tmp/now.png
  convert /tmp/now.png -threshold 20% -negate -define connected-components:verbose=true \
    -define connected-components:area-threshold=2000 -connected-components 4 null: 2>/dev/null |
    awk '{ split($2, a, /[x+]/); if (a[1] > 120 && a[1] < 420 && a[2] > 26 && a[2] < 52 && a[3] > 60) { printf "%d %d\n", a[3] + a[1] / 2, a[4] + a[2] / 2; exit } }'
}
# click the button, and give the id of the dialog that opens
click() {
  at=$(button)
  [ -n "$at" ] || return 1
  # shellcheck disable=SC2086
  xdotool mousemove $at click 1
  window zenity
}

fresh; repo demo; repo shop
sparekit scan "$HOME/Developer" >/dev/null 2>&1
sparekit-app >/tmp/app.log 2>&1 &
w=$(window sparekit-app) && ok "the app opens a window" || { fail "the app opens a window: $(tail -3 /tmp/app.log)"; done_; }
sleep 8
picture app
[ -n "$(button)" ] && ok "the page shows a button that removes" || { fail "the page shows a button that removes (see app.png)"; done_; }

d=$(click) && ok "the button opens the system's dialog" || { picture app-no-dialog; fail "the button opens the system's dialog"; done_; }
picture app-dialog
press "$d" Return
sleep 3
is "$(there demo) $(there shop)" "there there" "Return keeps both folders"

d=$(click) && press "$d" Tab space || fail "the button opens the dialog again"
for _ in $(seq 1 20); do [ "$(there demo) $(there shop)" = "gone gone" ] && break; sleep 0.5; done
is "$(there demo) $(there shop)" "gone gone" "the dialog's button removes both"
picture app-done
pkill -u dev -x sparekit-app
done_
