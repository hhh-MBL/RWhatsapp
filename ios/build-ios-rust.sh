#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
OUT_DIR="$SCRIPT_DIR/Frameworks"
GEN_DIR="$SCRIPT_DIR/Generated"

mkdir -p "$OUT_DIR" "$GEN_DIR"

rustup target add aarch64-apple-ios

cd "$REPO_ROOT"

echo "Building rwhatsapp-android-ffi (release) for iOS device..."
cargo build --release --target aarch64-apple-ios -p rwhatsapp-android-ffi --lib

echo "Generating Swift UniFFI bindings..."
# Generate Swift bindings from the static library
cargo run -p rwhatsapp-android-ffi --bin uniffi-bindgen -- \
  generate --library "target/aarch64-apple-ios/release/librwhatsapp_android_ffi.a" \
  --language swift \
  --out-dir "$GEN_DIR"

# Prepare headers + modulemap for XCFramework
rm -rf "$OUT_DIR/RWhatsappAndroidFFI.xcframework" "$SCRIPT_DIR/.headers"
mkdir -p "$SCRIPT_DIR/.headers"
cp "$GEN_DIR"/*.h "$SCRIPT_DIR/.headers/"
cp "$GEN_DIR"/*.modulemap "$SCRIPT_DIR/.headers/module.modulemap"

# Only build device slice unless SIM=1 is set (cuts CI time in half!)
if [[ "${SIM:-0}" == "1" ]]; then
  rustup target add aarch64-apple-ios-sim
  cargo build --release --target aarch64-apple-ios-sim -p rwhatsapp-android-ffi --lib
  xcodebuild -create-xcframework \
    -library "target/aarch64-apple-ios/release/librwhatsapp_android_ffi.a" \
    -headers "$SCRIPT_DIR/.headers" \
    -library "target/aarch64-apple-ios-sim/release/librwhatsapp_android_ffi.a" \
    -headers "$SCRIPT_DIR/.headers" \
    -output "$OUT_DIR/RWhatsappAndroidFFI.xcframework"
else
  xcodebuild -create-xcframework \
    -library "target/aarch64-apple-ios/release/librwhatsapp_android_ffi.a" \
    -headers "$SCRIPT_DIR/.headers" \
    -output "$OUT_DIR/RWhatsappAndroidFFI.xcframework"
fi

echo "Done: $OUT_DIR/RWhatsappAndroidFFI.xcframework"
