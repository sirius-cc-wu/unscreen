#!/usr/bin/env bash
set -euo pipefail

PKG="com.unscreen"
ACTIVITY="com.unscreen/.MainActivity"
ARTIFACT_ROOT="${UNSCREEN_VERIFY_DIR:-target/verification/artifacts}"
TMP_DIR="$(mktemp -d)"

cleanup() {
    rm -rf "$TMP_DIR"
    adb shell rm -f /sdcard/unscreen_ui.xml >/dev/null 2>&1 || true
}
trap cleanup EXIT

usage() {
    cat <<'EOF'
Usage: scripts/verify-device.sh <command> [args...]

Commands:
  doctor                        Verify adb device, unlocked screen, installed app, and FSI appop status
  launch                        Force-stop and launch com.unscreen/.MainActivity, waiting for WebView mount
  snapshot <surface-id>         Capture uiautomator XML, screenshot PNG, and logcat into artifacts dir
  tap-text <exact-text>         Find node by exact text in uiautomator XML and tap its center
  tap-prefix <prefix>           Find first node whose text starts with prefix and tap its center
  tap-text-scroll <text> [n]    Tap exact text, scrolling down up to n times (default 2) if offscreen
  wait-text <exact-text> [sec]  Poll uiautomator XML until exact text appears (default 15s)
  scroll-down                   Swipe down one viewport using physical display dimensions
  scroll-up                     Swipe up one viewport using physical display dimensions
  back                          Send KEYCODE_BACK
  timer                         Dump UI and print current countdown timer (MM:SS or H:MM:SS)
  extract-timer <xml-file>      Extract countdown timer (MM:SS or H:MM:SS) from uiautomator XML
  abandon                       Teardown any active or completed session cleanly back to UNSCREEN
  pause-resume                  Send KEYCODE_HOME (onPause/onStop), wait 2s, and resume MainActivity
  prove-lifecycle               End-to-end proof: fresh launch -> active timer -> onPause/onResume -> tick + onclick + abandon
  prove-lifecycle-burst [n]     Stress test n rapid pause/resume cycles (default 5) -> verify tick + onclick + abandon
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
    local ver keyguard fsi_mode
    ver=$(adb shell dumpsys package "$PKG" | grep -E "versionCode|versionName" | tr '\n' ' ' | sed 's/  */ /g' | sed 's/^ *//;s/ *$//')
    if [ -z "$ver" ]; then
        echo "DOCTOR FAIL: $PKG is not installed" >&2
        exit 1
    fi
    keyguard=$(adb shell dumpsys window | grep -m1 "isKeyguardShowing=" | tr -d '\r' | sed 's/.*isKeyguardShowing=//')
    if [ "$keyguard" = "true" ]; then
        echo "DOCTOR FAIL: device screen is locked (isKeyguardShowing=true)" >&2
        exit 1
    fi
    fsi_mode=$(adb shell appops get "$PKG" USE_FULL_SCREEN_INTENT 2>/dev/null | tr '\r\n' ' ' | sed 's/  */ /g; s/^ *//; s/ *$//' || true)
    if [ -z "$fsi_mode" ]; then
        fsi_mode="unknown"
    fi
    echo "DOCTOR OK: $PKG ($ver), screen unlocked, USE_FULL_SCREEN_INTENT=[$fsi_mode]"
}

cmd_launch() {
    require_adb
    adb logcat -c
    adb shell am force-stop "$PKG"
    adb shell am start -W -n "$ACTIVITY" >/dev/null
    local tmp_xml="$TMP_DIR/launch_ui.xml"
    for _ in $(seq 1 20); do
        dump_ui "$tmp_xml"
        if grep -qE 'text="(UNSCREEN|TARGET:|Focus Complete)' "$tmp_xml"; then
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
    local mode="$2"
    local query="$3"
    python3 - "$xml_file" "$mode" "$query" <<'PY'
import re, sys, xml.etree.ElementTree as ET
xml_path, mode, target = sys.argv[1], sys.argv[2], sys.argv[3]
try:
    tree = ET.parse(xml_path)
except Exception:
    sys.exit(2)
for node in tree.iter("node"):
    text = node.attrib.get("text", "")
    matched = (text == target) if mode == "exact" else text.startswith(target)
    if matched:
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
    local label="${1:-}"
    if [ -z "$label" ]; then
        echo "Usage: scripts/verify-device.sh tap-text <exact-text>" >&2
        return 1
    fi
    local tmp_xml="$TMP_DIR/tap_ui.xml"
    dump_ui "$tmp_xml"
    local coords
    if ! coords=$(find_bounds_center "$tmp_xml" "exact" "$label"); then
        echo "TAP FAIL: text=\"$label\" not found or has zero bounds" >&2
        return 1
    fi
    local x y
    read -r x y <<< "$coords"
    adb shell input tap "$x" "$y"
    echo "TAPPED \"$label\" at ($x, $y)"
}

