#!/bin/bash
# Build Hush.app: the menu-bar app plus the hushd daemon and hush CLI from the Rust build.
#
#   ./build-app.sh                       builds hushd and hush (cargo --release) and bundles them
#   HUSH_BIN_DIR=/path ./build-app.sh    take hushd and hush from another directory
#   OUT=dist ./build-app.sh              write dist/Hush.app (default: build/Hush.app)
set -euo pipefail
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
OUT="${OUT:-build}"
APP="$OUT/Hush.app"
BIN_DIR="${HUSH_BIN_DIR:-$ROOT/target/release}"
VERSION="${VERSION:-0.1.0}"

# Always rebuild the engine so the bundle never ships a stale hushd (cargo is a no-op when up to date).
if [ -z "${HUSH_BIN_DIR:-}" ]; then
  (cd "$ROOT" && cargo build --release -p hush-daemon -p hush-cli)
fi

swift build -c release
SWIFT_BIN="$(swift build -c release --show-bin-path)/HushMac"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$SWIFT_BIN" "$APP/Contents/MacOS/HushMac"

for b in hushd hush; do
  if [ -x "$BIN_DIR/$b" ]; then
    cp "$BIN_DIR/$b" "$APP/Contents/MacOS/$b"
  else
    echo "note: $BIN_DIR/$b not found; build it with 'cargo build --release' and re-run, or put hushd on PATH" >&2
  fi
done

# Translations: the String Catalog compiled to .lproj tables (Xcode does this for the Xcode-built app).
xcrun xcstringstool compile App/Localizable.xcstrings --output-directory "$APP/Contents/Resources"

# Icon: iconset from the 1024 px master.
ICON_SRC="$ROOT/assets/brand/icon-1024.png"
if [ -f "$ICON_SRC" ]; then
  SET="$(mktemp -d)/Hush.iconset"
  mkdir -p "$SET"
  for s in 16 32 128 256 512; do
    sips -z $s $s "$ICON_SRC" --out "$SET/icon_${s}x${s}.png" >/dev/null
    sips -z $((s * 2)) $((s * 2)) "$ICON_SRC" --out "$SET/icon_${s}x${s}@2x.png" >/dev/null
  done
  iconutil -c icns "$SET" -o "$APP/Contents/Resources/Hush.icns"
  rm -rf "$(dirname "$SET")"
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>app.hush.mac</string>
  <key>CFBundleName</key><string>Hush</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>Hush</string>
  <key>CFBundleExecutable</key><string>HushMac</string>
  <key>CFBundleIconFile</key><string>Hush</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>Hush. Copy here. Paste there. Tell no one.</string>
</dict>
</plist>
PLIST

# Ad-hoc signature: enough to run locally. Distribution needs a Developer ID and notarisation.
# Signing: ad-hoc by default; CODESIGN_IDENTITY="Apple Development: Your Name (ID)" signs with a real
# identity. A stable identity matters: macOS ties the Accessibility permission to the signature.
SIGN_ID="${CODESIGN_IDENTITY:--}"
for bin in "$APP/Contents/MacOS"/*; do
  codesign --force --sign "$SIGN_ID" "$bin"
done
codesign --force --sign "$SIGN_ID" "$APP"
codesign --verify --deep --strict "$APP"
echo "built $APP"
