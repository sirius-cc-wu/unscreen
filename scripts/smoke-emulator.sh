#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 1 ]; then
    echo "Usage: $0 <path-to-apk>"
    exit 1
fi

APK_PATH="$1"
if [ ! -f "$APK_PATH" ]; then
    echo "Error: APK not found at $APK_PATH"
    exit 1
fi

trap 'adb shell settings put global always_finish_activities 0 2>/dev/null || true' EXIT

echo "Configuring emulator with always_finish_activities=1 and rebooting..."
adb shell settings put global always_finish_activities 1
adb reboot
adb wait-for-device
while [ "$(adb shell getprop sys.boot_completed | tr -d '\r')" != "1" ]; do
    sleep 1
done

echo "Installing APK: $APK_PATH"
adb install -r -g "$APK_PATH"
echo "Setting com.unscreen/.MainActivity as default HOME activity..."
adb shell cmd package set-home-activity com.unscreen/.MainActivity

echo "Configuring logcat..."
adb logcat -G 16M
adb logcat -c

echo "Launching com.unscreen/.MainActivity..."
adb shell am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n com.unscreen/.MainActivity
PID1=$(adb shell pidof -s com.unscreen 2>/dev/null | tr -d '\r' || true)
[ -n "$PID1" ] || { echo "Failed to get PID1!"; exit 1; }
echo "Initial PID: $PID1"

echo "Verifying UI renders in PID1..."
RENDERED=0
for i in $(seq 1 15); do
    adb shell rm -f /sdcard/window_dump.xml
    adb shell uiautomator dump /sdcard/window_dump.xml >/dev/null 2>&1 || true
    adb exec-out cat /sdcard/window_dump.xml > /tmp/window_dump1.xml 2>/dev/null || true
    if grep -q "View History" /tmp/window_dump1.xml; then
        RENDERED=1
        break
    fi
    sleep 1
done
[ "$RENDERED" = "1" ] || { echo "UI failed to render in PID1!"; exit 1; }

echo "Pressing HOME..."
adb shell input keyevent KEYCODE_HOME
sleep 1
CURRENT_PID=$(adb shell pidof -s com.unscreen 2>/dev/null | tr -d '\r' || true)
[ "$CURRENT_PID" = "$PID1" ] || { echo "PID changed after HOME key!"; exit 1; }

echo "Backgrounding com.unscreen via Settings under always_finish_activities=1..."
adb shell am start -W -a android.settings.SETTINGS
sleep 1

echo "Relaunching app to trigger R6 restart branch..."
adb shell am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n com.unscreen/.MainActivity
PID2=""
for i in $(seq 1 15); do
    P=$(adb shell pidof com.unscreen 2>/dev/null | tr -d '\r' || true)
    for tok in $P; do
        if [ "$tok" != "$PID1" ]; then
            PID2="$tok"
            break 2
        fi
    done
    sleep 0.5
done
[ -n "$PID2" ] || { echo "Process did not cleanly restart under always_finish_activities!"; exit 1; }
echo "Restarted PID: $PID2"

echo "Checking logcat for R6 audit marker..."
adb logcat -d > /tmp/logcat_test.txt
grep -q "R6_RESTART" /tmp/logcat_test.txt || { echo "R6_RESTART marker not logged!"; exit 1; }
if grep -iE "FATAL EXCEPTION|fatal signal|JNI DETECTED ERROR|panicked" /tmp/logcat_test.txt; then
    echo "Fatal error detected in logcat!"
    exit 1
fi

echo "Verifying UI renders cleanly in PID2..."
RENDERED2=0
for i in $(seq 1 15); do
    adb shell rm -f /sdcard/window_dump.xml
    adb shell uiautomator dump /sdcard/window_dump.xml >/dev/null 2>&1 || true
    adb exec-out cat /sdcard/window_dump.xml > /tmp/window_dump2.xml 2>/dev/null || true
    if grep -q "View History" /tmp/window_dump2.xml; then
        RENDERED2=1
        break
    fi
    sleep 1
done
[ "$RENDERED2" = "1" ] || { echo "UI failed to render in PID2!"; exit 1; }

echo "Smoke test passed successfully."
