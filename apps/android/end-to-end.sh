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
./gradlew --no-daemon assembleRelease assembleJourney assembleJourneyAndroidTest -Pom.server="$server" || exit 1

adb shell screenrecord --bit-rate 4000000 /sdcard/end-to-end.mp4 &
recorder=$!

./gradlew --no-daemon connectedJourneyAndroidTest -Pom.server="$server" \
    -Pandroid.testInstrumentationRunnerArguments.secret="$secret"
result=$?

# Asked to stop, the recorder finishes writing the file.
# The build people install, shrunk, is opened too (ADR 0064): it must start,
# load the shared core and show its first screen. The tests above cannot run
# inside it.
opened=1
adb uninstall co.devia.om >/dev/null 2>&1
if adb install -r app/build/outputs/apk/release/app-release.apk >/dev/null; then
    adb shell am start -W -n co.devia.om/.MainActivity >/dev/null
    # The screen is read a few times: a slow emulator may not have drawn it
    # yet, and reading fails while something on it still moves.
    for attempt in 1 2 3 4 5; do
        sleep 6
        adb shell rm -f /sdcard/first-screen.xml
        read_as="$(adb shell uiautomator dump /sdcard/first-screen.xml 2>&1)"
        running="$(adb shell pidof co.devia.om)"
        if [ -n "$running" ] && adb shell cat /sdcard/first-screen.xml 2>/dev/null | grep -q "Sign In"; then
            opened=0
            break
        fi
        # Said each time, so that a failure tells which of the two it was.
        echo "Look $attempt at the shrunk build: running=${running:-no}; reading the screen said: $read_as"
    done
fi
echo "The shrunk build opened on its first screen: $([ "$opened" -eq 0 ] && echo yes || echo no)"
if [ "$opened" -ne 0 ] && [ "$result" -eq 0 ]; then
    result=1
fi
adb shell pkill -INT screenrecord
wait "$recorder"
sleep 2
adb pull /sdcard/end-to-end.mp4 "$video/end-to-end-android.mp4"

# Why, when the tests fail: what they said, and what the phone logged.

# A run in which no test ran is not a pass: the runner calls it one.
results=app/build/outputs/androidTest-results/connected/journey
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
    cat "$results"/*.xml 2>/dev/null
    # Why a process died, which is kept apart from the rest of the log.
    adb logcat -d -b crash | tail -n 120
    adb logcat -d -t 20000 | grep -E "AndroidRuntime|TestRunner|F DEBUG|Abort message|om_core|jna|FATAL" | head -n 150
fi

exit "$result"
