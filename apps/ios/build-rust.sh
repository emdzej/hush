#!/usr/bin/env bash
# Build the Rust engine for iOS, generate the Swift bindings and package them as HushFFI.xcframework.
#
#   ./build-rust.sh            simulator (arm64) + device (arm64)
#   ./build-rust.sh --sim      simulator only (faster)
#
# Requires rustup's toolchain with the iOS targets:
#   rustup target add aarch64-apple-ios aarch64-apple-ios-sim
# Homebrew's Rust has no iOS standard library, so we pin rustup's toolchain explicitly.
set -euo pipefail
cd "$(dirname "$0")/../.."
ROOT=$PWD
OUT="$ROOT/apps/ios"

RUSTC_BIN="$(rustup which rustc)"
export RUSTC="$RUSTC_BIN"
export PATH="$(dirname "$RUSTC_BIN"):$PATH"
export IPHONEOS_DEPLOYMENT_TARGET=17.0   # also picked up by cc/OpenSSL when cross-compiling SQLCipher

TARGETS=(aarch64-apple-ios-sim)
[[ "${1:-}" == "--sim" ]] || TARGETS+=(aarch64-apple-ios)

for t in "${TARGETS[@]}"; do
  echo "==> cargo build --target $t"
  cargo build -p hush-ffi --lib --release --target "$t"
done

echo "==> Swift bindings"
rm -rf "$OUT/Generated" && mkdir -p "$OUT/Generated"
cargo run -q -p hush-ffi --bin uniffi-bindgen -- generate \
  --library "target/aarch64-apple-ios-sim/release/libhush_ffi.a" \
  --language swift --out-dir "$OUT/Generated"

# xcframework headers: the C header plus a module map named module.modulemap
HDR="$OUT/Generated/headers"
mkdir -p "$HDR"
cp "$OUT/Generated/hush_ffiFFI.h" "$HDR/"
cp "$OUT/Generated/hush_ffiFFI.modulemap" "$HDR/module.modulemap"

echo "==> xcframework"
rm -rf "$OUT/HushFFI.xcframework"
ARGS=()
for t in "${TARGETS[@]}"; do
  ARGS+=(-library "target/$t/release/libhush_ffi.a" -headers "$HDR")
done
xcodebuild -create-xcframework "${ARGS[@]}" -output "$OUT/HushFFI.xcframework"
echo "done: $OUT/HushFFI.xcframework and $OUT/Generated/hush_ffi.swift"
