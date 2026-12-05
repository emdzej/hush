#!/bin/bash
# CI ONLY. Drives the management window (first run, join, passwords, devices, settings) against real
# hushd instances. It runs `hush-gtk --uitest`, which calls the widgets' handlers in-process; it injects
# no input events. Run under xvfb-run by .github/workflows/linux-app.yml.
set -u
if [ -z "${CI:-}" ]; then echo "refusing to run outside CI" >&2; exit 2; fi
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
OUT=${1:-$ROOT/ui-out}; rm -rf "$OUT"; mkdir -p "$OUT"
BIN=$ROOT/target/debug; APP=$ROOT/apps/linux/target/debug/hush-gtk
PIDS=()
cleanup() { for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill "$p" 2>/dev/null; done; }
trap cleanup EXIT
export GDK_BACKEND=x11 GTK_A11Y=none NO_AT_BRIDGE=1
FAIL=0
bad() { echo "FAILED: $*"; FAIL=1; }

start() { # name port
  local d=$OUT/$1; mkdir -p "$d"
  "$BIN/hushd" --data-dir "$d" --name "$2" --listen 127.0.0.1:$3 --no-mdns --no-clipboard --keystore file >"$d.hushd.log" 2>&1 &
  PIDS+=($!)
  for i in $(seq 1 40); do HUSH_HOME=$d "$BIN/hush" status >/dev/null 2>&1 && return 0; sleep 0.25; done
  bad "hushd $1 did not start"; return 1
}
H() { local d=$1; shift; HUSH_HOME=$OUT/$d "$BIN/hush" "$@"; }

# --- device A: the existing network, with neutral demo data
start A "Device A" 4433
H A init --name "CI Home" >/dev/null
printf 'Title,URL,Username,Password,Notes,OTPAuth\nExample Mail,https://mail.example.org,demo@example.org,demo-pass-1,,otpauth://totp/Example%%20Mail:demo@example.org?secret=JBSWY3DPEHPK3PXP&issuer=Example%%20Mail\n' >"$OUT/seed.csv"
H A vault import "$OUT/seed.csv" >/dev/null; rm -f "$OUT/seed.csv"
H A previews on >/dev/null   # previews are off by default; the test reads the clip text on another device
H A send "hello from A" >/dev/null

# --- first run: create an identity (light, then dark)
for run in "create:B1:4441:" "create:B3:4443:dark" "create:B4:4445:pl"; do
  IFS=: read mode dev port theme <<<"$run"
  start $dev "Device $dev" $port || continue
  mkdir -p "$OUT/shots-$dev"
  unset GTK_THEME LANGUAGE LC_ALL
  export LANG=C.UTF-8
  [ "$theme" = dark ] && export GTK_THEME=Adwaita:dark
  [ "$theme" = pl ] && export LANGUAGE=pl LC_ALL=pl_PL.UTF-8
  HUSH_HOME=$OUT/$dev XDG_CONFIG_HOME=$OUT/$dev-cfg timeout 120 "$APP" --uitest create --snapshot-dir "$OUT/shots-$dev" >"$OUT/uitest-$dev.log" 2>&1 || bad "uitest create on $dev (see uitest-$dev.log)"
  [ "$(H $dev status --json 2>/dev/null | python3 -c 'import sys,json;print(json.load(sys.stdin).get("initialized"))' 2>/dev/null)" = "True" ] || bad "$dev is not initialized after the flow"
  # The recovery phrase must never reach a log.
  python3 - "$(ls "$OUT/shots-$dev"/*.txt | head -1)" "$OUT/uitest-$dev.log" "$OUT/$dev.hushd.log" <<'PY' || bad "recovery words found in a log"
import re, sys
words = [l.split(". ", 1)[1].strip() for l in open(sys.argv[1]) if re.match(r"^\d+\. ", l)]
assert len(words) == 24, len(words)
for log in sys.argv[2:]:
    for line in open(log, errors="replace"):
        hits = {w for w in words if re.search(r"\b" + re.escape(w) + r"\b", line)}
        if len(hits) >= 4:
            print("log", log, "has", len(hits), "recovery words on one line"); sys.exit(1)
