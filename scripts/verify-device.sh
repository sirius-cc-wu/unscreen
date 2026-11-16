#!/usr/bin/env bash
set -euo pipefail

PKG="com.unscreen"
ACTIVITY="com.unscreen/.MainActivity"
ARTIFACT_ROOT="${UNSCREEN_VERIFY_DIR:-target/verification/artifacts}"

usage() {
    cat <<'EOF'
Usage: scripts/verify-device.sh <command> [args...]

Commands:
  doctor                        Verify USB/emulator adb connection, unlocked screen, and installed app
  launch                        Force-stop and launch com.unscreen/.MainActivity, waiting for WebView mount
  snapshot <surface-id>         Capture uiautomator XML, screenshot PNG, and logcat into artifacts dir
  tap-text <exact-text>         Find node by exact text in uiautomator XML and tap its center
  wait-text <exact-text> [sec]  Poll uiautomator XML until exact text appears (default 15s)
  pause-resume                  Send KEYCODE_HOME (onPause/onStop), wait 2s, and resume MainActivity
  prove-lifecycle               End-to-end proof: fresh launch -> active timer -> onPause/onResume -> verify tick + onclick
EOF
}

require_adb() {
    local count
    count=$(adb devices | awk 'NR>1 && $2=="device" {c++} END {print c+0}')
    if [ "$count" -lt 1 ]; then
        echo "DOCTOR FAIL: no authorized adb device attached" >&2
        adb devices >&2
        exit 1
    fi
}

dump_ui() {
    local out_xml="$1"
    adb shell rm -f /sdcard/unscreen_ui.xml
    adb shell uiautomator dump /sdcard/unscreen_ui.xml >/dev/null 2>&1 || true
    adb exec-out cat /sdcard/unscreen_ui.xml > "$out_xml" 2>/dev/null || true
}

cmd_doctor() {
    require_adb
    local ver keyguard
    ver=$(adb shell dumpsys package "$PKG" | grep -E "versionCode|versionName" | tr '\n' ' ' | sed 's/  */ /g')
    if [ -z "$ver" ]; then
        echo "DOCTOR FAIL: $PKG is not installed" >&2
        exit 1
    fi
    keyguard=$(adb shell dumpsys window | grep -m1 "isKeyguardShowing=" | tr -d '\r' | sed 's/.*isKeyguardShowing=//')
    if [ "$keyguard" = "true" ]; then
        echo "DOCTOR FAIL: device screen is locked (isKeyguardShowing=true)" >&2
        exit 1
    fi
    echo "DOCTOR OK: $PKG ($ver), screen unlocked"
}

cmd_launch() {
    require_adb
    adb logcat -c
    adb shell am force-stop "$PKG"
    adb shell am start -W -n "$ACTIVITY" >/dev/null
    local tmp_xml="/tmp/unscreen_launch_ui.xml"
    for _ in $(seq 1 20); do
        dump_ui "$tmp_xml"
        if grep -qE 'text="(UNSCREEN|TARGET:|Focus Complete)"' "$tmp_xml"; then
            echo "LAUNCH OK: WebView mounted"
            return 0
        fi
        sleep 0.5
    done
    echo "LAUNCH FAIL: WebView UI did not mount within 10s" >&2
    return 1
}

cmd_snapshot() {
    local surface="${1:-default}"
    local dir="$ARTIFACT_ROOT/$surface"
    mkdir -p "$dir"
    dump_ui "$dir/ui.xml"
    adb exec-out screencap -p > "$dir/screen.png"
    local pid
    pid=$(adb shell pidof -s "$PKG" 2>/dev/null | tr -d '\r' || true)
    if [ -n "$pid" ]; then
        adb logcat -d --pid="$pid" | grep -v "AssetManager2" > "$dir/logcat.txt" || true
    fi
    echo "SNAPSHOT SAVED: $dir/{ui.xml,screen.png,logcat.txt}"
}