cmd_tap_prefix() {
    local prefix="${1:-}"
    if [ -z "$prefix" ]; then
        echo "Usage: scripts/verify-device.sh tap-prefix <prefix>" >&2
        return 1
    fi
    local tmp_xml="$TMP_DIR/tap_prefix_ui.xml"
    dump_ui "$tmp_xml"
    local coords
    if ! coords=$(find_bounds_center "$tmp_xml" "prefix" "$prefix"); then
        echo "TAP-PREFIX FAIL: text starting with \"$prefix\" not found or has zero bounds" >&2
        return 1
    fi
    local x y
    read -r x y <<< "$coords"
    adb shell input tap "$x" "$y"
    echo "TAPPED PREFIX \"$prefix\" at ($x, $y)"
}

get_screen_size() {
    local size_line dims
    size_line=$(adb shell wm size 2>/dev/null | tr -d '\r' | grep -E "Override size:|Physical size:" | tail -n1 || true)
    dims=$(echo "$size_line" | grep -oE '[0-9]+x[0-9]+' | head -n1 || true)
    if [ -z "$dims" ]; then
        dims="720x1612"
    fi
    echo "${dims/x/ }"
}

cmd_scroll_down() {
    require_adb
    local w h x y1 y2
    read -r w h <<< "$(get_screen_size)"
    x=$((w / 2))
    y1=$((h * 78 / 100))
    y2=$((h * 25 / 100))
    adb shell input swipe "$x" "$y1" "$x" "$y2" 300
    echo "SCROLLED DOWN ($x,$y1 -> $x,$y2)"
}

cmd_scroll_up() {
    require_adb
    local w h x y1 y2
    read -r w h <<< "$(get_screen_size)"
    x=$((w / 2))
    y1=$((h * 25 / 100))
    y2=$((h * 78 / 100))
    adb shell input swipe "$x" "$y1" "$x" "$y2" 300
    echo "SCROLLED UP ($x,$y1 -> $x,$y2)"
}

cmd_tap_text_scroll() {
    local label="${1:-}"
    local max_scrolls="${2:-2}"
    if [ -z "$label" ]; then
        echo "Usage: scripts/verify-device.sh tap-text-scroll <exact-text> [max-scrolls]" >&2
        return 1
    fi
    if cmd_tap_text "$label" 2>/dev/null; then
        return 0
    fi
    local i
    for i in $(seq 1 "$max_scrolls"); do
        cmd_scroll_down
        sleep 0.5
        if cmd_tap_text "$label" 2>/dev/null; then
            return 0
        fi
    done
    echo "TAP-SCROLL FAIL: text=\"$label\" not found or tappable after $max_scrolls scroll(s)" >&2
    return 1
}

cmd_back() {
    require_adb
    adb shell input keyevent KEYCODE_BACK
    echo "SENT KEYCODE_BACK"
}

cmd_wait_text() {
    local label="${1:-}"
    local timeout="${2:-15}"
    if [ -z "$label" ]; then
        echo "Usage: scripts/verify-device.sh wait-text <exact-text> [sec]" >&2
        return 1
    fi
    local tmp_xml="$TMP_DIR/wait_ui.xml"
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
    local xml_file="${1:-}"
    if [ -z "$xml_file" ] || [ ! -f "$xml_file" ]; then
        echo "Usage: scripts/verify-device.sh extract-timer <xml-file>" >&2
        return 1
    fi
    python3 - "$xml_file" <<'PY'
import re, sys, xml.etree.ElementTree as ET
tree = ET.parse(sys.argv[1])
for node in tree.iter("node"):
    t = node.attrib.get("text", "")
    if re.fullmatch(r"(?:\d+:)?\d{2}:\d{2}", t):
        print(t)
        sys.exit(0)
sys.exit(1)
PY
}

