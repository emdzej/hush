#!/usr/bin/env bash
# CI only. Runs on a GitHub runner with an emulator already booted (reactivecircus/android-emulator-runner).
# Starts a real hushd on loopback-reachable 0.0.0.0:4433 (the emulator sees the host as 10.0.2.2), seeds it,
# runs the instrumented test, approves the join when the code the app shows matches `hush pending`, then
# checks what the phone created arrived on the host. Refuses to run outside CI.
set -euo pipefail
[[ "${CI:-}" == "true" ]] || { echo "refusing to run outside CI"; exit 2; }
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
OUT="$ROOT/apps/android/build/e2e"; mkdir -p "$OUT"
export HUSH_HOME="$OUT/host"; mkdir -p "$HUSH_HOME"
HUSHD="$ROOT/target/release/hushd"; HUSH="$ROOT/target/release/hush"
PIDS=()
cleanup() { for p in "${PIDS[@]:-}"; do [[ -n "$p" ]] && kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT

"$HUSHD" --data-dir "$HUSH_HOME" --name "CI host" --listen 0.0.0.0:4433 --no-mdns --no-clipboard --keystore file >"$OUT/hushd.log" 2>&1 &
PIDS+=($!)
for i in $(seq 1 30); do "$HUSH" status >/dev/null 2>&1 && break; sleep 1; done
"$HUSH" init --name "CI Home" > "$OUT/init.txt"
"$HUSH" previews on   # previews are off by default; the test reads the host's clip text before fetching it
printf 'Title,URL,Username,Password,Notes,OTPAuth\nExample Mail,https://mail.example.org,demo@example.org,demo-pass-1,,\n' > "$OUT/seed.csv"
"$HUSH" vault import "$OUT/seed.csv"; rm -f "$OUT/seed.csv"
python3 - "$OUT/pixel.png" <<'PY'
import struct, sys, zlib
w = h = 96
raw = b"".join(b"\x00" + b"".join(bytes((x * 255 // w, y * 255 // h, 160)) for x in range(w)) for y in range(h))
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
PY

# A fresh CI emulator is slow: the launcher often "isn't responding" just after boot, and that dialog (or the
# clipboard preview) takes focus and keeps it, which blocks clipboard reads and hides the app from later tests.
adb shell settings put global hide_error_dialogs 1 || true
adb shell device_config put systemui clipboard_overlay_enabled false || true
settle() {
  adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS >/dev/null 2>&1 || true
  adb shell input keyevent KEYCODE_HOME || true
  sleep 1
}
settle

adb logcat -c
adb shell pm list packages | grep -q app.hush
(adb shell am instrument -w -e class app.hush.EndToEndTest app.hush.test/androidx.test.runner.AndroidJUnitRunner >"$OUT/instrument.txt" 2>&1; echo done >"$OUT/instrument.done") &
PIDS+=($!)

# Wait for the code the app shows, compare it with what the host sees, then approve.
code=""
for i in $(seq 1 240); do
  code=$(adb logcat -d -s HushTest:I | sed -n 's/.*HUSH_JOIN_CODE=//p' | tail -1 | tr -d '\r')
  [[ -n "$code" ]] && break; [[ -f "$OUT/instrument.done" ]] && break; sleep 1
done
[[ -n "$code" ]] || { echo "the app never showed a join code"; cat "$OUT/instrument.txt"; exit 1; }
for i in $(seq 1 60); do "$HUSH" pending 2>/dev/null | grep -q "${code// /}\|$code" && break; sleep 1; done
"$HUSH" pending | tee "$OUT/pending.txt"
digits() { tr -dc '0-9' <<<"$1"; }
host_code=$("$HUSH" pending | grep -oE '[0-9]{3} ?[0-9]{3}' | head -1)
[[ "$(digits "$host_code")" == "$(digits "$code")" ]] || { echo "CODE MISMATCH: phone=$code host=$host_code"; exit 1; }
"$HUSH" approve "$host_code"
echo "approved after matching codes: $code"

# Give the phone a moment to connect, then announce clips from the host.
sleep 8
"$HUSH" send "hello from host"
"$HUSH" send --file "$OUT/pixel.png"

for i in $(seq 1 300); do [[ -f "$OUT/instrument.done" ]] && break; sleep 2; done
cat "$OUT/instrument.txt"
mkdir -p "$OUT/screens"; adb pull /sdcard/Android/data/app.hush/files/screens/. "$OUT/screens/" || true

# Polish: switch the app language, walk the tabs, screenshot.
PL=ok
settle
adb shell am instrument -w -e class app.hush.PolishTest app.hush.test/androidx.test.runner.AndroidJUnitRunner >"$OUT/instrument-polish.txt" 2>&1 || true
cat "$OUT/instrument-polish.txt"
grep -q "OK (1 test)" "$OUT/instrument-polish.txt" || PL=failed
adb pull /sdcard/Android/data/app.hush/files/screens/. "$OUT/screens/" || true
adb logcat -d > "$OUT/logcat.txt" || true
grep -q "OK (1 test)" "$OUT/instrument.txt" || { echo "INSTRUMENTED TEST FAILED"; exit 1; }

# Wi-Fi codes: the engine's code drawn as a picture and read back with the image reader.
WF=ok
settle
adb shell am instrument -w -e class app.hush.WifiTest app.hush.test/androidx.test.runner.AndroidJUnitRunner >"$OUT/instrument-wifi.txt" 2>&1 || true
cat "$OUT/instrument-wifi.txt"
grep -q "OK (2 tests)" "$OUT/instrument-wifi.txt" || WF=failed

# Saving typed logins: the service's save path against the real engine (required), then the system's Save sheet (reported).
SV=ok; SS=ok
settle
adb shell am instrument -w -e class app.hush.SaveLoginTest#engineSavesNewChangedAndSame app.hush.test/androidx.test.runner.AndroidJUnitRunner >"$OUT/instrument-save.txt" 2>&1 || true
cat "$OUT/instrument-save.txt"
grep -q "OK (1 test)" "$OUT/instrument-save.txt" || SV=failed
settle
adb shell am instrument -w -e class app.hush.SaveLoginTest#systemSheetOffersToSave app.hush.test/androidx.test.runner.AndroidJUnitRunner >"$OUT/instrument-save-sheet.txt" 2>&1 || true
cat "$OUT/instrument-save-sheet.txt"
grep -q "OK (1 test)" "$OUT/instrument-save-sheet.txt" || SS=failed

# Autofill. The picker (what the service points at) must work; the system dropdown is reported separately.
AF=ok; DD=ok
settle
adb shell am instrument -w -e class app.hush.AutofillTest#pickerAnswersAFillRequest app.hush.test/androidx.test.runner.AndroidJUnitRunner >"$OUT/instrument-autofill.txt" 2>&1 || true
cat "$OUT/instrument-autofill.txt"
grep -q "OK (1 test)" "$OUT/instrument-autofill.txt" || AF=failed
settle
adb shell am instrument -w -e class app.hush.AutofillTest#dropdownOffersHush app.hush.test/androidx.test.runner.AndroidJUnitRunner >"$OUT/instrument-dropdown.txt" 2>&1 || true
cat "$OUT/instrument-dropdown.txt"
grep -q "OK (1 test)" "$OUT/instrument-dropdown.txt" || DD=failed
adb pull /sdcard/Android/data/app.hush/files/screens/. "$OUT/screens/" || true
adb logcat -d > "$OUT/logcat.txt" || true

# The password the phone created must have reached the host.
"$HUSH" vault list | tee "$OUT/host-vault.txt"
grep -q "Phone Made" "$OUT/host-vault.txt" || { echo "phone-made entry did not sync to host"; exit 1; }
# Its one-time code reached the host intact: the host computes a 6-digit code from the synced secret.
"$HUSH" vault code "Phone Made" | tee "$OUT/host-code.txt"
grep -Eq '[0-9]{3} ?[0-9]{3}' "$OUT/host-code.txt" || { echo "host could not compute the phone-made entry's one-time code"; exit 1; }
# The Wi-Fi network the phone created reached the host intact, and the host can draw its join code.
"$HUSH" vault get "Phone Net" | tee "$OUT/host-wifi.txt"
grep -q "Wi-Fi:    Phone Net" "$OUT/host-wifi.txt" && grep -q "password: phone-wifi-pass" "$OUT/host-wifi.txt" || { echo "the phone-made Wi-Fi network did not sync to host"; exit 1; }
"$HUSH" wifi qr "Phone Net" | grep -q "Phone Net  (WPA)" || { echo "host cannot make the QR code for the phone-made network"; exit 1; }
# The logins the phone saved reached the host: a new one, the changed password, and an app saved by its package.
"$HUSH" vault list | tee "$OUT/host-saved.txt"
grep -q "saves.example.org" "$OUT/host-saved.txt" || { echo "the login saved on the phone did not sync to host"; exit 1; }
"$HUSH" vault get "saver@example.org" -p 2>&1 | tee "$OUT/host-saved-pass.txt" | grep -q "saved-pass-2" || { echo "the changed password did not reach the host"; exit 1; }
grep -q "Example Shop" "$OUT/host-saved.txt" || { echo "the app login saved by package did not sync to host"; exit 1; }
echo "E2E OK (autofill picker: $AF, autofill system dropdown: $DD, polish: $PL, wifi codes: $WF, save to Hush: $SV, system save sheet: $SS)"
[ "$AF" = ok ] || { echo "AUTOFILL TEST FAILED"; exit 1; }
[ "$PL" = ok ] || { echo "POLISH TEST FAILED"; exit 1; }
[ "$WF" = ok ] || { echo "WIFI TEST FAILED"; exit 1; }
[ "$SV" = ok ] || { echo "SAVE LOGIN TEST FAILED"; exit 1; }
