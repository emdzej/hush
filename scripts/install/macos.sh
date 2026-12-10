#!/bin/bash
# Install the Hush command line (hushd and hush) on a Mac from the hush-cli-macos release package, for the
# current user. The Mac app itself comes from the Mac App Store.
#
#   ./install.sh               install or update hushd and hush; hushd runs as a login agent
#   ./install.sh --uninstall   remove the commands and the agent, and a Hush.app from an older GitHub release
#                              (pl.emdzej.hush.mac); your data is kept
#
# hushd keeps your identity, passwords and clips in ~/Library/Application Support/Hush; this script never touches
# them. The App Store app keeps its own, inside its container: use one or the other on a Mac, not both (they would
# be two devices with the same port).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
APPS="${APPS:-/Applications}"
BIN="${BIN:-/usr/local/bin}"
AGENT_ID=pl.emdzej.hush.hushd
AGENT="$HOME/Library/LaunchAgents/$AGENT_ID.plist"
DEST="$HOME/.local/share/hush-cli"
OLD_APP="$APPS/Hush.app"

sudo_if_needed() { if [ -w "$1" ]; then shift; "$@"; else shift; sudo "$@"; fi; }

# Hush.app from a GitHub release before the App Store (Developer ID, bundle ID pl.emdzej.hush.mac).
old_app() { [ -d "$OLD_APP" ] && [ "$(defaults read "$OLD_APP/Contents/Info" CFBundleIdentifier 2>/dev/null)" = pl.emdzej.hush.mac ]; }

stop_running() {
  old_app && osascript -e 'tell application id "pl.emdzej.hush.mac" to quit' >/dev/null 2>&1 || true
  launchctl bootout "gui/$(id -u)/$AGENT_ID" 2>/dev/null || true
  # A hushd from these commands or the old app, e.g. one started by hand: it would hold the port and the socket.
  # The App Store app's hushd runs from inside that app and is left alone.
  for p in $(pgrep -u "$(id -u)" -x hushd 2>/dev/null); do
    case "$(ps -o comm= -p "$p")" in */Hush.app/Contents/MacOS/hushd) old_app && kill "$p" ;; *) kill "$p" ;; esac
  done
  sleep 1
}

if [ "${1:-}" = --uninstall ]; then
  stop_running
  rm -f "$AGENT"
  rm -rf "$DEST"
  for f in hush hushd; do [ -L "$BIN/$f" ] && sudo_if_needed "$BIN" rm -f "$BIN/$f"; done
  old_app && sudo_if_needed "$APPS" rm -rf "$OLD_APP"
  echo "Hush's commands removed. Your data is still in ~/Library/Application Support/Hush."
  exit 0
fi

[ -x "$HERE/hushd" ] && [ -x "$HERE/hush" ] || { echo "run this from the unpacked hush-cli-macos package" >&2; exit 1; }
old_app && { echo "Hush.app from an older GitHub release is installed and runs its own hushd: run --uninstall first" >&2; exit 1; }
stop_running
mkdir -p "$DEST" "$(dirname "$AGENT")"
install -m 755 "$HERE/hushd" "$HERE/hush" "$DEST/"
xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true
mkdir -p "$BIN" 2>/dev/null || sudo mkdir -p "$BIN"
for f in hush hushd; do sudo_if_needed "$BIN" ln -sf "$DEST/$f" "$BIN/$f"; done
[ -n "${NO_AGENT:-}" ] && { echo "hushd and hush are in $BIN (no login agent)"; exit 0; }
mkdir -p "$HOME/Library/Logs"
cat > "$AGENT" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$AGENT_ID</string>
  <key>ProgramArguments</key><array><string>$DEST/hushd</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>ProcessType</key><string>Background</string>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/hushd.log</string>
</dict></plist>
P
launchctl bootstrap "gui/$(id -u)" "$AGENT"
echo "hushd runs as a login agent; set it up with: hush init  (or hush join)"
