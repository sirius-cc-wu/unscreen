---
type: "Decision"
title: "ADR-002: Canonical Dioxus Mobile Architecture and Android Runtime Remediation"
description: "Supersede NativeActivity requirement in ADR-001 INV-04, adopt canonical Dioxus mobile pipeline (WryActivity), harden JNI ClassLoader and exception handling, and eliminate sensory and render duplication"
status: "proposed"
generated:
  by: "thinker"
  at: "2026-11-06T16:02:00+08:00"
tags: [adr, architecture, rust, dioxus, android, mobile, jni, remediation]
---

# ADR-002: Canonical Dioxus Mobile Architecture and Android Runtime Remediation

## Context & Problem Statement
In ADR-001 (INV-04), the Android integration mandated:
> `AndroidManifest.xml must register .MainActivity (extending NativeActivity to manage foreground lifecycle)...`

This specification proved fundamentally incompatible with Dioxus Mobile 0.6 (`dioxus-mobile` 0.6.2, `tao` 0.30.8, `wry` 0.45.0):
1. **Startup Crash (C1 & C2)**: `dioxus-mobile` on Android relies on `tao` and `wry`, which host the UI inside an Android `android.webkit.WebView` embedded within a Kotlin `AppCompatActivity` (`dev.dioxus.main.WryActivity`). Calling `dioxus::mobile::launch` inside `android_main` does not start an event loop; it merely deposits the root component in a static mutex (`APP_OBJECTS`) and returns immediately. This causes `android-activity` to invoke `ANativeActivity_finish`, terminating the app on launch.
2. **Missing `main` Symbol in cdylib (B1)**: `dioxus-mobile`'s `JNI_OnLoad` calls `dlsym(RTLD_DEFAULT, "main")`. Because `unscreen-app` was compiled as a `cdylib` without an unmangled `main` symbol (since `main.rs` is a bin target, not linked into `libunscreen_app.so`), `JNI_OnLoad` panics (`"Failed to find main symbol"`), aborting process initialization.
3. **Android 11 (API 30) Platform Floor (B-01)**: `tao 0.30.8` unconditionally invokes `WindowManager.getCurrentWindowMetrics()` (introduced in Android 11 / API 30) during window initialization and unwraps the result. Retaining `minSdk 26` causes a `NoSuchMethodError` crash on Android 8.0–10.
4. **Native Thread JNI ClassLoader Failure (C3)**: In `android.rs`, `env.find_class("com/unscreen/CompletionAlarmReceiver")` executes on a native thread attached via `AttachCurrentThread`. On Android, this uses the system bootstrap `ClassLoader`, triggering `ClassNotFoundException`. This causes every alarm schedule to fail and prevents any focus session from starting.
5. **Uncleared Pending JNI Exceptions (C4 & M-01)**: `jni-rs` leaves pending Java exceptions in the JVM upon error. In addition, taking `env` by value in inline helper calls triggers Rust borrow-checker conflicts (`E0499`).
6. **Background Tick Premature Snapshot Deletion (B-02)**: If `SessionCoordinator::tick` executes while backgrounded, deleting `active_session.json` (`clear_active()`) before foreground return causes subsequent process recreation (`R6_RESTART` or Android LMK) to restore into `PresetPickerView` (`Idle`) instead of `CompletionView`, violating `INV-05`.
7. **Missing Kotlin Wry Bridge & AppCompat Theme (B2, B3, B4)**: Tao/Wry requires generated Kotlin bridge files (`WryActivity`, `Ipc`, `Logger`, etc.) under `dev.dioxus.main`, an absolute output directory, a valid `BuildConfig` shim, and an `AppCompat` theme in `AndroidManifest.xml`.
8. **Activity Re-creation Panics (B5 & R6)**: Dioxus Mobile 0.6's `root()` takes the app trampoline once (`APP_OBJECTS.take().expect(...)`). If Android destroys and recreates the Activity (on back-press, dynamic colors, bold text toggle, or "Don't keep activities") while the process remains alive, the subsequent `onCreate` panics.

## Decision Outcome
We amend the Android architecture and formally supersede conflicting clauses in ADR-001:

