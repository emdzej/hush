#!/bin/bash
# Runs `hush-gtk --selftest` inside a throwaway nested KWin (virtual output, XWayland, private D-Bus
# and AT-SPI bus), so the synthetic key events cannot reach your real desktop.
#
#   tests/bench.sh [x11|wayland] [OUT_DIR]
#
# Needs: kwin_wayland, dbus-run-session, a built hushd + hush (cargo build -p hush-daemon -p hush-cli
# at the repository root) and a built apps/linux (cargo build). x11 = GTK on XWayland (XTest
# injection, X11 key grab); wayland = native Wayland GTK (layer-shell; portal input is NOT available
# in this bench, so only placement and focus can be checked).
set -u
MODE=${1:-x11}
OUT=${2:-$(mktemp -d)}
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
export BENCH_OUT=$OUT BENCH_MODE=$MODE BENCH_ROOT=$ROOT BENCH_HERE=$HERE
mkdir -p "$OUT"
cd /tmp
exec timeout -k 5 180 dbus-run-session -- kwin_wayland --virtual --xwayland --no-lockscreen --socket "hushbench$$" \
  --width 1280 --height 800 "$HERE/bench-inner.sh"
