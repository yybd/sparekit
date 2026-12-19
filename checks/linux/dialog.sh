# An agent asks to remove a build folder through the MCP server, and can't ask its user
# itself: the server shows the system's dialog. Only the button that removes is a yes.
. /checks/lib.sh
screen

# ask <name of the case> <keys to press, or "none" for no dialog expected>
ask() {
  fresh; repo demo
  id=$(offered)
  [ -n "$id" ] || { fail "$1: the scan offers the build folder"; return; }
  python3 /checks/mcp.py remove "$id" > "/tmp/said" 2>&1 &
  job=$!
  if [ "$2" != none ]; then
    w=$(window zenity) || { fail "$1: a dialog opens"; kill $job 2>/dev/null; return; }
    [ "$1" = Return ] && picture dialog
    # shellcheck disable=SC2086
    press "$w" $2
  fi
  wait $job
}

ask Return Return
is "$(there demo)" there "Return keeps the folder"
grep -q "declined" /tmp/said && ok "and the agent is told the user declined" || fail "the agent is told the user declined: $(cat /tmp/said)"

ask Escape Escape
is "$(there demo)" there "Escape keeps the folder"

ask "the button" "Tab space"
is "$(there demo)" gone "the button that removes, removes"
is "$(ls "$HOME/.local/share/sparekit/held" 2>/dev/null | wc -l | tr -d ' ')" 1 "and what was removed is held, to be restored"

# No screen: nothing to ask on, so nothing is removed.
( unset DISPLAY; ask "no screen" none )
is "$(there demo)" there "with no screen the folder stays"
grep -q "Couldn't ask" /tmp/said && ok "and the agent is told nobody could be asked" || fail "the agent is told nobody could be asked: $(cat /tmp/said)"

# The dialog turned off on X11, which this screen is: the same as no screen.
fresh; mkdir -p "$HOME/.local/state/sparekit"; echo '{"dialog_on_x11": false}' > "$HOME/.local/state/sparekit/settings.json"
repo demo; id=$(offered)
python3 /checks/mcp.py remove "$id" > /tmp/said 2>&1
is "$(there demo)" there "with the dialog turned off on X11 the folder stays"
is "$(xdotool search --onlyvisible --class zenity 2>/dev/null | wc -l | tr -d ' ')" 0 "and no dialog is left open"
done_
