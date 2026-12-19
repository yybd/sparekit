# Why KDE's dialog isn't used. sparekit's rule is that Return and Escape answer no. In
# every form kdialog has, Return presses the button that does the thing, and a kdialog
# that can't start ends with the code of its other button. If this check ever fails,
# kdialog has changed, and docs/linux.md is to be read again.
. /checks/lib.sh
screen

# answer <keys> <kdialog's options…>: the code kdialog ends with
answer() {
  keys=$1; shift
  kdialog --title sparekit-check "$@" >/dev/null 2>&1 &
  job=$!
  w=""
  for _ in $(seq 1 40); do w=$(xdotool search --name "sparekit-check" 2>/dev/null | tail -1); [ -n "$w" ] && break; sleep 0.25; done
  # shellcheck disable=SC2086
  press "$w" $keys
  ( sleep 15; kill $job 2>/dev/null ) &
  wait $job; echo $?
}

for form in --yesno --warningyesno --warningcontinuecancel --warningyesnocancel; do
  case $form in
    --warningcontinuecancel) labels="--continue-label Remove --cancel-label Keep" ;;
    *) labels="--yes-label Remove --no-label Keep" ;;
  esac
  # shellcheck disable=SC2086
  is "$(answer Return $form "Remove it?" $labels)" 0 "$form: Return presses the button that removes"
done
kdialog --title sparekit-check --no-such-option x >/dev/null 2>&1
is "$?" 1 "a kdialog that can't start ends with 1, the code of its other button"
done_
