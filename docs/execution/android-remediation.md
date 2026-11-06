# Execution Board: Android Runtime Remediation & Canonical Dioxus Mobile Architecture

**Governed by:** [ADR-002: Canonical Dioxus Mobile Architecture](file:///home/ccwu/Projects/unscreen/docs/decisions/adr-002-canonical-dioxus-mobile-architecture.md) & [ADR-001](file:///home/ccwu/Projects/unscreen/docs/decisions/adr-001-cross-platform-architecture.md)
**Sizing Tier:** Tier 1 / PB-1 (Architectural Remediation)

> [!IMPORTANT]
> Tasks 1, 2, and 5 form an **atomic compilation and packaging slice**. Because removing `android-activity` breaks NativeActivity linkage until `WryActivity` is integrated, they must be implemented and verified together before committing.

---

## Task Board

### Task 1: Cargo Targets & Entrypoint Refactoring (B1, M6, M9, M10, R4, N-04, M-04, RN-02, RN-03)
- **Files**:
  - `crates/unscreen-app/Cargo.toml`
  - `crates/unscreen-app/src/lib.rs`
  - `crates/unscreen-app/src/main.rs`
  - `crates/unscreen-app/tests/manifest_tests.rs`
  - `docs/decisions/adr-001-cross-platform-architecture.md`
- **Actions**:
  1. In `crates/unscreen-app/Cargo.toml`:
     - Remove `android-activity = { version = "0.5", features = ["native-activity"] }`.
     - Add `tokio = { version = "1", features = ["time"] }` for visual refresh timer.
     - Add `chrono` under target-specific desktop dependency:
       ```toml
       [target.'cfg(not(target_os = "android"))'.dependencies]
       chrono = { version = "0.4", default-features = false, features = ["clock"] }
       ```
     - Gate the desktop binary target:
       ```toml
       [[bin]]
       name = "unscreen-app"
       path = "src/main.rs"
       required-features = ["desktop"]
       ```
  2. In `crates/unscreen-app/src/lib.rs`:
     - Add `compile_error!` check if both `desktop` and `mobile` features are active together:
       ```rust
       #[cfg(all(feature = "desktop", feature = "mobile"))]
       compile_error!("Features 'desktop' and 'mobile' cannot be active simultaneously.");
       ```
     - Remove `pub fn android_main`.
     - Add the unmangled entrypoint for Android:
       ```rust
       #[cfg(all(target_os = "android", not(test)))]
       #[no_mangle]
       pub extern "C" fn main() {
           dioxus::mobile::launch(App);
       }
       ```
     - Remove unused `struct AsyncSleep` and unused async imports (`Future`, `Pin`, `Context`, `Poll`, `Instant`) to prevent `clippy -D warnings` failures (RN-03).
  3. In `crates/unscreen-app/src/main.rs`:
     - Preserve full desktop window configuration (`with_inner_size(390, 844)`, `with_resizable(false)`, title "Unscreen").
  4. In `crates/unscreen-app/tests/manifest_tests.rs`:
     - Remove assertions for `android.app.lib_name` and `unscreen_app` string in the manifest.
     - Assert that `MainActivity` specifies `@style/AppTheme` and `android:launchMode="singleTask"` (RN-04).
  5. In `docs/decisions/adr-001-cross-platform-architecture.md`:
     - Update references from `android_main` / `NativeActivity` to `WryActivity` and note supersession by ADR-002.
- **Verification**:
  - `cargo test --workspace` passes on host.
  - Native build produces expected symbols checked individually via exact symbol matching on the compiled `.so`:
    ```bash
    NM=""
    if [ -n "${ANDROID_NDK_HOME:-}" ] && [ -d "${ANDROID_NDK_HOME:-}" ]; then
        NM=$(find "$ANDROID_NDK_HOME" -name "llvm-nm" -print -quit 2>/dev/null || true)
    fi
    [ -z "$NM" ] && NM=$(command -v llvm-nm || true)
    [ -z "$NM" ] && { echo "llvm-nm not found"; exit 1; }
    mkdir -p /tmp/unscreen-verify
    "$NM" -D --defined-only target/aarch64-linux-android/release/libunscreen_app.so > /tmp/unscreen-verify/nm_out.txt
    awk '$NF=="main"{f=1} END{exit !f}' /tmp/unscreen-verify/nm_out.txt
    awk '$NF=="JNI_OnLoad"{f=1} END{exit !f}' /tmp/unscreen-verify/nm_out.txt
    awk '$NF=="Java_dev_dioxus_main_WryActivity_create"{f=1} END{exit !f}' /tmp/unscreen-verify/nm_out.txt
    awk '$NF=="Java_com_unscreen_MainActivity_nativeSetForeground"{f=1} END{exit !f}' /tmp/unscreen-verify/nm_out.txt
    ```

---

### Task 2: Android Host Shell, Kotlin Bridge & Packaging (N1, N2, B2, B3, B4, B5, B7, R1, R2, R6, B-01, NB-01)
- **Files**:
  - `android/gradle.properties`
  - `android/build.gradle`
  - `android/app/build.gradle`
  - `android/app/src/main/AndroidManifest.xml`
  - `android/app/src/main/kotlin/dev/dioxus/main/BuildConfig.kt`
  - `android/app/src/main/kotlin/com/unscreen/MainActivity.kt`
  - `android/app/src/main/java/com/unscreen/MainActivity.java` (DELETE)
  - `android/app/src/main/res/values/styles.xml`
- **Actions**:
  1. **Delete obsolete file (R1)**: Remove `android/app/src/main/java/com/unscreen/MainActivity.java`.
  2. Create `android/gradle.properties` with:
     ```properties
     android.useAndroidX=true
     ```
  3. In `android/build.gradle`:
     - Pin Kotlin Gradle Plugin: `id 'org.jetbrains.kotlin.android' version '1.9.22' apply false`.
  4. In `android/app/build.gradle`:
     - **Raise platform floor (B-01)**: `minSdk 30` (required by `tao 0.30.8 WindowManager.getCurrentWindowMetrics()`).
     - Apply Kotlin plugin: `id 'kotlin-android'`.
     - Set Java 17 compatibility:
       ```groovy
       compileOptions {
           sourceCompatibility JavaVersion.VERSION_17
           targetCompatibility JavaVersion.VERSION_17
       }
       kotlinOptions {
           jvmTarget = '17'
       }
       ```
     - Add AndroidX dependencies:
       ```groovy
       implementation 'androidx.appcompat:appcompat:1.6.1'
       implementation 'androidx.webkit:webkit:1.9.0'
       implementation 'androidx.core:core-ktx:1.12.0'
       implementation 'androidx.activity:activity-ktx:1.8.2'
       ```
  5. Create `android/app/src/main/kotlin/dev/dioxus/main/BuildConfig.kt`:
     ```kotlin
     package dev.dioxus.main
     object BuildConfig { const val DEBUG: Boolean = false }
     ```
  6. Pre-create output directory `android/app/src/main/kotlin/dev/dioxus/main/` for Wry bridge classes (`WryActivity.kt`, `Ipc.kt`, `RustWebViewClient.kt`, `RustWebChromeClient.kt`, `RustWebView.kt`, `Logger.kt`, `PermissionHelper.kt`, `proguard-wry.pro`). Generated Kotlin files are committed to version control.
  7. In `android/app/src/main/res/values/styles.xml`:
     ```xml
     <resources>
         <style name="AppTheme" parent="Theme.AppCompat.Light.NoActionBar">
             <item name="android:windowNoTitle">true</item>
         </style>
     </resources>
     ```
  8. In `android/app/src/main/AndroidManifest.xml`:
     - Set `android:theme="@style/AppTheme"` on `<application>` and `<activity>`.
     - Remove `meta-data android:name="android.app.lib_name"`.
     - Configure `MainActivity`:
       ```xml
       <activity
           android:name="com.unscreen.MainActivity"
           android:exported="true"
           android:launchMode="singleTask"
           android:theme="@style/AppTheme"
           android:configChanges="orientation|screenSize|screenLayout|smallestScreenSize|uiMode|density|keyboard|keyboardHidden|navigation|locale|fontScale|layoutDirection|fontWeightAdjustment|colorMode|touchscreen|mcc|mnc|grammaticalGender">
       ```
  9. Implement `com.unscreen.MainActivity` in `MainActivity.kt`:
     ```kotlin
     package com.unscreen

     import android.content.Intent
     import android.os.Bundle
     import androidx.activity.result.contract.ActivityResultContracts
     import dev.dioxus.main.WryActivity

     class MainActivity : WryActivity() {
         companion object {
             @JvmField @Volatile var IS_FOREGROUNDED: Boolean = false
             @Volatile private var processCreated: Boolean = false
         }

         private external fun nativeSetForeground(foreground: Boolean)

         private val requestPermissionLauncher = registerForActivityResult(
             ActivityResultContracts.RequestPermission()
         ) { _ -> }

         override fun onCreate(savedInstanceState: Bundle?) {
             if (processCreated) {
                 android.util.Log.i("Unscreen", "R6_RESTART")
                 val intent = packageManager.getLaunchIntentForPackage(packageName)
                 intent?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
                 intent?.let(::startActivity)
                 android.os.Process.killProcess(android.os.Process.myPid())
                 return
             }
             processCreated = true
             super.onCreate(savedInstanceState)

             if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
                 requestPermissionLauncher.launch(android.Manifest.permission.POST_NOTIFICATIONS)
             }
         }

         override fun onResume() {
             super.onResume()
             IS_FOREGROUNDED = true
             nativeSetForeground(true)
         }

         override fun onPause() {
             super.onPause()
             IS_FOREGROUNDED = false
             nativeSetForeground(false)
         }

         @Suppress("DEPRECATION")
         override fun onBackPressed() {
             moveTaskToBack(true)
         }

         override fun onDestroy() {
             super.onDestroy()
             if (isFinishing) {
                 android.os.Process.killProcess(android.os.Process.myPid())
             }
         }
     }
     ```
- **Verification**:
  - `./gradlew assembleRelease` compiles cleanly.
  - DEX inspection validates presence of classes using file capture (NB-01, avoiding SIGPIPE under `set -euo pipefail`):
    ```bash
    BUILD_TOOLS_DIR=$(ls -d "$ANDROID_HOME/build-tools/"*/ | sort -V | tail -n1)
    "$BUILD_TOOLS_DIR/dexdump" android/app/build/outputs/apk/release/app-release.apk > /tmp/dexdump_test.txt
    grep -q "Class descriptor  : 'Ldev/dioxus/main/WryActivity;'" /tmp/dexdump_test.txt || exit 1
    grep -q "Class descriptor  : 'Lcom/unscreen/MainActivity;'" /tmp/dexdump_test.txt || exit 1
    ```

---

### Task 3: JNI ClassLoader & Exception Safety Hardening (C3, C4, M1, M2, M3, R4, M-01, M-02, RN-01)
- **Files**:
  - `crates/unscreen-app/src/platform/android.rs`
- **Actions**:
  1. **Shared Intent Builder (C3, M3, B2)**:
     - Provide `build_alarm_intent(env, context)` in `android.rs`:
       Explicitly uses `Intent().setClassName(context, "com.unscreen.CompletionAlarmReceiver")`.
     - In `schedule_completion_alarm(session_id, target_time)`: use `build_alarm_intent` and attach extra `session_id`.
     - In `cancel_completion_alarm()`: use `build_alarm_intent` with `PendingIntent.FLAG_NO_CREATE | PendingIntent.FLAG_IMMUTABLE` (`0x20000000 | 0x04000000`).
  2. **Single-Operation Safe JNI Call Helper `jcall` (C4, M1, M-01, RN-01)**:
     - Wrap each single JNI operation in a closure to avoid Rust borrow conflicts (`E0499`) and clear pending exceptions fail-closed:
       ```rust
       fn jcall<'local, T, F>(env: &mut jni::JNIEnv<'local>, f: F) -> Result<T, AndroidJniError>
       where
           F: FnOnce(&mut jni::JNIEnv<'local>) -> Result<T, jni::errors::Error>,
       {
           let res = f(env);
           if env.exception_check().unwrap_or(false) {
               let _ = env.exception_describe();
               let _ = env.exception_clear();
               if res.is_ok() {
                   return Err(AndroidJniError::JavaException);
               }
           }
           res.map_err(AndroidJniError::from)
       }
       ```
     - Enforce single-operation discipline: each `jcall` wraps exactly one JNI call to prevent pending exceptions from aborting under Android CheckJNI.
  3. **Local Reference Hygiene & Error Isolation (M2, M-01)**:
     - Define `enum AndroidJniError` in `android.rs` and map per method to corresponding `PlatformError` variants (`Alarm`, `Haptics`, `Audio`, `Notification`).
     - Apply `env.with_local_frame(32, ...)` inside `with_env_and_context` (not inside `build_alarm_intent`).
  4. **Foreground Synchronization Hook (B6 & R4)**:
     - Implement JNI instance method with correct signature:
       ```rust
       static IS_FOREGROUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

       #[no_mangle]
       pub extern "system" fn Java_com_unscreen_MainActivity_nativeSetForeground(
           _env: jni::JNIEnv,
           _this: jni::objects::JObject,
           foreground: jni::sys::jboolean,
       ) {
           IS_FOREGROUND.store(foreground != 0, std::sync::atomic::Ordering::Release);
       }
       ```
     - `PlatformServices::is_foreground(&self)` reads `IS_FOREGROUND.load(Ordering::Acquire)`. Default in trait is `true`.
  5. **Context Caching (M-02)**:
     - Cache `JavaVM` and a `GlobalRef` to application context in a `OnceLock`. On miss, call `getApplicationContext() -> Landroid/content/Context;` on `ndk_context::android_context().context()` and store via `set(...)` only on `Ok`.
- **Verification**: Cross-compilation via `cargo check --target aarch64-linux-android --no-default-features --features mobile` succeeds without errors.

---

### Task 4: Sensory De-duplication, Background Suspension, Context & Timezone (B-02, M-03, M-04, M4, M5, M7, B6, B7, R2, R5, B1, B2, RB-02, RM-01, RN-04, NB-02, NM-03, NN-01)
- **Files**:
  - `crates/unscreen-core/src/ports.rs`
  - `crates/unscreen-core/src/history.rs`
  - `crates/unscreen-app/src/platform/mod.rs`
  - `crates/unscreen-app/src/platform/android.rs`
  - `crates/unscreen-app/src/platform/mock.rs`
  - `crates/unscreen-app/src/platform/desktop.rs`
  - `crates/unscreen-app/src/coordinator.rs`
  - `crates/unscreen-app/src/lib.rs`
  - `crates/unscreen-app/src/views/history_view.rs`
  - `android/app/src/main/java/com/unscreen/CompletionAlarmReceiver.java`
  - `docs/contracts/unscreen.md`
  - `crates/unscreen-app/tests/coordinator_tests.rs`
- **Actions**:
  1. **Background Tick Suspension & Sensory Isolation (B-02, M4, M5, B6, R2, R5, B1, B2, RB-02, RM-01, NB-02, NM-03, NN-01)**:
     - In `crates/unscreen-core/src/ports.rs`:
       - Add default trait methods:
         ```rust
         fn is_foreground(&self) -> bool { true }
         fn local_timezone_offset_secs(&self, _epoch_secs: u64) -> i32 { 0 }
         ```
       - In `MockPlatformServices`: remove `Default` from `#[derive(Debug, Default)]` and provide a manual `Default` implementation initializing `foreground: Arc::new(AtomicBool::new(true))` and `utc_offset_secs: Arc::new(AtomicI32::new(0))`. Override `is_foreground` and `local_timezone_offset_secs` on `MockPlatformServices`, and expose `pub fn set_foreground(&self, val: bool)`.
     - In `crates/unscreen-app/src/platform/mod.rs` & `desktop.rs` (NB-02, NN-01):
       - Add `#[cfg(not(target_os = "android"))] pub mod desktop;` in `mod.rs`.
       - Create `DesktopPlatformServices`: implements `PlatformServices` with no-op sensory stubs (`Ok(())`) on desktop, resolving timezone via `chrono::Local.timestamp_opt(epoch_secs as i64, 0).earliest().map(|dt| dt.offset().local_minus_utc()).unwrap_or(0)`.
       - In `lib.rs`: wire `DesktopPlatformServices::new()` for desktop runtime.
       - In `mock.rs`: re-export `MockPlatformServices as DesktopMockPlatform` for tests.
     - In `coordinator.rs`, update `tick()`:
       ```rust
       // B-02: Suspend state mutation while backgrounded to preserve active snapshot on disk.
       if !self.platform.is_foreground() {
           return Ok(None);
       }
       // When foregrounded:
       if current_epoch_secs >= target_end_epoch_secs {
           let _ = self.platform.cancel_completion_alarm();
           if current_epoch_secs <= log.ended_at_epoch_secs + 2 {
               let _ = self.platform.trigger_haptic();
               let _ = self.platform.play_completion_sound();
           }
           // append history, clear active, transition to CompletionView
       }
       ```
     - In `coordinator.rs`: invoke `cancel_notification()` in `start_session()` (NN-01: after validation, alarm scheduling, and snapshot commit succeed) and `dismiss_completion()`. Remove `cancel_notification` from `restore_on_launch` and `tick()`.
     - In `CompletionAlarmReceiver.java`:
       - Retain `if (MainActivity.IS_FOREGROUNDED) return;` at the beginning of `onReceive()`.
       - Update `CHANNEL_ID` to `"unscreen_completion_channel_v2"`.
       - Delete legacy channel `"unscreen_completion_channel"`.
       - Query registered channel importance (NM-03):
         ```java
         NotificationManager notificationManager = (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
         NotificationChannel registered = (notificationManager != null) ? notificationManager.getNotificationChannel(CHANNEL_ID) : null;
         boolean channelAudible = (registered == null || registered.getImportance() >= NotificationManager.IMPORTANCE_DEFAULT);
         if (NotificationManagerCompat.from(context).areNotificationsEnabled() && channelAudible) {
             postNotification(context);
         } else {
             triggerVibration(context);
             playNotificationSound(context);
             if (NotificationManagerCompat.from(context).areNotificationsEnabled()) postNotification(context);
         }
         ```
     - In `coordinator_tests.rs`:
       - Update `test_ac_2_2` (RM-01): assert `notification_cancel_count == 1` after `start_session()`, `== 1` after `restore_on_launch(1600)` and `tick(2200)`, and `== 2` after `dismiss_completion()`.
       - Add test verifying background tick (`platform.set_foreground(false)`) suspends state and preserves `active_session.json`.
       - Assert stale resume test `test_ac_2_3_stale_resume_sensory_suppression` passes.
       - Update `docs/contracts/unscreen.md` (L148–154, L182–193, L237, Operation Contracts 5, 7, 8, 10).
  2. **Context Provider & Idle UI Throttling (M-03, M8, M6)**:
     - In `crates/unscreen-app/src/lib.rs`:
       - Register context provider in `App()`: `use_context_provider(|| coordinator);`.
       - Gate tick write:
         ```rust
         if coordinator.peek().active_session().is_some() && coordinator.peek().is_foreground() {
             let _ = coordinator.write().tick(now_secs);
         }
         ```
       - Directly await `tokio::time::sleep(Duration::from_millis(500))` in `use_future`.
     - In `coordinator.rs`: expose delegates `pub fn is_foreground(&self) -> bool` and `pub fn local_timezone_offset_secs(&self, epoch_secs: u64) -> i32`.
     - In `HistoryView`: load history and summaries once on mount from coordinator context.
  3. **Local Timezone Daily Bucketing (M7 & M-04)**:
     - Implement `local_timezone_offset_secs` in `AndroidPlatformServices` using `java.util.TimeZone.getDefault().getOffset((epoch_secs * 1000) as i64) / 1000`.
     - In `HistoryView`, pass the resolved offset to `load_daily_summaries(offset)`.
- **Verification**: `cargo test --workspace` passes including updated coordinator tests and history timezone tests.

---

### Task 5: CI Pipeline & Automated Smoke Verification (N1, B8, M8, M10, R3, R7, B3, B-03, A1, A2, RB-01, NB-01, NM-01, NM-02)
- **Files**:
  - `.github/workflows/ci.yml`
  - `scripts/verify-apk.sh`
  - `scripts/smoke-emulator.sh`
- **Actions**:
  1. In `.github/workflows/ci.yml`:
     - Export step-level `ANDROID_NDK_HOME: ${{ steps.setup-ndk.outputs.ndk-path }}` on native build and verification steps (or write to `$GITHUB_ENV`).
     - Set absolute out dir:
       `export WRY_ANDROID_KOTLIN_FILES_OUT_DIR="$GITHUB_WORKSPACE/android/app/src/main/kotlin/dev/dioxus/main"`
       `mkdir -p "$WRY_ANDROID_KOTLIN_FILES_OUT_DIR"`
     - Pass `WRY_ANDROID_PACKAGE=dev.dioxus.main` and `WRY_ANDROID_LIBRARY=unscreen_app`.
     - Run `cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release -p unscreen-app --lib --no-default-features --features mobile`.
     - Check drift on generated files:
       `git diff --exit-code android/app/src/main/kotlin/dev/dioxus/main/`
       `[ -z "$(git status --porcelain android/app/src/main/kotlin/dev/dioxus/main/)" ]`
     - Run `./gradlew assembleRelease` in `android/`.
     - Run verification script:
       `bash scripts/verify-apk.sh android/app/build/outputs/apk/release/app-release.apk`
  2. Create fail-closed verification script `scripts/verify-apk.sh` (RB-01, NB-01, NM-01, R2-N01):
     - Uses `set -euo pipefail` and creates workspace `/tmp/unscreen-verify`.
     - Discovers latest build tools: `BUILD_TOOLS_DIR=$(ls -d "$ANDROID_HOME/build-tools/"*/ | sort -V | tail -n1)`.
     - Safe `llvm-nm` discovery without pipefail issues (NM-01):
       ```bash
       NM=""
       if [ -n "${ANDROID_NDK_HOME:-}" ] && [ -d "${ANDROID_NDK_HOME:-}" ]; then
           NM=$(find "$ANDROID_NDK_HOME" -name "llvm-nm" -print -quit 2>/dev/null || true)
       fi
       [ -z "$NM" ] && NM=$(command -v llvm-nm || true)
       [ -z "$NM" ] && { echo "llvm-nm not found"; exit 1; }
       ```
     - Extracts and checks `libunscreen_app.so` directly from the APK:
       ```bash
       unzip -p "$1" "lib/arm64-v8a/libunscreen_app.so" > /tmp/unscreen-verify/libunscreen_app.so
       SO_PATH="/tmp/unscreen-verify/libunscreen_app.so"

       "$NM" -D --defined-only "$SO_PATH" > /tmp/unscreen-verify/nm_out.txt
       awk '$NF=="main"{f=1} END{exit !f}' /tmp/unscreen-verify/nm_out.txt
       awk '$NF=="JNI_OnLoad"{f=1} END{exit !f}' /tmp/unscreen-verify/nm_out.txt
       awk '$NF=="Java_dev_dioxus_main_WryActivity_create"{f=1} END{exit !f}' /tmp/unscreen-verify/nm_out.txt
       awk '$NF=="Java_com_unscreen_MainActivity_nativeSetForeground"{f=1} END{exit !f}' /tmp/unscreen-verify/nm_out.txt
       ```
     - Checks DEX classes via dexdump with file redirection (NB-01, avoiding SIGPIPE under pipefail):
       ```bash
       "$BUILD_TOOLS_DIR/dexdump" "$1" > /tmp/unscreen-verify/dexdump_out.txt
       grep -q "Class descriptor  : 'Ldev/dioxus/main/WryActivity;'" /tmp/unscreen-verify/dexdump_out.txt || exit 1
       grep -q "Class descriptor  : 'Lcom/unscreen/MainActivity;'" /tmp/unscreen-verify/dexdump_out.txt || exit 1
       ```
     - Verifies network permissions fail closed via `aapt2` with file redirection (NB-01, avoiding SIGPIPE under pipefail):
       ```bash
       "$BUILD_TOOLS_DIR/aapt2" dump permissions "$1" > /tmp/unscreen-verify/perms.txt || exit 1
       grep -q "package: com.unscreen" /tmp/unscreen-verify/perms.txt || exit 1
       if grep -E "android.permission.INTERNET|android.permission.ACCESS_NETWORK_STATE|android.permission.ACCESS_WIFI_STATE" /tmp/unscreen-verify/perms.txt; then
           echo "Forbidden network permissions found!"
           exit 1
       fi
       ```
  3. Create `scripts/smoke-emulator.sh` (RB-01, NB-01, NM-02):
     - Uses `set -euo pipefail`.
     - Configures trap to reset settings upon exit:
       `trap 'adb shell settings put global always_finish_activities 0 2>/dev/null || true' EXIT`
     - Enables `always_finish_activities 1`, reboots emulator, and waits for boot completion:
       ```bash
       adb shell settings put global always_finish_activities 1
       adb reboot
       adb wait-for-device
       while [ "$(adb shell getprop sys.boot_completed | tr -d '\r')" != "1" ]; do sleep 1; done
       ```
     - Installs APK with `-g` to grant runtime permissions:
       `adb install -r -g "$1"`
     - Expands logcat buffer and clears before launch:
       `adb logcat -G 16M`
       `adb logcat -c`
     - Launches `com.unscreen/.MainActivity` deterministically and records PID1 (R2-M01):
       ```bash
       adb shell am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n com.unscreen/.MainActivity
       PID1=$(adb shell pidof -s com.unscreen 2>/dev/null | tr -d '\r' || true)
       [ -n "$PID1" ] || exit 1
       ```
     - Verifies custom-protocol UI renders without `INTERNET` by polling `View History` in fresh UI dump file (NM-02, fail-closed):
       ```bash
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
       ```
     - Sends HOME key and asserts PID1 is still running:
       ```bash
       adb shell input keyevent KEYCODE_HOME
       sleep 1
       CURRENT_PID=$(adb shell pidof -s com.unscreen 2>/dev/null | tr -d '\r' || true)
       [ "$CURRENT_PID" = "$PID1" ] || exit 1
       ```
     - Relaunches app to trigger R6 restart branch (R2-M01):
       ```bash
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
       ```
     - Verifies R6 audit marker in logcat with file capture and verifies no fatal crashes:
       ```bash
       adb logcat -d > /tmp/logcat_test.txt
       grep -q "R6_RESTART" /tmp/logcat_test.txt || { echo "R6_RESTART marker not logged!"; exit 1; }
       if grep -iE "FATAL EXCEPTION|fatal signal|JNI DETECTED ERROR|panicked" /tmp/logcat_test.txt; then
           echo "Fatal error detected in logcat!"
           exit 1
       fi
       ```
     - Verifies UI renders cleanly in PID2 (NM-02, fresh dump file):
       ```bash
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
       ```
- **Verification**: CI passes all steps and release artifact passes `scripts/verify-apk.sh`.