find_bounds_center() {
    local xml_file="$1"
    local label="$2"
    python3 - "$xml_file" "$label" <<'PY'
import re, sys, xml.etree.ElementTree as ET
xml_path, target = sys.argv[1], sys.argv[2]
try:
    tree = ET.parse(xml_path)
except Exception as e:
    sys.exit(2)
for node in tree.iter("node"):
    if node.attrib.get("text") == target:
        m = re.match(r"\[(\d+),(\d+)\]\[(\d+),(\d+)\]", node.attrib.get("bounds", ""))
        if m:
            x1, y1, x2, y2 = map(int, m.groups())
            if x2 > x1 and y2 > y1:
                print((x1 + x2) // 2, (y1 + y2) // 2)
                sys.exit(0)
sys.exit(1)
PY
}

cmd_tap_text() {
    local label="$1"
    local tmp_xml="/tmp/unscreen_tap_ui.xml"
    dump_ui "$tmp_xml"
    local coords
    if ! coords=$(find_bounds_center "$tmp_xml" "$label"); then
        echo "TAP FAIL: text=\"$label\" not found or has zero bounds" >&2
        return 1
    fi
    local x y
    read -r x y <<< "$coords"
    adb shell input tap "$x" "$y"
    echo "TAPPED \"$label\" at ($x, $y)"
}

cmd_wait_text() {
    local label="$1"
    local timeout="${2:-15}"
    local tmp_xml="/tmp/unscreen_wait_ui.xml"
    local tries=$((timeout * 2))
    for _ in $(seq 1 "$tries"); do
        dump_ui "$tmp_xml"
        if grep -qF "text=\"$label\"" "$tmp_xml"; then
            echo "FOUND \"$label\""
            return 0
        fi
        sleep 0.5
    done
    echo "WAIT FAIL: \"$label\" did not appear within ${timeout}s" >&2
    return 1
}

cmd_pause_resume() {
    require_adb
    adb shell input keyevent KEYCODE_HOME
    sleep 2
    adb shell am start -W -n "$ACTIVITY" >/dev/null
    sleep 2
    echo "PAUSE-RESUME COMPLETE"
}

extract_timer() {
    local xml_file="$1"
    python3 - "$xml_file" <<'PY'
import re, sys, xml.etree.ElementTree as ET
tree = ET.parse(sys.argv[1])
for node in tree.iter("node"):
    t = node.attrib.get("text", "")
    if re.fullmatch(r"\d{2}:\d{2}", t):
        print(t)
        sys.exit(0)
sys.exit(1)
PY
}

cmd_prove_lifecycle() {
    cmd_doctor
    cmd_launch

    local tmp_xml="/tmp/unscreen_prove_ui.xml"
    dump_ui "$tmp_xml"

    # Normalize to PresetPickerView if a previous session was active or completed
    if grep -qF 'text="Focus Complete"' "$tmp_xml"; then
        cmd_tap_text "Return"
        cmd_wait_text "UNSCREEN" 10
    fi
    dump_ui "$tmp_xml"
    if grep -qF 'text="UNSCREEN"' "$tmp_xml"; then
        cmd_tap_text "10m"
        cmd_wait_text "TARGET: 10M" 10
    fi

    cmd_snapshot "lifecycle-before-pause"
    local t_before1 t_before2
    t_before1=$(extract_timer "$ARTIFACT_ROOT/lifecycle-before-pause/ui.xml")
    sleep 2
    dump_ui "$tmp_xml"
    t_before2=$(extract_timer "$tmp_xml")
    if [ "$t_before1" = "$t_before2" ]; then
        echo "FAIL (pre-pause): timer did not tick ($t_before1 -> $t_before2)" >&2
        return 1
    fi
    echo "PRE-PAUSE OK: timer ticked ($t_before1 -> $t_before2)"

    cmd_pause_resume
    cmd_snapshot "lifecycle-after-resume-1"
    local t_after1 t_after2
    t_after1=$(extract_timer "$ARTIFACT_ROOT/lifecycle-after-resume-1/ui.xml")
    sleep 3
    cmd_snapshot "lifecycle-after-resume-2"
    t_after2=$(extract_timer "$ARTIFACT_ROOT/lifecycle-after-resume-2/ui.xml")

    local status=0
    if [ "$t_after1" = "$t_after2" ]; then
        echo "FAIL (post-resume): 1Hz timer froze at $t_after1 after onPause -> onResume" >&2
        status=1
    else
        echo "POST-RESUME TIMER OK: $t_after1 -> $t_after2"
    fi

    cmd_tap_text "All Apps"
    sleep 1
    cmd_snapshot "lifecycle-after-resume-tap"
    if grep -qF 'text="TARGET: 10M"' "$ARTIFACT_ROOT/lifecycle-after-resume-tap/ui.xml"; then
        echo "FAIL (post-resume): onclick(\"All Apps\") did not respond after onPause -> onResume" >&2
        status=1
    else
        echo "POST-RESUME ONCLICK OK: navigated away from ActiveSessionView"
    fi

    return "$status"
}

case "${1:-}" in
    doctor) cmd_doctor ;;
    launch) cmd_launch ;;
    snapshot) shift; cmd_snapshot "$@" ;;
    tap-text) shift; cmd_tap_text "$@" ;;
    wait-text) shift; cmd_wait_text "$@" ;;
    pause-resume) cmd_pause_resume ;;
    prove-lifecycle) cmd_prove_lifecycle ;;
    *) usage; exit 1 ;;
esac