cmd_timer() {
    require_adb
    local tmp_xml="$TMP_DIR/timer_ui.xml"
    dump_ui "$tmp_xml"
    extract_timer "$tmp_xml"
}

cmd_abandon() {
    require_adb
    local tmp_xml="$TMP_DIR/abandon_ui.xml"
    dump_ui "$tmp_xml"

    if grep -qF 'text="UNSCREEN"' "$tmp_xml"; then
        echo "ABANDON OK: already on UNSCREEN"
        return 0
    fi

    if grep -qF 'text="Focus Complete"' "$tmp_xml"; then
        cmd_tap_text "Return"
        cmd_wait_text "UNSCREEN" 10
        echo "ABANDON OK: dismissed CompletionView"
        return 0
    fi

    if grep -qF 'text="← Back"' "$tmp_xml" || grep -qF 'text="ALL APPS"' "$tmp_xml"; then
        if ! cmd_tap_text "← Back" 2>/dev/null; then
            cmd_back
        fi
        sleep 0.5
        dump_ui "$tmp_xml"
        if grep -qF 'text="UNSCREEN"' "$tmp_xml"; then
            echo "ABANDON OK: returned to UNSCREEN"
            return 0
        fi
    fi

    if grep -qF 'text="Abandon Focus Session?"' "$tmp_xml"; then
        cmd_tap_text "Give Up"
        cmd_wait_text "UNSCREEN" 10
        echo "ABANDON OK: confirmed Give Up"
        return 0
    fi

    if grep -qF 'text="TARGET:' "$tmp_xml"; then
        cmd_tap_text_scroll "Quit" 2
        cmd_wait_text "Abandon Focus Session?" 5
        cmd_tap_text "Give Up"
        cmd_wait_text "UNSCREEN" 10
        echo "ABANDON OK: abandoned active session"
        return 0
    fi

    echo "ABANDON FAIL: unrecognized UI state" >&2
    return 1
}

verify_artifacts_exist() {
    local dir
    for dir in "$@"; do
        if [ ! -s "$dir/ui.xml" ] || [ ! -s "$dir/screen.png" ]; then
            echo "ARTIFACT CHECK FAIL: missing ui.xml or screen.png in $dir" >&2
            return 1
        fi
    done
    echo "ARTIFACTS OK: verified on disk ($*)"
}

cmd_prove_lifecycle() {
    cmd_doctor
    cmd_launch
    cmd_abandon

    local tmp_xml="$TMP_DIR/prove_ui.xml"
    cmd_tap_text "10m"
    cmd_wait_text "TARGET: 10M" 10

    cmd_snapshot "lifecycle-before-pause"
    local t_before1 t_before2
    t_before1=$(extract_timer "$ARTIFACT_ROOT/lifecycle-before-pause/ui.xml")
    sleep 2
    dump_ui "$tmp_xml"
    t_before2=$(extract_timer "$tmp_xml")
    if [ "$t_before1" = "$t_before2" ]; then
        echo "FAIL (pre-pause): timer did not tick ($t_before1 -> $t_before2)" >&2
        cmd_abandon || { cmd_launch && cmd_abandon; } || true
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

    if ! cmd_tap_text_scroll "All Apps" 2; then
        status=1
    fi
    sleep 1
    cmd_snapshot "lifecycle-after-resume-tap"
    if grep -qF 'text="TARGET: 10M"' "$ARTIFACT_ROOT/lifecycle-after-resume-tap/ui.xml"; then
        echo "FAIL (post-resume): onclick(\"All Apps\") did not respond after onPause -> onResume" >&2
        status=1
    else
        echo "POST-RESUME ONCLICK OK: navigated away from ActiveSessionView"
    fi

    if ! cmd_abandon 2>/dev/null; then
        cmd_launch
        cmd_abandon
    fi

    verify_artifacts_exist \
        "$ARTIFACT_ROOT/lifecycle-before-pause" \
        "$ARTIFACT_ROOT/lifecycle-after-resume-1" \
        "$ARTIFACT_ROOT/lifecycle-after-resume-2" \
        "$ARTIFACT_ROOT/lifecycle-after-resume-tap"

    return "$status"
}

