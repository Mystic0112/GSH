#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
root="$PWD"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
app_src="$root/mobile/android/app/src/main"
staging="$(mktemp -d)"
trap 'rm -rf -- "$staging"' EXIT

cargo ndk --platform 26 \
    -t arm64-v8a -t armeabi-v7a -t x86_64 -o "$staging/jniLibs" \
    build --release --lib -p gsh-mobile-core

cargo run --release -p gsh-mobile-core --features bindgen --bin uniffi-bindgen -- \
    generate --no-format --language kotlin --out-dir "$staging/kotlin" \
    "$staging/jniLibs/arm64-v8a/libgsh_mobile_core.so"

for abi in arm64-v8a armeabi-v7a x86_64; do
    install -d "$app_src/jniLibs/$abi"
    install -m 644 "$staging/jniLibs/$abi/libgsh_mobile_core.so" "$app_src/jniLibs/$abi/"
done
install -d "$app_src/java/uniffi"
cp -R "$staging/kotlin/uniffi/." "$app_src/java/uniffi/"