1. **Supersede ADR-001 INV-04 NativeActivity Clause & Entrypoint Architecture**:
   - Deprecate `android.app.NativeActivity` and remove the `android-activity` dependency.
   - Delete `android/app/src/main/java/com/unscreen/MainActivity.java` and replace with `android/app/src/main/kotlin/com/unscreen/MainActivity.kt`.
   - Amend ADR-001 L25 and L50: Replace `android_main` and `NativeActivity` with the canonical `dev.dioxus.main.WryActivity` architecture with `android:launchMode="singleTask"`.
   - In `crates/unscreen-app/src/lib.rs`, export the unmangled entrypoint for Android:
     ```rust
     #[cfg(all(target_os = "android", not(test)))]
     #[no_mangle]
     pub extern "C" fn main() {
         dioxus::mobile::launch(App);
     }
     ```
   - In `crates/unscreen-app/Cargo.toml`, gate the desktop binary target:
     ```toml
     [[bin]]
     name = "unscreen-app"
     path = "src/main.rs"
     required-features = ["desktop"]
     ```
   - Build Android native libraries with explicit `--lib`:
     `cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release -p unscreen-app --lib --no-default-features --features mobile`

2. **Kotlin WryActivity Bridge, Gradle & Packaging Architecture (N1, N2, B2, B3, B4, B-01)**:
   - Raise platform floor in `android/app/build.gradle`: `minSdk 30` (required by `tao 0.30.8`).
   - Use the managed Gradle shell in `android/`:
     - Add `android/gradle.properties` with `android.useAndroidX=true`.
     - In `android/build.gradle`, pin Kotlin Gradle Plugin version `1.9.22`.
     - In `android/app/build.gradle`, set Java/JVM target compatibility to 17 (`compileOptions` 17, `kotlinOptions { jvmTarget = '17' }`).
     - Add AndroidX dependencies: `appcompat:1.6.1`, `webkit:1.9.0`, `core-ktx:1.12.0`, `activity-ktx:1.8.2`.
   - Set environment variables during Android native compilation using an **absolute path**:
     - `WRY_ANDROID_PACKAGE=dev.dioxus.main`
     - `WRY_ANDROID_LIBRARY=unscreen_app`
     - `WRY_ANDROID_KOTLIN_FILES_OUT_DIR="${GITHUB_WORKSPACE:-$(pwd)}/android/app/src/main/kotlin/dev/dioxus/main"`
   - Pre-create the directory: `mkdir -p android/app/src/main/kotlin/dev/dioxus/main`. Generated Kotlin files (`WryActivity.kt`, `Ipc.kt`, `proguard-wry.pro`, etc.) and the `BuildConfig.kt` shim are committed to version control.
   - Add `android/app/src/main/kotlin/dev/dioxus/main/BuildConfig.kt`:
     ```kotlin
     package dev.dioxus.main
     object BuildConfig { const val DEBUG: Boolean = false }
     ```
   - In `android/app/src/main/res/values/styles.xml`, define `AppTheme` with `Theme.AppCompat.Light.NoActionBar`. In `AndroidManifest.xml`, apply `android:theme="@style/AppTheme"` on `<application>` and `<activity>`. Set `android:launchMode="singleTask"`. Remove `android.app.lib_name` meta-data.

3. **Re-creation & Process Lifecycle Protection (B5 & R6 Fixes)**:
   - Full `configChanges` in `AndroidManifest.xml` for `MainActivity`:
     ```xml
     android:configChanges="orientation|screenSize|screenLayout|smallestScreenSize|uiMode|density|keyboard|keyboardHidden|navigation|locale|fontScale|layoutDirection|fontWeightAdjustment|colorMode|touchscreen|mcc|mnc|grammaticalGender"
     ```
   - In `MainActivity.kt`:
     - Prevent `APP_OBJECTS.take()` panics across process reuse by detecting second creation and logging an explicit audit marker before exiting:
       ```kotlin
       companion object {
           @JvmField @Volatile var IS_FOREGROUNDED: Boolean = false
           @Volatile private var processCreated: Boolean = false
       }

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
           ...
       }
       ```
     - Override `onBackPressed()` to call `moveTaskToBack(true)` rather than finishing the activity.
     - In `onDestroy()`: if `isFinishing`, invoke `android.os.Process.killProcess(android.os.Process.myPid())`.

