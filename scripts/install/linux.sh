#!/bin/sh
# Install Hush for the current user from an unpacked release (hush-linux-x86_64/), no root needed.
#
#   ./install.sh              install or update into ~/.local, start the daemon, add Hush to the app menu
#   ./install.sh --uninstall  remove the programs, the service and the menu entry (your data is kept)
#   ./install.sh --lock       also add the polkit action (needs sudo, once) so hushd locks your passwords and asks
#                             for your own password before showing them, approving or removing a device, or exporting
#   PREFIX=/opt/hush ./install.sh   install somewhere else (binaries in $PREFIX/bin)
#
# What it sets up:
#   $PREFIX/bin/{hushd,hush,hush-gtk}
#   a systemd user service, hush.service, running hushd in your graphical session (skipped without systemd;
#     then the app starts hushd itself)
#   the app menu entry and icons, and an autostart entry so the tray app runs when you sign in (the same entry
#     as Settings > Start at login in the app, so you can turn it off there)
# Your identity, passwords and clips stay in ~/.local/share/hush; this script never touches them.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
UNIT="$CONF/systemd/user/hush.service"
DESKTOP="$DATA/applications/app.hush.linux.desktop"
AUTOSTART="$CONF/autostart/app.hush.linux.desktop"
have_systemd() { command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; }

stop_running() {
  if have_systemd; then systemctl --user stop hush.service 2>/dev/null || true; fi
  pkill -x hush-gtk 2>/dev/null || true
  # Any other hushd for this user, e.g. an older one started by hand: it would keep answering instead of the new one.
  pkill -u "$(id -u)" -x hushd 2>/dev/null || true
  sleep 1
}

POLICY_DIR=/usr/share/polkit-1/actions
POLICY=pl.emdzej.hush.policy
if [ "${1:-}" = "--lock" ]; then
  [ -f "$HERE/$POLICY" ] || { echo "missing $HERE/$POLICY: run this from the unpacked release" >&2; exit 1; }
  sudo install -m 644 "$HERE/$POLICY" "$POLICY_DIR/$POLICY"
  echo "Added. Restart hushd (or sign out and in) and it will lock after 5 minutes and ask for your password."
  exit 0
fi

if [ "${1:-}" = "--uninstall" ]; then
  stop_running
  if have_systemd; then systemctl --user disable hush.service 2>/dev/null || true; fi
  rm -f "$UNIT" "$DESKTOP" "$AUTOSTART" "$BIN/hushd" "$BIN/hush" "$BIN/hush-gtk"
  find "$DATA/icons/hicolor" -name 'app.hush.linux*' -delete 2>/dev/null || true
  if have_systemd; then systemctl --user daemon-reload; fi
  echo "Hush removed. Your data is still in $DATA/hush; delete it yourself if you want it gone."
  [ -f "$POLICY_DIR/$POLICY" ] && echo "The polkit action stays in $POLICY_DIR; remove it with: sudo rm $POLICY_DIR/$POLICY"
  exit 0
fi

for f in hushd hush hush-gtk; do [ -x "$HERE/$f" ] || { echo "missing $HERE/$f: run this from the unpacked release" >&2; exit 1; }; done
stop_running
mkdir -p "$BIN"
for f in hushd hush hush-gtk; do install -m 755 "$HERE/$f" "$BIN/$f"; done
if [ -d "$HERE/icons/hicolor" ]; then
  mkdir -p "$DATA/icons"
  cp -R "$HERE/icons/hicolor" "$DATA/icons/"
  command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$DATA/icons/hicolor" 2>/dev/null || true
fi

mkdir -p "$(dirname "$DESKTOP")" "$(dirname "$AUTOSTART")"
cat > "$DESKTOP" <<D
[Desktop Entry]
Type=Application
Name=Hush
Comment=Clipboard and passwords between your own devices
Exec=$BIN/hush-gtk
Icon=app.hush.linux
Terminal=false
Categories=Utility;
D
cat > "$AUTOSTART" <<D
[Desktop Entry]
Type=Application
Name=Hush
Comment=Clipboard and passwords between your own devices
Exec=$BIN/hush-gtk --background
Terminal=false
X-GNOME-Autostart-enabled=true
D
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$DATA/applications" 2>/dev/null || true

if have_systemd; then
  mkdir -p "$(dirname "$UNIT")"
  # Tied to the graphical session: hushd watches the clipboard, so it needs the session's DISPLAY/WAYLAND_DISPLAY.
  cat > "$UNIT" <<U
[Unit]
Description=Hush daemon (clipboard and password sync between your devices)
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=$BIN/hushd
Restart=on-failure
RestartSec=3

[Install]
WantedBy=graphical-session.target
U
  systemctl --user daemon-reload || true
  if systemctl --user enable hush.service >/dev/null 2>&1; then
    # Outside a graphical session (ssh) the target is not active; the service then starts at the next sign-in.
    systemctl --user start hush.service 2>/dev/null || echo "note: hush.service will start when you next sign in to the desktop"
  else
    echo "note: could not enable the hush.service user service; the Hush app will start hushd itself"
  fi
fi

case ":$PATH:" in *":$BIN:"*) ;; *) echo "note: $BIN is not on your PATH; add it to use the hush command" ;; esac
[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ] && (nohup "$BIN/hush-gtk" --background >/dev/null 2>&1 &)
echo "$("$BIN/hush" --version 2>/dev/null || echo Hush) installed in $BIN. Open Hush from the app menu to set it up."
if [ ! -f "$POLICY_DIR/$POLICY" ]; then
  echo "note: hushd keeps your passwords unlocked until you run ./install.sh --lock (needs sudo once), which lets it ask for your password first"
fi
