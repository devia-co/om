#!/bin/sh
# Builds the shared core (../../core, Rust) for the Mac and writes the Swift
# code that calls it, where the OmCore package expects both (ADR 0048):
#
#   OmCore/Rust/OmCoreFFI.xcframework   the core itself, compiled
#   OmCore/Sources/OmRust/om_core.swift what Swift calls, written by UniFFI
#
# Neither is kept in the repository. Run this before building or testing the
# app, and again after the core changes.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
core="$here/../../core"
target=aarch64-apple-darwin
made="$core/target/$target/release"
out="$here/OmCore/Rust"

# The oldest macOS the app runs on, so that the linker does not warn that
# the core was built for a newer one.
(cd "$core" && MACOSX_DEPLOYMENT_TARGET=26.0 cargo build --locked --release --lib --target "$target")

work="$out/generated"
rm -rf "$out" "$here/OmCore/Sources/OmRust"
mkdir -p "$work" "$here/OmCore/Sources/OmRust"
(cd "$core/bindgen" && cargo run --locked -- generate "$made/libom_core.a" \
    --config "$core/uniffi.toml" --language swift --no-format --out-dir "$work")

# The header and its module map go with the library; the Swift goes to a
# target of its own, compiled with the app.
mkdir -p "$work/headers"
mv "$work/om_coreFFI.h" "$work/headers/"
mv "$work/om_coreFFI.modulemap" "$work/headers/module.modulemap"
mv "$work/om_core.swift" "$here/OmCore/Sources/OmRust/"
xcodebuild -create-xcframework -library "$made/libom_core.a" -headers "$work/headers" \
    -output "$out/OmCoreFFI.xcframework" >/dev/null
rm -rf "$work"