4. **JNI ClassLoader, Closure-Based `jcall` & Exception Hygiene (C3, C4, M-01, M-02, RN-01 Fixes)**:
   - Provide a shared intent builder in `android.rs`:
     `Intent().setClassName(context, "com.unscreen.CompletionAlarmReceiver")`.
     Both `schedule_completion_alarm(session_id, target_time)` and `cancel_completion_alarm()` MUST use this shared helper. In `cancel_completion_alarm()`, use `PendingIntent.FLAG_NO_CREATE | PendingIntent.FLAG_IMMUTABLE` (`0x20000000 | 0x04000000`).
   - Implement closure-based `jcall` in `android.rs` to avoid borrow checker errors (`E0499`) and clear pending exceptions fail-closed. Each `jcall` wraps exactly one JNI call:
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
   - Define a local `AndroidJniError` in `android.rs` and map per method to corresponding `PlatformError` variants (`Alarm`, `Haptics`, `Audio`, `Notification`).
   - In `with_env_and_context`: check `ANDROID_CTX.get()`. On miss, resolve `getApplicationContext()` on `ndk_context::android_context().context()` and store in `OnceLock` only on `Ok`. Wrap inside `env.with_local_frame(32, ...)`.

5. **Foreground Synchronization, Background Tick Suspension & Sensory Isolation (B6, B7, B-02, B1, NM-03 Fixes)**:
   - In `MainActivity.kt`, declare `@JvmField @Volatile var IS_FOREGROUNDED: Boolean = false`.
   - Expose JNI native hook in `MainActivity.kt`:
     ```kotlin
     private external fun nativeSetForeground(foreground: Boolean)
     ```
     Called in `onResume()` (`nativeSetForeground(true)`) and `onPause()` (`nativeSetForeground(false)`).
   - In `crates/unscreen-app/src/platform/android.rs`:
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
   - **Background Tick Suspension (B-02 Fix)**: In `coordinator.rs`, at the top of `tick()`, return `Ok(None)` immediately if `!self.platform.is_foreground()`.
     - While backgrounded, `active_session.json` is preserved intact on disk.
     - On foreground resume, the first foreground tick reconciles `Completed`, writes history, clears `active_session.json`, enforces AC-2.3 (`current <= ended + 2`), and transitions to `CompletionView`.
     - If the process is killed (`R6_RESTART` or LMK), `restore_on_launch` reads `active_session.json` and reconciles it to `CompletedJustNow(log)`, rendering `CompletionView`.
   - In `coordinator.rs`: notifications are cancelled on explicit user actions in `start_session()` (after validation and snapshot commit succeed) and `dismiss_completion()`. Removed from `restore_on_launch` and `tick()`.
   - In `CompletionAlarmReceiver.java`: update `CHANNEL_ID` to `"unscreen_completion_channel_v2"`. Delete legacy channel `"unscreen_completion_channel"`. Query registered channel importance:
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

6. **Battery & Render Optimization (M8 & M6 Fixes)**:
   - In `App()`, gate coordinator write signal mutation on `coordinator.peek().active_session().is_some() && coordinator.peek().is_foreground()`.
   - Register context provider in `App()`: `use_context_provider(|| coordinator)`. Expose delegates `pub fn is_foreground(&self) -> bool` and `pub fn local_timezone_offset_secs(&self, epoch_secs: u64) -> i32` on `SessionCoordinator`.
   - In `HistoryView`, load history and summaries on mount using coordinator context.
   - Replace manual per-tick `thread::sleep` with direct async sleep `tokio::time::sleep(Duration::from_millis(500))`, removing dead `struct AsyncSleep` and unused async imports.

