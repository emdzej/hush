#!/usr/bin/env bash
# The minified release build (R8) on the emulator: it starts, the engine loads through JNA and UniFFI, and creating
# an identity reaches the recovery-phrase screen. R8 renaming a class the bindings look up by name would crash here.
# Signed with a throwaway key made by the workflow; replaces the debug build, so it runs after ci-emulator.sh.
set -u
APK=${1:-apps/android/app/build/outputs/apk/release/app-release.apk}
OUT=apps/android/build/e2e; mkdir -p "$OUT"
fail() { echo "RELEASE TEST FAILED: $*"; adb logcat -d -b crash > "$OUT/release-crash.log" 2>&1; adb logcat -d | grep -E "app.hush|AndroidRuntime|uniffi|jna" | tail -200 > "$OUT/release-logcat.log"; exit 1; }

dump() { adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1; adb shell cat /sdcard/ui.xml 2>/dev/null; }
# Centre of the first node whose text (or a child's) is $1.
tap_text() {
  local xy
  xy=$(dump | python3 -c '
import sys, re, xml.etree.ElementTree as ET
want = sys.argv[1]; root = ET.fromstring(sys.stdin.read())
for n in root.iter("node"):
    if n.get("text") == want:
        a, b, c, d = map(int, re.findall(r"\d+", n.get("bounds")))
        print((a + c) // 2, (b + d) // 2); break
' "$1")
  [ -n "$xy" ] || return 1
  adb shell input tap $xy
}
wait_text() { for _ in $(seq 1 "${2:-30}"); do dump | grep -q "text=\"$1\"" && return 0; sleep 1; done; return 1; }

adb uninstall app.hush >/dev/null 2>&1 || true
adb install -r "$APK" || fail "install"
adb logcat -c
adb shell am start -W -n app.hush/.MainActivity >/dev/null || fail "start"
wait_text "Create identity" 40 || fail "the first-run screen did not appear"
sleep 2
adb shell pidof app.hush >/dev/null || fail "the app is not running"
echo "ok   release build starts and shows the first-run screen"

tap_text "Identity name" || fail "no identity name field"
sleep 1; adb shell input text Alex; sleep 1
adb shell input keyevent 111   # Escape: close the keyboard so the button is on screen
tap_text "Create identity" || fail "no Create identity button"
wait_text "Recovery phrase" 60 || fail "creating an identity did not reach the recovery phrase"
adb shell pidof app.hush >/dev/null || fail "the app died after creating the identity"
adb logcat -d -b crash | grep -q "app.hush" && fail "a crash was logged"
echo "ok   the engine runs in the minified build: an identity was created and the phrase is shown"
echo "RELEASE OK"
