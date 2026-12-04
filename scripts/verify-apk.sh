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

WORKSPACE="/tmp/unscreen-verify"
rm -rf "$WORKSPACE"
mkdir -p "$WORKSPACE"

BUILD_TOOLS_DIR=$(ls -d "$ANDROID_HOME/build-tools/"*/ | sort -V | tail -n1)
if [ -z "$BUILD_TOOLS_DIR" ] || [ ! -d "$BUILD_TOOLS_DIR" ]; then
    echo "Error: Android build-tools directory not found under $ANDROID_HOME"
    exit 1
fi

NM=""
if [ -n "${ANDROID_NDK_HOME:-}" ] && [ -d "${ANDROID_NDK_HOME:-}" ]; then
    NM=$(find "$ANDROID_NDK_HOME" -name "llvm-nm" -print -quit 2>/dev/null || true)
fi
[ -z "$NM" ] && NM=$(command -v llvm-nm || true)
[ -z "$NM" ] && { echo "llvm-nm not found"; exit 1; }

echo "Extracting and verifying libunscreen_app.so..."
unzip -p "$APK_PATH" "lib/arm64-v8a/libunscreen_app.so" > "$WORKSPACE/libunscreen_app.so"
SO_PATH="$WORKSPACE/libunscreen_app.so"

"$NM" -D --defined-only "$SO_PATH" > "$WORKSPACE/nm_out.txt"
awk '$NF=="main"{f=1} END{exit !f}' "$WORKSPACE/nm_out.txt" || { echo "Symbol 'main' missing!"; exit 1; }
awk '$NF=="JNI_OnLoad"{f=1} END{exit !f}' "$WORKSPACE/nm_out.txt" || { echo "Symbol 'JNI_OnLoad' missing!"; exit 1; }
awk '$NF=="Java_dev_dioxus_main_WryActivity_create"{f=1} END{exit !f}' "$WORKSPACE/nm_out.txt" || { echo "Symbol 'Java_dev_dioxus_main_WryActivity_create' missing!"; exit 1; }
awk '$NF=="Java_com_unscreen_MainActivity_nativeSetForeground"{f=1} END{exit !f}' "$WORKSPACE/nm_out.txt" || { echo "Symbol 'Java_com_unscreen_MainActivity_nativeSetForeground' missing!"; exit 1; }
awk '$NF=="Java_com_unscreen_MainActivity_nativeOnHomePressed"{f=1} END{exit !f}' "$WORKSPACE/nm_out.txt" || { echo "Symbol 'Java_com_unscreen_MainActivity_nativeOnHomePressed' missing!"; exit 1; }
awk '$NF=="Java_com_unscreen_MainActivity_nativeOnBackPressed"{f=1} END{exit !f}' "$WORKSPACE/nm_out.txt" || { echo "Symbol 'Java_com_unscreen_MainActivity_nativeOnBackPressed' missing!"; exit 1; }

echo "Verifying DEX classes..."
"$BUILD_TOOLS_DIR/dexdump" "$APK_PATH" > "$WORKSPACE/dexdump_out.txt"
grep -q "Class descriptor  : 'Ldev/dioxus/main/WryActivity;'" "$WORKSPACE/dexdump_out.txt" || { echo "WryActivity missing from DEX!"; exit 1; }
grep -q "Class descriptor  : 'Lcom/unscreen/MainActivity;'" "$WORKSPACE/dexdump_out.txt" || { echo "MainActivity missing from DEX!"; exit 1; }

echo "Verifying zero network permissions..."
"$BUILD_TOOLS_DIR/aapt2" dump permissions "$APK_PATH" > "$WORKSPACE/perms.txt" || exit 1
grep -q "package: com.unscreen" "$WORKSPACE/perms.txt" || { echo "Package check failed in permissions dump!"; exit 1; }
if grep -E "android.permission.INTERNET|android.permission.ACCESS_NETWORK_STATE|android.permission.ACCESS_WIFI_STATE" "$WORKSPACE/perms.txt"; then
    echo "Forbidden network permissions found!"
    exit 1
fi

echo "Verifying APK signing certificate..."
"$BUILD_TOOLS_DIR/apksigner" verify --print-certs "$APK_PATH" > "$WORKSPACE/apksigner_out.txt"
cat "$WORKSPACE/apksigner_out.txt"
if [ "${VERIFY_RELEASE_SIGNING:-false}" = "true" ] && grep -q "CN=Android Debug" "$WORKSPACE/apksigner_out.txt"; then
    echo "Error: Release APK must not be signed with debug certificate (CN=Android Debug) when VERIFY_RELEASE_SIGNING=true!" >&2
    exit 1
fi

echo "APK verification passed successfully."
