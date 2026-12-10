#!/bin/bash
# Build Hush.app with Xcode: the menu-bar app, its AutoFill and Share extensions, and the hushd daemon and hush CLI
# from the Rust build, signed with the team in project.yml.
#
#   ./build-app.sh                       build/Hush.app, signed (Xcode must be signed in to the team's account)
#   UNSIGNED=1 ./build-app.sh            ad-hoc signed, no team needed; the extensions will not load
#   DEVELOPER_ID=1 ./build-app.sh        signed with the team's Developer ID for distribution, then notarised and
#                                        stapled (notarytool keychain profile NOTARY_PROFILE, default "hush")
#   DEVELOPER_ID=1 NOTARIZE=0 ...        Developer ID signed, not notarised: for this Mac (the keychain recognises the
#                                        same signature as a notarised build, so it does not ask again)
#   APPSTORE=1 ./build-app.sh            archive for the Mac App Store and upload it to App Store Connect (Xcode
#                                        signed in to the team; APPSTORE_UPLOAD=0 exports a .pkg to $DD/appstore only)
#   HUSH_BIN_DIR=/path ./build-app.sh    take hushd and hush from another directory
#   OUT=dist ./build-app.sh              write dist/Hush.app
#
# `swift build` / `swift test` still work without Xcode for development; they do not make the bundle.
set -euo pipefail
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
OUT="${OUT:-build}"
DD="${DERIVED_DATA:-$ROOT/target/hush-mac-dd}"

# Always rebuild the engine so the bundle never ships a stale hushd (cargo is a no-op when up to date).
if [ -z "${HUSH_BIN_DIR:-}" ]; then
  (cd "$ROOT" && cargo build --release -p hush-daemon -p hush-cli)
fi
export HUSH_BIN_DIR="${HUSH_BIN_DIR:-$ROOT/target/release}"

xcodegen generate -q
SIGN=(-allowProvisioningUpdates -allowProvisioningDeviceRegistration)
# Unsigned (CI): Xcode does not sign; the bundle is signed ad hoc afterwards, without the App Group and AutoFill
# entitlements (they need the team), so the extensions are there but macOS will not load them.
[ -n "${UNSIGNED:-}" ] && SIGN=(CODE_SIGNING_ALLOWED=NO)
rm -rf "$OUT/Hush.app"
mkdir -p "$OUT"
if [ -n "${APPSTORE:-}" ]; then
  # The App Store build: the same sandboxed app, re-signed by Xcode for distribution. Upload answers nothing about
  # encryption: that is declared for each build in App Store Connect (SECURITY-REVIEW L36).
  ARCHIVE="$DD/Hush-appstore.xcarchive"; EXPORT="$DD/appstore"
  rm -rf "$ARCHIVE" "$EXPORT"
  xcodebuild -project HushMacApp.xcodeproj -scheme Hush -configuration Release -derivedDataPath "$DD" \
    "${SIGN[@]}" archive -archivePath "$ARCHIVE" -quiet
  DEST=upload; [ "${APPSTORE_UPLOAD:-1}" = 0 ] && DEST=export
  cat > "$DD/ExportOptions-appstore.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>$DEST</string>
  <key>signingStyle</key><string>automatic</string>
  <key>teamID</key><string>A2WT9CD8P3</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
PLIST
  xcodebuild -exportArchive -archivePath "$ARCHIVE" -exportPath "$EXPORT" \
    -exportOptionsPlist "$DD/ExportOptions-appstore.plist" "${SIGN[@]}"
  echo "App Store build: $([ "$DEST" = upload ] && echo uploaded || echo "$EXPORT")"
  exit 0
elif [ -n "${DEVELOPER_ID:-}" ]; then
  # Archive, then export for Developer ID: Xcode re-signs the app and both extensions with the Developer ID
  # certificate and fetches Developer ID provisioning profiles for the AutoFill and App Group entitlements.
  ARCHIVE="$DD/Hush.xcarchive"; EXPORT="$DD/export"
  rm -rf "$ARCHIVE" "$EXPORT"
  xcodebuild -project HushMacApp.xcodeproj -scheme Hush -configuration Release -derivedDataPath "$DD" \
    "${SIGN[@]}" archive -archivePath "$ARCHIVE" -quiet
  cat > "$DD/ExportOptions.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>method</key><string>developer-id</string>
  <key>signingStyle</key><string>automatic</string>
  <key>teamID</key><string>A2WT9CD8P3</string>
</dict></plist>
PLIST
  xcodebuild -exportArchive -archivePath "$ARCHIVE" -exportPath "$EXPORT" \
    -exportOptionsPlist "$DD/ExportOptions.plist" "${SIGN[@]}" -quiet
  ditto "$EXPORT/Hush.app" "$OUT/Hush.app"
else
  xcodebuild -project HushMacApp.xcodeproj -scheme Hush -configuration Release -derivedDataPath "$DD" \
    "${SIGN[@]}" build -quiet
  ditto "$DD/Build/Products/Release/Hush.app" "$OUT/Hush.app"
fi
if [ -n "${UNSIGNED:-}" ]; then
  for x in "$OUT/Hush.app/Contents/PlugIns/"*.appex "$OUT/Hush.app/Contents/MacOS/hushd" "$OUT/Hush.app/Contents/MacOS/hush"; do
    [ -e "$x" ] && codesign --force --options runtime --sign - "$x"
  done
  codesign --force --options runtime --sign - "$OUT/Hush.app"
fi
codesign --verify --deep --strict "$OUT/Hush.app"
if [ -n "${DEVELOPER_ID:-}" ] && [ "${NOTARIZE:-1}" != 0 ]; then
  # Notarise and staple, so Gatekeeper opens a downloaded copy without a prompt, offline too.
  ZIP="$DD/Hush-notarize.zip"
  ditto -c -k --keepParent "$OUT/Hush.app" "$ZIP"
  xcrun notarytool submit "$ZIP" --keychain-profile "${NOTARY_PROFILE:-hush}" --wait | tee "$DD/notary.txt"
  grep -q "status: Accepted" "$DD/notary.txt" || { echo "notarisation was not accepted (xcrun notarytool log <id>)" >&2; exit 1; }
  xcrun stapler staple "$OUT/Hush.app"
  spctl --assess --type execute -vv "$OUT/Hush.app"
fi
echo "built $OUT/Hush.app"