7. **Local Timezone Daily Bucketing (M7, M-04, NB-02 Fixes)**:
   - In `crates/unscreen-core/src/ports.rs`:
     - Manual `Default` for `MockPlatformServices` with `foreground: true` and `utc_offset_secs: 0`.
     - Override `is_foreground` and `local_timezone_offset_secs` on `MockPlatformServices`.
   - In `crates/unscreen-app/src/platform/mod.rs`: `#[cfg(not(target_os = "android"))] pub mod desktop;`.
   - In `crates/unscreen-app/src/platform/desktop.rs`: `DesktopPlatformServices` implements `PlatformServices` with no-op sensory stubs and resolves timezone via `chrono::Local.timestamp_opt(epoch_secs as i64, 0).earliest().map(|dt| dt.offset().local_minus_utc()).unwrap_or(0)`.
   - On Android: query `java.util.TimeZone.getDefault().getOffset((epoch_secs * 1000) as i64) / 1000`.

8. **Zero Network Boundary (INV-03) Clarification & Fail-Closed CI Enforcement (B8, B-03, NB-01, NM-01 Fixes)**:
   - `tungstenite` is recognized as a dormant transitive dependency included by `dioxus-devtools` through `dioxus-mobile`'s default features. INV-03 strictly guarantees that zero network permissions are declared in the merged Android APK manifest and zero network sockets or network requests are initiated by the application runtime.
   - Fail-closed CI check using latest build tools with direct file output (avoiding SIGPIPE under pipefail):
     ```bash
     mkdir -p /tmp/unscreen-verify
     BUILD_TOOLS_DIR=$(ls -d "$ANDROID_HOME/build-tools/"*/ | sort -V | tail -n1)
     "$BUILD_TOOLS_DIR/aapt2" dump permissions "$APK_PATH" > /tmp/unscreen-verify/perms.txt || exit 1
     grep -q "package: com.unscreen" /tmp/unscreen-verify/perms.txt || exit 1
     if grep -E "android.permission.INTERNET|android.permission.ACCESS_NETWORK_STATE|android.permission.ACCESS_WIFI_STATE" /tmp/unscreen-verify/perms.txt; then
         echo "FATAL: Forbidden network permissions declared in APK manifest!"
         exit 1
     fi
     ```
   - Wire `verify-apk.sh` into `.github/workflows/ci.yml` with step-level `ANDROID_NDK_HOME: ${{ steps.setup-ndk.outputs.ndk-path }}`.

## Invariant Amendments
* `INV-01 (Monotonic Clamping & Wall-Clock Domain)`: Clarified to allow async UI refresh timers (`tokio::time::sleep`) for UI repaint intervals, preserving the invariant that core domain state and remaining time calculations depend strictly on monotonic wall-clock epoch math.
* `INV-03 (Zero Network Boundary)`: Amended to formalize the APK manifest permission ban and prohibition of runtime network I/O, acknowledging dormant build-time transitive dependencies in upstream Dioxus.
* `INV-04 (Alarm Port, Permissions & Sensory Isolation)`:
  - `MainActivity` extends `dev.dioxus.main.WryActivity` with `android:launchMode="singleTask"`.
  - Platform floor raised to `minSdk 30` (Android 11).
  - Background sensory alerts are single-sourced to `NotificationChannel` (or fallback manual cues if notifications are disabled).
  - Background tick mutes live cues, suspends coordinator state mutation, and preserves the scheduled alarm for AlarmManager delivery.
  - Stale resume rule (AC-2.3) strictly applies to live cues upon foreground return.
  - Notifications persist until user interaction (`dismiss_completion` or `start_session`) and are not cleared by background state reconciliation.
* `INV-05 (Crash Recovery & Single-Source Launch Reconciliation)`:
  - Single-source launch reconciliation guarantees that uncompleted or background-completed sessions stored in `active_session.json` recover into `CompletedJustNow(log)` upon foreground launch across `R6_RESTART` and LMK.

## Consequences & Mitigations
* Clean boot into native Android WebView managed by Dioxus 0.6 on Android 11+ (API 30+).
* Zero JNI ClassLoader crashes or borrow checker errors.
* Guaranteed state recovery: `CompletionView` is preserved across background ticks, process restarts, and LMK.
* Zero duplicate chimes or phantom notifications.
* Zero idle CPU or disk thrashing.
* Strict fail-closed APK packaging verification in CI.
