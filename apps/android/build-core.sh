#!/bin/sh
# Compiles the shared core for Android and writes the Kotlin code that calls
# it. Run by Gradle before each build; safe to run by hand.
#
# Needs: Rust with the two Android targets (rustup target add
# aarch64-linux-android x86_64-linux-android) and the Android NDK, found
# through ANDROID_NDK_HOME or as the newest one inside the Android SDK.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
core="$here/../../core"

sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
ndk="${ANDROID_NDK_HOME:-$(ls -d "$sdk"/ndk/* | sort -V | tail -1)}"
tools=$(ls -d "$ndk"/toolchains/llvm/prebuilt/*/bin | head -1)

# Each build runs inside the core's folder, so that the Rust version pinned
# there is the one used. Phones (arm64-v8a) and the emulator CI uses (x86_64). 29 is the oldest
# Android the app runs on, as in app/build.gradle.kts.
for pair in aarch64-linux-android:arm64-v8a x86_64-linux-android:x86_64; do
    target=${pair%%:*}
    abi=${pair##*:}
    name=$(echo "$target" | tr '[:lower:]-' '[:upper:]_')
    lower=$(echo "$target" | tr '-' '_')
    env "CARGO_TARGET_${name}_LINKER=$tools/${target}29-clang" \
        "CC_${lower}=$tools/${target}29-clang" \
        "AR_${lower}=$tools/llvm-ar" \
        ANDROID_NDK_HOME="$ndk" \
        sh -c 'cd "$1" && cargo build --locked --release --lib --target "$2"' sh "$core" "$target"
    mkdir -p "$here/app/src/main/jniLibs/$abi"
    cp "$core/target/$target/release/libom_core.so" "$here/app/src/main/jniLibs/$abi/"
done

out="$here/app/src/core/kotlin"
rm -rf "$out"
# Run from the generator's folder, so that the Rust version pinned there is
# the one used.
cd "$core/bindgen"
cargo run --locked -- generate \
    "$core/target/aarch64-linux-android/release/libom_core.so" \
    --config "$core/uniffi.toml" \
    --language kotlin --no-format --out-dir "$out"
