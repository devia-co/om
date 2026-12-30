#!/bin/sh
# Runs the end-to-end tests on the phone or emulator that is connected, and
# records its screen, pass or fail (ADR 0008).
#
#   end-to-end.sh <server, as the device reaches it> <authenticator secret> <folder for the video>
#
# The server is the one `cargo run --example test-server` starts in core/.
set -u
server=$1
secret=$2
video=$3
cd "$(dirname "$0")"
mkdir -p "$video"

# Built first, so that the recording, which Android cuts at three minutes,
# holds the tests and not the build.
./gradlew --no-daemon assembleRelease assembleReleaseAndroidTest -Pom.server="$server" || exit 1

adb shell screenrecord --bit-rate 4000000 /sdcard/end-to-end.mp4 &
recorder=$!

./gradlew --no-daemon connectedReleaseAndroidTest -Pom.server="$server" \
    -Pandroid.testInstrumentationRunnerArguments.secret="$secret"
result=$?

# Asked to stop, the recorder finishes writing the file.
adb shell pkill -INT screenrecord
wait "$recorder"
sleep 2
adb pull /sdcard/end-to-end.mp4 "$video/end-to-end-android.mp4"

# Why, when the tests fail: what they said, and what the phone logged.
if [ "$result" -ne 0 ]; then
    cat app/build/outputs/androidTest-results/connected/release/*.xml 2>/dev/null
    adb logcat -d -t 5000 | grep -E "AndroidRuntime|TestRunner|F DEBUG|Abort message|om_core|jna|FATAL" | head -n 150
fi

exit "$result"