cmd_prove_lifecycle_burst() {
    local cycles="${1:-5}"
    cmd_doctor
    cmd_launch
    cmd_abandon

    local tmp_xml="$TMP_DIR/prove_burst_ui.xml"
    cmd_tap_text "10m"
    cmd_wait_text "TARGET: 10M" 10

    cmd_snapshot "lifecycle-burst-before"
    local t_before1 t_before2
    t_before1=$(extract_timer "$ARTIFACT_ROOT/lifecycle-burst-before/ui.xml")
    sleep 2
    dump_ui "$tmp_xml"
    t_before2=$(extract_timer "$tmp_xml")
    if [ "$t_before1" = "$t_before2" ]; then
        echo "FAIL (burst pre-pause): timer did not tick ($t_before1 -> $t_before2)" >&2
        cmd_abandon || { cmd_launch && cmd_abandon; } || true
        return 1
    fi
    echo "BURST PRE-PAUSE OK: timer ticked ($t_before1 -> $t_before2)"

    local i
    for i in $(seq 1 "$cycles"); do
        adb shell input keyevent KEYCODE_HOME
        sleep 0.3
        adb shell am start -W -n "$ACTIVITY" >/dev/null
        sleep 0.3
    done
    echo "BURST CYCLES COMPLETE ($cycles rapid pause/resume transitions)"

    sleep 2
    cmd_snapshot "lifecycle-burst-after-1"
    local t_after1 t_after2
    t_after1=$(extract_timer "$ARTIFACT_ROOT/lifecycle-burst-after-1/ui.xml")
    sleep 3
    cmd_snapshot "lifecycle-burst-after-2"
    t_after2=$(extract_timer "$ARTIFACT_ROOT/lifecycle-burst-after-2/ui.xml")

    local status=0
    if [ "$t_after1" = "$t_after2" ]; then
        echo "FAIL (burst post-resume): 1Hz timer froze at $t_after1 after $cycles rapid transitions" >&2
        status=1
    else
        echo "BURST POST-RESUME TIMER OK: $t_after1 -> $t_after2"
    fi

    if ! cmd_tap_text_scroll "All Apps" 2; then
        status=1
    fi
    sleep 1
    cmd_snapshot "lifecycle-burst-after-tap"
    if grep -qF 'text="TARGET: 10M"' "$ARTIFACT_ROOT/lifecycle-burst-after-tap/ui.xml"; then
        echo "FAIL (burst post-resume): onclick(\"All Apps\") did not respond after $cycles rapid transitions" >&2
        status=1
    else
        echo "BURST POST-RESUME ONCLICK OK: navigated away from ActiveSessionView"
    fi

    if ! cmd_abandon 2>/dev/null; then
        cmd_launch
        cmd_abandon
    fi

    verify_artifacts_exist \
        "$ARTIFACT_ROOT/lifecycle-burst-before" \
        "$ARTIFACT_ROOT/lifecycle-burst-after-1" \
        "$ARTIFACT_ROOT/lifecycle-burst-after-2" \
        "$ARTIFACT_ROOT/lifecycle-burst-after-tap"

    return "$status"
}

case "${1:-}" in
    doctor) cmd_doctor ;;
    launch) cmd_launch ;;
    snapshot) shift; cmd_snapshot "$@" ;;
    tap-text) shift; cmd_tap_text "$@" ;;
    tap-prefix) shift; cmd_tap_prefix "$@" ;;
    tap-text-scroll) shift; cmd_tap_text_scroll "$@" ;;
    wait-text) shift; cmd_wait_text "$@" ;;
    scroll-down) cmd_scroll_down ;;
    scroll-up) cmd_scroll_up ;;
    back) cmd_back ;;
    timer) cmd_timer ;;
    extract-timer) shift; extract_timer "$@" ;;
    abandon) cmd_abandon ;;
    pause-resume) cmd_pause_resume ;;
    prove-lifecycle) cmd_prove_lifecycle ;;
    prove-lifecycle-burst) shift; cmd_prove_lifecycle_burst "$@" ;;
    *) usage; exit 1 ;;
esac
