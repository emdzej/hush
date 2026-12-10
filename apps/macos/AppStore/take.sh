#!/bin/bash
# Mac App Store screenshots, demo data only. Builds the Debug app, gives its sandboxed hushd a demo identity
# ("Alex", the Mac "MacBook Pro", an iPhone and a ThinkPad run by the hush CLI on this Mac, no mDNS, nothing from
# the real network), then the app's driver (--drive store) brings up each screen and screencapture takes the
# window. Windows appear on screen while it runs; the app needs Accessibility (it presses its own controls).
#
#   ./take.sh              English, to target/appstore/mac/en/
#   HUSH_LANG=pl ./take.sh Polish
#
# The demo lives in the app's container; it is wiped before and after, so an App Store install starts empty.
set -euo pipefail
cd "$(dirname "$0")"
HERE="$PWD"; ROOT="$(cd ../../.. && pwd)"
L="${HUSH_LANG:-en}"
OUT="$ROOT/target/appstore/mac/$L"; mkdir -p "$OUT"
DD="$ROOT/target/hush-mac-dd"; APP="$DD/Build/Products/Debug/Hush.app"
H="$ROOT/target/release/hush"; HD="$ROOT/target/release/hushd"
C="$HOME/Library/Containers/pl.emdzej.hush/Data/Library/Application Support/Hush"
TMP="$(mktemp -d)"

(cd "$ROOT" && cargo build -q --release -p hush-daemon -p hush-cli)
(cd .. && xcodegen generate -q && xcodebuild -project HushMacApp.xcodeproj -scheme Hush -configuration Debug \
  -derivedDataPath "$DD" -allowProvisioningUpdates build -quiet)

m() { "$H" --data-dir "$C" "$@"; }
p() { "$H" --data-dir "$TMP/phone" "$@"; }
t() { "$H" --data-dir "$TMP/laptop" "$@"; }
wipe() {
  m quit >/dev/null 2>&1 || true
  pkill -f "$APP/Contents/MacOS/" 2>/dev/null || true
  sleep 1
  rm -rf "$C"
  while security delete-generic-password -s pl.emdzej.hush >/dev/null 2>&1; do :; done
}
cleanup() { p quit >/dev/null 2>&1 || true; t quit >/dev/null 2>&1 || true; wipe; rm -rf "$TMP"; }
trap cleanup EXIT
wipe

export HUSHMAC_NO_GROUP_SOCKET=1 HUSHMAC_HUSHD_NAME="MacBook Pro"
export HUSHMAC_HUSHD_ARGS="--no-mdns --no-ble --no-clipboard --no-lock --listen 127.0.0.1:0"
# Starts the app's hushd inside the sandbox and quits, leaving it running (a scripted run).
"$APP/Contents/MacOS/HushMac" --dump-menu >/dev/null 2>&1
for _ in $(seq 50); do m status >/dev/null 2>&1 && break; sleep 0.2; done
m init --name "Alex" >/dev/null
PORT=$(m status | sed -n 's/^listening on .*:\([0-9]*\)$/\1/p')

join() { # $1 = dir, $2 = name
  "$HD" --data-dir "$TMP/$1" --name "$2" --keystore file --no-clipboard --no-lock --no-ble --no-mdns \
    --listen 127.0.0.1:0 >"$TMP/$1.log" 2>&1 &
  for _ in $(seq 50); do "$H" --data-dir "$TMP/$1" status >/dev/null 2>&1 && break; sleep 0.2; done
  "$H" --data-dir "$TMP/$1" join "127.0.0.1:$PORT" >/dev/null 2>&1 &
  local code=""
  for _ in $(seq 60); do
    code=$(m --json pending 2>/dev/null | python3 -c 'import json,sys;d=json.load(sys.stdin);print(d[0]["code"].replace(" ","") if d else "")' 2>/dev/null || true)
    [ -n "$code" ] && break; sleep 0.5
  done
  m approve "$code" >/dev/null
  sleep 1; "$H" --data-dir "$TMP/$1" confirm yes >/dev/null
  for _ in $(seq 40); do "$H" --data-dir "$TMP/$1" status | grep -q 'identity "Alex"' && break; sleep 0.5; done
}
join phone "Alex's iPhone"
join laptop "Alex's ThinkPad"

cat >"$TMP/demo.csv" <<'CSV'
Title,URL,Username,Password,Notes,OTPAuth
Example,https://example.com,alex@example.com,correct-horse-battery,,
Bank,https://bank.example,alex-4821,Vr8#kq2!Lm9z,,otpauth://totp/Bank:alex-4821?secret=JBSWY3DPEHPK3PXP&issuer=Bank
Mail,https://mail.example,alex@mail.example,blue-river-stone-42,,
GitHub,https://github.com,alex-dev,amber-falcon-river-7,,otpauth://totp/GitHub:alex-dev?secret=KRSXG5CTMVRXEZLU&issuer=GitHub
Router,http://192.168.1.1,admin,router-demo-pass,,
Zoë's shop,https://shop.example,zoe@example.com,quiet-maple-lantern,,
CSV
m vault import "$TMP/demo.csv" >/dev/null
# Previews on, so the clips show their text (it is off by default).
p previews on >/dev/null; t previews on >/dev/null
if [ "$L" = pl ]; then
  p send "Spotkanie przeniesione na 15:00, sala 4B" >/dev/null
  t send "git clone https://github.com/emdzej/hush" >/dev/null
  p send "https://example.com/cennik" >/dev/null
  p send "Kod do drzwi: 4821#" >/dev/null
else
  p send "Meeting moved to 15:00, room 4B" >/dev/null
  t send "git clone https://github.com/emdzej/hush" >/dev/null
  p send "https://example.com/pricing" >/dev/null
  p send "Door code: 4821#" >/dev/null
fi
sleep 3

LANG_ARGS=(); [ "$L" = pl ] && LANG_ARGS=(-AppleLanguages "(pl)" -AppleLocale pl_PL)
echo "screenshots ($L):"
"$APP/Contents/MacOS/HushMac" --open --capturable --drive store ${LANG_ARGS[@]+"${LANG_ARGS[@]}"} 2>/dev/null |
while read -r tag name id; do
  case "$tag" in
    SHOT) screencapture -x -o -l"$id" "$OUT/$name.png" && echo "  $name" ;;
    FAIL*|DRIVER*) echo "$tag $name $id" ;;
  esac
done
echo "done: $OUT"
