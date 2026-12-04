#!/bin/bash
# Build Hush.app with Xcode: the menu-bar app, its AutoFill and Share extensions, and the hushd daemon and hush CLI
# from the Rust build, signed with the team in project.yml.
#
#   ./build-app.sh                       build/Hush.app, signed (Xcode must be signed in to the team's account)
#   UNSIGNED=1 ./build-app.sh            ad-hoc signed, no team needed; the extensions will not load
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
[ -n "${UNSIGNED:-}" ] && SIGN=(CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= PROVISIONING_PROFILE_SPECIFIER=)
xcodebuild -project HushMacApp.xcodeproj -scheme Hush -configuration Release -derivedDataPath "$DD" \
  "${SIGN[@]}" build -quiet

rm -rf "$OUT/Hush.app"
mkdir -p "$OUT"
ditto "$DD/Build/Products/Release/Hush.app" "$OUT/Hush.app"
codesign --verify --deep --strict "$OUT/Hush.app"
echo "built $OUT/Hush.app"
