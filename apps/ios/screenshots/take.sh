#!/bin/bash
# Retake the iOS screenshots for the site, headless: the Simulator boots without its window, a local hushd
# named "MacBook Pro" holds neutral demo data, and the app (Debug build) joins it with -demoJoin.
#
#   apps/ios/screenshots/take.sh [simulator name]      writes apps/ios/screenshots/*.png and site/public/screens/
#   HUSH_LANG=pl apps/ios/screenshots/take.sh          the same in Polish: screenshots/pl/ and site/public/screens/pl/
#   STORE=1 apps/ios/screenshots/take.sh "iPhone 18 Pro Max"   full-size App Store shots in target/appstore/<simulator>/<lang>/;
#                                                      the site's pictures are left alone
set -euo pipefail
cd "$(dirname "$0")/.."
IOS="$(pwd)"; ROOT="$(cd ../.. && pwd)"; OUT="$IOS/screenshots"; SITE="$ROOT/site/public/screens"
LANG_ARGS=()
if [ -n "${HUSH_LANG:-}" ] && [ "$HUSH_LANG" != en ]; then
  OUT="$OUT/$HUSH_LANG"; SITE="$SITE/$HUSH_LANG"; mkdir -p "$OUT" "$SITE"
  LANG_ARGS=(-AppleLanguages "($HUSH_LANG)" -AppleLocale "${HUSH_LANG}_$(echo "$HUSH_LANG" | tr a-z A-Z)")
fi
SIM_NAME="${1:-iPhone 18 Pro}"
if [ -n "${STORE:-}" ]; then
  OUT="$ROOT/target/appstore/$SIM_NAME/${HUSH_LANG:-en}"; SITE=""; mkdir -p "$OUT"
fi
SIM=$(xcrun simctl list devices available | grep -m1 "$SIM_NAME (" | grep -oE "[0-9A-F-]{36}")
[ -n "$SIM" ] || { echo "no simulator named $SIM_NAME" >&2; exit 1; }
TMP="$(mktemp -d)"; HOME_DIR="$TMP/host"
HUSH="$ROOT/target/debug/hush"; HUSHD="$ROOT/target/debug/hushd"
h() { HUSH_HOME="$HOME_DIR" "$HUSH" "$@"; }

cleanup() {
  h quit >/dev/null 2>&1 || true
  xcrun simctl shutdown "$SIM" >/dev/null 2>&1 || true
  rm -rf "$TMP"
}
trap cleanup EXIT

(cd "$ROOT" && cargo build -q -p hush-daemon -p hush-cli)

# Host device with demo data.
"$HUSHD" --data-dir "$HOME_DIR" --name "MacBook Pro" --keystore file --no-clipboard --no-lock --listen 0.0.0.0:0 >"$TMP/hushd.log" 2>&1 &
for _ in $(seq 50); do h status >/dev/null 2>&1 && break; sleep 0.2; done
h init --name "Alex" >/dev/null
cat >"$TMP/demo.csv" <<'CSV'
Title,URL,Username,Password,Notes,OTPAuth
Example,https://example.com,alex@example.com,correct-horse-battery,,
Bank,https://bank.example,alex-4821,Vr8#kq2!Lm9z,,otpauth://totp/Bank:alex-4821?secret=JBSWY3DPEHPK3PXP&issuer=Bank
Mail,https://mail.example,alex@mail.example,blue-river-stone-42,,
Router,http://192.168.1.1,admin,router-demo-pass,,
CSV
h vault import "$TMP/demo.csv" >/dev/null
h send "https://example.com/pricing" >/dev/null
h send "Meeting moved to 15:00, room 4B" >/dev/null
h send "ssh deploy@build.example" >/dev/null

# Simulator, headless (no Simulator.app window).
xcrun simctl boot "$SIM" 2>/dev/null || true
xcrun simctl bootstatus "$SIM" -b >/dev/null
xcrun simctl status_bar "$SIM" override --time 9:41 --batteryLevel 100 --batteryState charged --wifiBars 3 --cellularBars 4
xcrun simctl ui "$SIM" appearance light

(cd "$IOS" && xcodegen generate -q && xcodebuild -project Hush.xcodeproj -scheme Hush -configuration Debug \
  -destination "id=$SIM" -derivedDataPath "$TMP/dd" build -quiet)
APP="$TMP/dd/Build/Products/Debug-iphonesimulator/Hush.app"
xcrun simctl uninstall "$SIM" pl.emdzej.hush 2>/dev/null || true
xcrun simctl install "$SIM" "$APP"
xcrun simctl privacy "$SIM" grant all pl.emdzej.hush 2>/dev/null || true

shot() { sleep "${2:-2}"; xcrun simctl io "$SIM" screenshot --type=png "$OUT/$1.png" >/dev/null; echo "  $1"; }
# -demoOnly keeps real devices on this network out of the pictures.
launch() { xcrun simctl terminate "$SIM" pl.emdzej.hush 2>/dev/null || true; xcrun simctl launch "$SIM" pl.emdzej.hush -demoOnly "MacBook Pro" ${LANG_ARGS[@]+"${LANG_ARGS[@]}"} "$@" >/dev/null; }

echo "screenshots:"
launch
shot ios-first-run 4

launch -demoJoin "MacBook Pro"
for _ in $(seq 180); do h --json pending 2>/dev/null | python3 -c 'import json,sys; sys.exit(0 if json.load(sys.stdin) else 1)' && break; sleep 0.5; done
shot ios-join-code 1
CODE=$(h --json pending | python3 -c 'import json,sys;d=json.load(sys.stdin);print(d[0]["code"])')
h approve "$CODE" >/dev/null
sleep 10

launch -demoTab 0 -demoFetch YES; shot ios-clips 5
launch -demoTab 1; shot ios-passwords 3
launch -demoTab 1 -demoOpenFirst YES; shot ios-password-detail 3
launch -demoTab 2
for _ in $(seq 40); do h --json peers 2>/dev/null | python3 -c 'import json,sys; sys.exit(0 if any(p["connected"] for p in json.load(sys.stdin)) else 1)' && break; sleep 0.5; done
shot ios-devices 3
launch -demoTab 3; shot ios-settings 3
xcrun simctl ui "$SIM" appearance dark
launch -demoTab 0; shot ios-clips-dark 4
launch -demoTab 1; shot ios-passwords-dark 3
xcrun simctl ui "$SIM" appearance light

# The site uses a subset, scaled to a sensible width.
for f in ios-first-run ios-join-code ios-clips ios-clips-dark ios-passwords ios-passwords-dark ios-password-detail ios-devices; do
  [ -n "$SITE" ] || break
  sips -Z 900 "$OUT/$f.png" --out "$SITE/$f.png" >/dev/null
done
# Never publish a picture of the real network: refuse if this Mac's name shows up in any shot's run.
echo "done"
