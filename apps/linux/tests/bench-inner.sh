#!/bin/bash
# Runs inside the nested KWin session started by bench.sh.
set -u
# Session launchers drop LD_LIBRARY_PATH; restore the user-local library prefix if there is one.
[ -d "$HOME/.local/lib" ] && export LD_LIBRARY_PATH="$HOME/.local/lib:${LD_LIBRARY_PATH:-}"
ROOT=$BENCH_ROOT; OUT=$BENCH_OUT; MODE=$BENCH_MODE
BIN=${HUSH_BIN_DIR:-$ROOT/target/debug}
APP=${HUSH_GTK:-$ROOT/apps/linux/target/debug/hush-gtk}
HOME_DIR=$OUT/hush-home; rm -rf "$HOME_DIR"; mkdir -p "$HOME_DIR"
export HUSH_HOME=$HOME_DIR
"$BIN/hushd" --data-dir "$HOME_DIR" --name bench --listen 127.0.0.1:0 --no-mdns --no-clipboard --keystore file >"$OUT/hushd.log" 2>&1 &
HUSHD=$!
sleep 2
H() { "$BIN/hush" --data-dir "$HOME_DIR" "$@"; }
H init >/dev/null
H send "https://example.com/pricing" >/dev/null
printf 'title,url,username,password\nGitHub,https://github.com,me@example.com,fakepw-1\nBank,https://bank.example,jan,fakepw-2\n' >"$OUT/seed.csv"
H vault import "$OUT/seed.csv" >/dev/null; rm -f "$OUT/seed.csv"
# A plain a11y-enabled session: toolkits only publish accessibility when asked.
export GTK_A11Y=atspi NO_AT_BRIDGE=0
# systemd is not running in this session, so start the AT-SPI bus and registry by hand.
/usr/lib/at-spi-bus-launcher --launch-immediately >"$OUT/atspi-bus.log" 2>&1 &
sleep 1
/usr/lib/at-spi2-registryd --use-gnome-session >"$OUT/atspi-reg.log" 2>&1 &
sleep 1
export HUSH_SHORTCUTS=x11grab
if [ "$MODE" = x11 ]; then export GDK_BACKEND=x11; else export GDK_BACKEND=wayland; fi
echo "bench: mode=$MODE WAYLAND_DISPLAY=$WAYLAND_DISPLAY DISPLAY=$DISPLAY"
timeout 90 "$APP" --selftest --snapshot-dir "$OUT" 2>&1 | grep -v "Gtk-WARNING\|^$" | tee "$OUT/selftest.log"
RC=${PIPESTATUS[0]}
kill $HUSHD 2>/dev/null
echo "bench: exit=$RC out=$OUT"
# kwin_wayland can keep running after its client exits; end the session explicitly.
kill -TERM "$PPID" 2>/dev/null
exit $RC