PY
  if [ "$theme" = pl ]; then
    head -1 "$OUT/shots-$dev"/*.txt | grep -q "^Fraza odzyskiwania Hush" && echo "polish recovery file: ok" || bad "recovery file is not Polish under LANGUAGE=pl"
  else
    head -1 "$OUT/shots-$dev"/*.txt | grep -q "^Hush recovery phrase" || bad "recovery file is not English"
  fi
done
unset GTK_THEME LANGUAGE LC_ALL
export LANG=C.UTF-8

# --- join: B2 joins A through the window, then approves C, which asks to join B2
start B2 "Device B" 4442
mkdir -p "$OUT/shots-join"
HUSH_HOME=$OUT/B2 HUSHUI_JOIN_ADDR=127.0.0.1:4433 XDG_CONFIG_HOME=$OUT/B2-cfg timeout 300 "$APP" --uitest join --snapshot-dir "$OUT/shots-join" >"$OUT/uitest-join.log" 2>&1 &
APPPID=$!; PIDS+=($APPPID)

for i in $(seq 1 120); do [ -s "$OUT/shots-join/join-code.txt" ] && break; sleep 1; done
CODE=$(cat "$OUT/shots-join/join-code.txt" 2>/dev/null)
[ -n "$CODE" ] || bad "the window never showed a join code"
for i in $(seq 1 30); do H A pending 2>/dev/null | grep -q "[0-9]\{3\} \?[0-9]\{3\}" && break; sleep 1; done
HOSTCODE=$(H A pending | grep -oE '[0-9]{3} ?[0-9]{3}' | head -1)
if [ "$(tr -dc 0-9 <<<"$CODE")" != "$(tr -dc 0-9 <<<"$HOSTCODE")" ] || [ -z "$HOSTCODE" ]; then bad "code mismatch: window '$CODE', device A '$HOSTCODE'"; else
  H A approve "$HOSTCODE" >/dev/null && echo "approved on A after matching codes: $CODE"
fi

for i in $(seq 1 240); do [ -f "$OUT/shots-join/ready-for-c" ] && break; sleep 1; done
start C "Device C" 4444
CCODE=$(H C join 127.0.0.1:4442 2>&1 | grep -oE '[0-9]{3} [0-9]{3}' | head -1)
[ -n "$CCODE" ] || bad "device C got no join code"
H C confirm yes >/dev/null || bad "device C could not confirm its code"
echo "$CCODE" >"$OUT/shots-join/c-code.txt"

wait $APPPID; RC=$?
[ $RC -eq 0 ] || bad "uitest join exited with $RC (see uitest-join.log)"

# What the window did must be visible on the other devices.
for i in $(seq 1 30); do H A vault list 2>/dev/null | grep -q "Added in GTK" && break; sleep 1; done
H A vault code "Added in GTK" | grep -Eq '[0-9]{3} ?[0-9]{3}' && echo "ok   the one-time code of the entry added in the window works on device A" || bad "the entry added in the window has no working one-time code on device A"
for i in $(seq 1 30); do H A vault list 2>/dev/null | grep -q "Demo Net" && break; sleep 1; done
H A vault get "Demo Net" 2>/dev/null | grep -q "Wi-Fi:    Demo Net" && H A vault get "Demo Net" | grep -q "password: demo-wifi-pass" && echo "ok   the Wi-Fi network added in the window reached device A" || bad "the Wi-Fi network added in the window did not reach device A"
H A wifi qr "Demo Net" 2>/dev/null | grep -q "Demo Net  (WPA)" && echo "ok   device A produces the join QR for it" || bad "device A cannot produce the QR for the Wi-Fi network"
H A vault list | grep -q "Added in GTK" && echo "ok   the password added in the window reached device A" || bad "the password added in the window did not reach device A"
H B2 devices | tee "$OUT/devices-b2.txt" | grep -q "Device C" && echo "ok   device C is a member as seen from B2" || bad "device C is not a member"

cat "$OUT"/uitest-*.log
exit $FAIL
