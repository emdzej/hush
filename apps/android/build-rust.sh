#!/usr/bin/env bash
# Build the Rust engine for Android and generate the Kotlin bindings.
#
#   ./build-rust.sh              arm64-v8a + x86_64 (emulator)
#
# Requires: the Android NDK (ANDROID_NDK_HOME), cargo-ndk, and
#   rustup target add aarch64-linux-android x86_64-linux-android
# SQLCipher is built from source with vendored OpenSSL; encryption is not weakened for mobile.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT="$PWD/apps/android/app/src/main"

cargo ndk -t arm64-v8a -t x86_64 -P 26 -o "$OUT/jniLibs" build -p hush-ffi --lib --release

echo "==> Kotlin bindings"
rm -rf "$OUT/java/uniffi" 
cargo run -q -p hush-ffi --bin uniffi-bindgen -- generate \
  --library target/x86_64-linux-android/release/libhush_ffi.so \
  --language kotlin --out-dir "$OUT/java"
# UniFFI emits `val message` in the error class, which clashes with Throwable.message in Kotlin
# (the Rust field is named `message`, and iOS depends on that name). Make it an override instead.
python3 - "$OUT/java/uniffi/hush_ffi/hush_ffi.kt" <<'PY'
import re, sys
p = sys.argv[1]
s = open(p).read()
pat = re.compile(r"class Failed\(\s*val `message`: kotlin\.String\s*\) : HushException\(\) \{.*?\n    \}", re.S)
s, n = pat.subn("class Failed(override val `message`: kotlin.String) : HushException()", s)
assert n == 1, "could not patch HushException.Failed"
open(p, "w").write(s)
PY
echo "done: $OUT/jniLibs and $OUT/java/uniffi"
