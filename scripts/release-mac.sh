#!/bin/bash
# Build the team-signed macOS app on this Mac and attach it to a GitHub release (made by the release workflow).
# CI has no signing identity yet, so this is how the signed build, with its AutoFill and Share extensions, ships.
#
#   scripts/release-mac.sh v0.1.0
#
# Needs Xcode signed in to the team in apps/macos/project.yml, and gh logged in. The app is signed with an Apple
# Development certificate: it runs on Macs registered to the team. Developer ID signing and notarisation, for
# everyone else, are still to do.
set -euo pipefail
TAG="${1:?usage: release-mac.sh <tag, e.g. v0.1.0>}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
gh release view "$TAG" >/dev/null || { echo "no release $TAG yet: push the tag and let the release workflow make it" >&2; exit 1; }

apps/macos/build-app.sh
OUT="$(mktemp -d)"
mkdir -p "$OUT/hush-macos"
ditto apps/macos/build/Hush.app "$OUT/hush-macos/Hush.app"
cp scripts/install/macos.sh "$OUT/hush-macos/install.sh"
ditto -c -k --keepParent "$OUT/hush-macos" "$OUT/hush-macos.zip"
(cd "$OUT" && shasum -a 256 hush-macos.zip > hush-macos.zip.sha256)
gh release upload "$TAG" "$OUT/hush-macos.zip" "$OUT/hush-macos.zip.sha256" --clobber
echo "uploaded the signed macOS app to $TAG"
