#!/bin/bash
# CI ONLY. Runs `hush-gtk --selftest` against a throwaway hushd. It injects real key events into
# whatever X display it is given, so it must run under Xvfb in a CI container, never on a desktop.
# Started by .github/workflows/linux-app.yml inside `xvfb-run` + a window manager + `dbus-run-session`.
set -u
if [ -z "${CI:-}" ]; then echo "refusing to run outside CI (set CI=1 only in a disposable container)" >&2; exit 2; fi
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
OUT=${1:-$ROOT/selftest-out}; mkdir -p "$OUT"
BIN=$ROOT/target/debug; APP=$ROOT/apps/linux/target/debug/hush-gtk
HOME_DIR=$OUT/hush-home; rm -rf "$HOME_DIR"; mkdir -p "$HOME_DIR"
export HUSH_HOME=$HOME_DIR
"$BIN/hushd" --data-dir "$HOME_DIR" --name ci --listen 127.0.0.1:0 --no-mdns --no-clipboard --keystore file >"$OUT/hushd.log" 2>&1 &
HUSHD=$!
sleep 2
H() { "$BIN/hush" --data-dir "$HOME_DIR" "$@"; }
H init >/dev/null
H send "https://example.com/pricing" >/dev/null
printf 'title,url,username,password\nGitHub,https://github.com,me@example.com,fakepw-1\nBank,https://bank.example,jan,fakepw-2\n' >"$OUT/seed.csv"
H vault import "$OUT/seed.csv" >/dev/null; rm -f "$OUT/seed.csv"
for d in /usr/libexec /usr/lib; do
  [ -x $d/at-spi-bus-launcher ] && { $d/at-spi-bus-launcher --launch-immediately >"$OUT/atspi-bus.log" 2>&1 & ATSPI=$!; break; }
done
sleep 1
for d in /usr/libexec /usr/lib; do
  [ -x $d/at-spi2-registryd ] && { $d/at-spi2-registryd --use-gnome-session >"$OUT/atspi-reg.log" 2>&1 & REG=$!; break; }
done
sleep 1
export GTK_A11Y=atspi GDK_BACKEND=x11 HUSH_SHORTCUTS=x11grab
timeout 90 "$APP" --selftest --snapshot-dir "$OUT" 2>&1 | grep -v "Gtk-WARNING\|^$" | tee "$OUT/selftest.log"
RC=${PIPESTATUS[0]}
# Only PIDs started above are signalled.
kill $HUSHD ${ATSPI:-} ${REG:-} 2>/dev/null
exit $RC
