#!/bin/bash
# Install Hush on a Mac from a release download, for the current user.
#
#   ./install.sh [Hush.app | hush-macos.zip]   install or update the app in /Applications and the hush command
#   ./install.sh --cli                         only hushd and hush (no app): runs hushd as a login agent
#   ./install.sh --uninstall                   remove the app, the commands and the agent (your data is kept)
#
# The app starts and stops its own hushd, so with the app nothing else is set up: turn on Settings > Open Hush
# at login in the app. With --cli, a LaunchAgent (pl.emdzej.hush.hushd) keeps hushd running.
# Your identity, passwords and clips stay in ~/Library/Application Support/Hush; this script never touches them.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
APPS="${APPS:-/Applications}"
BIN="${BIN:-/usr/local/bin}"
AGENT_ID=pl.emdzej.hush.hushd
AGENT="$HOME/Library/LaunchAgents/$AGENT_ID.plist"

sudo_if_needed() { if [ -w "$1" ]; then shift; "$@"; else shift; sudo "$@"; fi; }

stop_running() {
  osascript -e 'tell application id "pl.emdzej.hush.mac" to quit' >/dev/null 2>&1 || true
  launchctl bootout "gui/$(id -u)/$AGENT_ID" 2>/dev/null || true
  # Any other hushd for this user, e.g. an older one started by hand: it would hold the port and the socket.
  pkill -u "$(id -u)" -x hushd 2>/dev/null || true
  sleep 1
}

link_cli() { # $1 = directory holding hushd and hush
  mkdir -p "$BIN" 2>/dev/null || sudo mkdir -p "$BIN"
  for f in hush hushd; do sudo_if_needed "$BIN" ln -sf "$1/$f" "$BIN/$f"; done
}

case "${1:-}" in
--uninstall)
  stop_running
  rm -f "$AGENT"
  [ -d "$APPS/Hush.app" ] && sudo_if_needed "$APPS" rm -rf "$APPS/Hush.app"
  rm -rf "$HOME/.local/share/hush-cli"
  for f in hush hushd; do [ -L "$BIN/$f" ] && sudo_if_needed "$BIN" rm -f "$BIN/$f"; done
  echo "Hush removed. Your data is still in ~/Library/Application Support/Hush."
  exit 0 ;;
--cli)
  [ -x "$HERE/hushd" ] && [ -x "$HERE/hush" ] || { echo "run this from the unpacked hush-cli-macos package" >&2; exit 1; }
  [ -d "$APPS/Hush.app" ] && { echo "Hush.app is installed and runs its own hushd; use the app, or --uninstall it first" >&2; exit 1; }
  stop_running
  DEST="$HOME/.local/share/hush-cli"
  mkdir -p "$DEST" "$(dirname "$AGENT")"
  install -m 755 "$HERE/hushd" "$HERE/hush" "$DEST/"
  xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true
  link_cli "$DEST"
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
  exit 0 ;;
esac

SRC="${1:-}"
if [ -z "$SRC" ]; then
  for c in "$HERE/Hush.app" "$HERE"/hush-macos*.zip; do [ -e "$c" ] && { SRC="$c"; break; }; done
fi
[ -n "$SRC" ] && [ -e "$SRC" ] || { echo "usage: install.sh [Hush.app | hush-macos.zip]" >&2; exit 1; }
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
if [[ "$SRC" == *.zip ]]; then ditto -x -k "$SRC" "$TMP"; SRC="$TMP/Hush.app"; fi
[ -d "$SRC/Contents/MacOS" ] || { echo "$SRC is not Hush.app" >&2; exit 1; }

stop_running
[ -f "$AGENT" ] && { echo "removing the CLI-only login agent: the app runs hushd now"; rm -f "$AGENT"; }
sudo_if_needed "$APPS" rm -rf "$APPS/Hush.app"
sudo_if_needed "$APPS" ditto "$SRC" "$APPS/Hush.app"
# A download is quarantined, and Gatekeeper then refuses the ad-hoc signed build. The quarantine is removed only
# when Gatekeeper would refuse the app; a notarised build keeps it and is checked as usual (H4).
if ! spctl --assess --type execute "$APPS/Hush.app" 2>/dev/null; then
  echo "This build is not notarised: removing the download quarantine so macOS opens it." >&2
  sudo_if_needed "$APPS" xattr -dr com.apple.quarantine "$APPS/Hush.app" 2>/dev/null || true
fi
link_cli "$APPS/Hush.app/Contents/MacOS"
open -g "$APPS/Hush.app"
cat <<M
Hush is installed in $APPS and running in the menu bar; the hush command is in $BIN.
Next: open Hush from the menu bar to set it up, turn on Settings > Open Hush at login, and allow it under
System Settings > Privacy & Security > Accessibility ("Device Control and Data Access" on macOS 27) so it can paste.
M
