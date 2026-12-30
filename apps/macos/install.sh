#!/bin/sh
# Builds the om app from this folder and puts it in Applications, replacing
# the one that is there. Run it after pulling changes to the app.
#
# The app is signed for this Mac only, with no Apple certificate. Each build
# therefore counts as a new app: macOS asks again for the microphone, and may
# ask for the login password before the app can read its saved session.
#
#   apps/macos/install.sh              installs into /Applications
#   OM_INSTALL_DIR=~/Applications apps/macos/install.sh
set -eu
cd "$(dirname "$0")"

destination="${OM_INSTALL_DIR:-/Applications}"

# Replacing an app that is open would cut off a recording in progress.
if pgrep -x Om >/dev/null; then
    echo "om is open. Quit it, then run this again." >&2
    exit 1
fi

build="$(mktemp -d)"
trap 'rm -rf "$build"' EXIT

echo "building…"
# The shared core first: the app is built on it.
./build-core.sh
# For this Mac's processor only. The shared core is built for Apple silicon
# alone, and a release build would otherwise also be made for Intel Macs and
# fail to find the core there.
xcodebuild build -quiet \
    -project Om.xcodeproj -scheme Om -configuration Release \
    -destination 'platform=macOS,arch=arm64' ARCHS=arm64 ONLY_ACTIVE_ARCH=YES \
    -derivedDataPath "$build"

mkdir -p "$destination"
rm -rf "$destination/Om.app"
# ditto copies an app whole, keeping its signature.
ditto "$build/Build/Products/Release/Om.app" "$destination/Om.app"
echo "installed: $destination/Om.app"
