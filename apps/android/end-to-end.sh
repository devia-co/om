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

# A run in which no test ran is not a pass: the runner calls it one.
results=app/build/outputs/androidTest-results/connected/release
ran=$(cat "$results"/*.xml 2>/dev/null | grep -o '<testsuite [^>]*' | grep -o ' tests="[0-9]*"' | tr -dc '0-9\n' | paste -sd+ - | bc)
echo "Tests that ran: ${ran:-0}"
# A test process that dies before its first test is written down as one
# failed test, and the build still says it passed.
failed=$(cat "$results"/*.xml 2>/dev/null | grep -c '<failure')
echo "Tests that failed: ${failed:-0}"
if [ "$result" -eq 0 ] && [ "${failed:-0}" -gt 0 ]; then
    echo "A test failed. That is a failure, whatever the build says."
    result=1
fi
if [ "$result" -eq 0 ] && [ "${ran:-0}" -lt 1 ]; then
    echo "No test ran. That is a failure, whatever the build says."
    result=1
fi

if [ "$result" -ne 0 ]; then
    cat app/build/outputs/androidTest-results/connected/release/*.xml 2>/dev/null
    # Why a process died, which is kept apart from the rest of the log.
    adb logcat -d -b crash | tail -n 120
    adb logcat -d -t 20000 | grep -E "AndroidRuntime|TestRunner|F DEBUG|Abort message|om_core|jna|FATAL" | head -n 150
fi

exit "$result"
