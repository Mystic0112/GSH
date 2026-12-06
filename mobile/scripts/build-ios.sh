#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
root="$PWD"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
ios="$root/mobile/ios"
staging="$(mktemp -d)"
trap 'rm -rf -- "$staging"' EXIT

for target in aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios; do
    cargo build --release --lib -p gsh-mobile-core --target "$target"
done

name=libgsh_mobile_core.a
device="$CARGO_TARGET_DIR/aarch64-apple-ios/release/$name"
sim_arm="$CARGO_TARGET_DIR/aarch64-apple-ios-sim/release/$name"
sim_x86="$CARGO_TARGET_DIR/x86_64-apple-ios/release/$name"
xcrun lipo -create "$sim_arm" "$sim_x86" -output "$staging/$name"

cargo run --release -p gsh-mobile-core --features bindgen --bin uniffi-bindgen -- \
    generate --no-format --language swift --out-dir "$staging/swift" "$device"

mkdir -p "$staging/headers"
cp "$staging/swift/GshCoreFFI.h" "$staging/headers/"
cp "$staging/swift/GshCoreFFI.modulemap" "$staging/headers/module.modulemap"
xcodebuild -create-xcframework \
    -library "$device" -headers "$staging/headers" \
    -library "$staging/$name" -headers "$staging/headers" \
    -output "$staging/GshCore.xcframework"

mkdir -p "$ios/Sources/GshCoreFFI"
cp "$staging/swift/GshCore.swift" "$ios/Sources/GshCoreFFI/"
rm -rf -- "$ios/GshCore.xcframework"
mv "$staging/GshCore.xcframework" "$ios/"
