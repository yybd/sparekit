# Checks on a Linux desktop

What the test suite can't show: sparekit's own packages, installed on a Linux desktop,
asking a person before anything goes. Each check runs in a container on a screen that
exists only in memory, presses keys the way a person would, and says what happened.

They are run by hand before a version, not on every push: the image is large.

```sh
checks/linux/run.sh <folder with the .deb files> [dialog|app|kdialog]...
```

The folder holds `sparekit_<version>_<arch>.deb` and `sparekit-app_<version>_<arch>.deb`
for the machine's own kind (`amd64` or `arm64`): from a release, or from the artifacts of
the release workflow. With no check named, all three run. Pictures of the screen go to
`$SPAREKIT_CHECKS_OUT`, or to a new temp folder. Needs Docker. Nothing outside the
container is touched; every repo a check removes from is made inside it.

| Check | What it shows |
|---|---|
| `dialog` | An agent whose client can't ask the user calls `remove` through the MCP server. The system's dialog opens. Return and Escape keep the folder and the agent is told the user declined; only the button that removes, removes, and what went is held to be restored. With no screen, and with `"dialog_on_x11": false` on an X11 screen, nothing is asked and nothing goes. |
| `app` | The desktop app opens its window on the page. Its button opens the system's dialog; Return keeps the folders, the dialog's button removes them. |
| `kdialog` | Why KDE's dialog isn't used: in each of its forms Return presses the button that does the thing, and a `kdialog` that can't start ends with the code of its other button. If this check fails, `kdialog` has changed and the choice is to be made again ([linux.md](../../docs/linux.md#what-macos-has-and-linux-doesnt-yet)). |

A check that passes prints `ok` for each thing it saw; one that doesn't prints `FAIL` and
what it saw instead, and the run ends with how many failed.

## Files

- `Dockerfile`: Debian with a screen in memory (`Xvfb`), a window manager, `xdotool` to
  press keys, ImageMagick for pictures, `zenity`, `kdialog` and the libraries the app needs.
- `run.sh`: builds the image and runs the checks named. `inside.sh` installs the packages
  in the container and runs each check as a plain user.
- `lib.sh`: what the checks share: the screen, made-up repos, finding a window.
- `mcp.py`: an MCP client that offers no way to ask its user, as many don't.
- `dialog.sh`, `app.sh`, `kdialog.sh`: the checks.
