---
type: "Architecture"
title: "Unscreen Per-Session Wake-Up Alarm Architecture"
description: "Living subsystem architecture, Abstraction-to-Evidence Mapping, native Android wake-up service/activity lifecycle, architecture rules (AW1-AW7), and operation contracts (OC-W1..OC-W5) for Unscreen's per-session wake-up alarm and 7h sleep preset."
status: "draft"
date: "2026-12-01"
tags: [architecture, rust, dioxus, android, wakeup-alarm, hexagonal]
generated: { by: "agent/thinker", at: "2026-12-01T04:18:00+08:00" }
---

# Unscreen Per-Session Wake-Up Alarm Architecture

Requirements: [Wake-Up Alarm Requirements](../requirements/wakeup-alarm.md)

---

## 1. Architectural Factors

| Factor | Requirement / Constraint | Design Choice & Verification Basis |
| :--- | :--- | :--- |
| **Deep Doze Overnight Reliability** | `7h` sleep and nap sessions with `Wake-Up: On` must fire reliably through Android Doze (`W5`, `W9`). | Schedule `WakeUp` sessions via `AlarmManager.setAlarmClock()` (high-priority wakeup + Android 14 FGS exemption) and `Gentle` sessions via `setExactAndAllowWhileIdle()`, constructing replacement JNI objects before cancelling slot `1001`. |
| **Silent/Vibrate & Lock-Screen Wake** | `Wake-Up: On` must ring continuously on the Alarm stream, vibrate, and show a lock-screen `Stop` UI without snooze (`W5`, `W6`). | `WakeupAlarmService` (`foregroundServiceType="mediaPlayback"`, `AudioAttributes.USAGE_ALARM`, `VibrationAttributes.USAGE_ALARM`) + dedicated native `WakeupAlarmActivity` (`showWhenLocked`, `turnScreenOn`, `FLAG_KEEP_SCREEN_ON`) + silent ongoing notification with `Stop` broadcast action and 300s auto-silence cap. |
| **Noticeable Vibration-Only Gentle Completion** | `Wake-Up: Off` (`Gentle`) must be felt while reading another app, in Silent mode, or under standard DND without playing ignored chimes (`W4`). | Always fire a finite 3-pulse `USAGE_ALARM` waveform (`[0, 350, 150, 350, 150, 500]`, repeat `-1`) via `VibrationAttributes.USAGE_ALARM` (API 33+) / `AudioAttributes.USAGE_ALARM` (API 30–32) in both `CompletionAlarmReceiver` and `AndroidPlatformServices::trigger_haptic()`, paired with silent channel `unscreen_completion_channel_v3` (`setSound(null, null)`, `enableVibration(false)`). |
| **Bootstrap ClassLoader JNI Safety** | JNI calls from Tokio/worker threads attached via `AttachCurrentThread` cannot resolve app classes with `FindClass`. | Never call `env.find_class("com/unscreen/...")` from Rust; construct framework `android.content.Intent` with `setClassName(context, ...)` using explicit wire literals across `AlarmManager` and `Context`. |
| **Single-Source Storage & Idempotent Deduplication** | Background receivers/services must not perform JSON I/O (`W7`), and foreground + background alarms must never double-fire or lose `wake_up_alarm` (`W3`). | Native alarm components stay sensory-only; `WakeupAlarmService` distinguishes ringing (`activeSessionId`) from stopped (`lastStoppedSessionId`) with `-1L` sentinel guards, while `unscreen-core` owns `active_session.json` and `session_history.json`. |
| **Air-Gapped Privacy & Pure Core** | Zero network permissions (`W8`) and deterministic host testing without Android NDK or Dioxus runtime. | `AndroidManifest.xml` adds only `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, and `USE_FULL_SCREEN_INTENT` (no network permissions); `unscreen-core` stays pure synchronous Rust. |

---

## 2. Abstraction-to-Evidence Mapping

| Abstraction | Governing requirement or standard | Existing types | Decision | Brief reason |
| :--- | :--- | :--- | :--- | :--- |
| `DurationPreset::SevenHours` & `format_countdown` / `format_remaining_duration` | `W9` (**project choice**) | `DurationPreset` ([`models.rs:12`](../../crates/unscreen-core/src/models.rs#L12)), inline `MM:SS` ([`active_view.rs:48-50`](../../crates/unscreen-app/src/views/active_view.rs#L48-L50)), `mins`/`secs` ([`friction_dialog.rs:11-12`](../../crates/unscreen-app/src/components/friction_dialog.rs#L11-L12)) | `extend` / `introduce` | Adds `7h` (`25,200s`) in ascending order and pure shared formatters for `H:MM:SS` / `{h}h {m:02}m {s:02}s` above `3599s`. |
| `FocusSession.wake_up_alarm` & `CompletionAlarmMode` | `W1`, `W3`, `W4`, `W5` (**project choice**) | `FocusSession` ([`models.rs:71`](../../crates/unscreen-core/src/models.rs#L71)), `PlatformServices::schedule_completion_alarm` ([`ports.rs:57`](../../crates/unscreen-core/src/ports.rs#L57)) | `extend` / `introduce` | Persists per-session opt-in (`#[serde(default)]` false) and replaces raw boolean ports with typed `CompletionAlarmMode`. |
| `AlarmManager.setAlarmClock` vs `setExactAndAllowWhileIdle` | `W5`, `W9`; Android 14 exact-alarm FGS exemption (**verified** via developer.android.com) | `AndroidPlatformServices::schedule_completion_alarm` ([`android.rs:261`](../../crates/unscreen-app/src/platform/android.rs#L261)) | `extend` | `setAlarmClock` guarantees Doze wakeup and exact-alarm FGS start exemption for `WakeUp` while `Gentle` keeps `setExactAndAllowWhileIdle`. |
| `WakeupAlarmService` (`mediaPlayback`, `USAGE_ALARM`) | `W5`, `W6`, `W7`; Android 14 `FOREGROUND_SERVICE_MEDIA_PLAYBACK` & API 33+ `VibrationAttributes.USAGE_ALARM` (**verified** via developer.android.com) | `CompletionAlarmReceiver` ([`CompletionAlarmReceiver.java:20`](../../android/app/src/main/java/com/unscreen/CompletionAlarmReceiver.java#L20)) | `introduce` | Owns looping Alarm-channel audio, repeating vibration, partial WakeLock, and 300s safety cap without keeping `MainActivity` awake. |
| `WakeupAlarmActivity` (`showWhenLocked`, `turnScreenOn`, `FLAG_KEEP_SCREEN_ON`) | `W5`, `W6`; Android 14 `USE_FULL_SCREEN_INTENT`, `canUseFullScreenIntent()`, & `POST_NOTIFICATIONS` runtime gate (**verified** via developer.android.com) | `MainActivity` ([`MainActivity.kt:9`](../../android/app/src/main/kotlin/com/unscreen/MainActivity.kt#L9)) | `introduce` | Isolates lock-screen dismissal UI from `MainActivity`; provides ongoing `Stop` notification fallback and `MainActivity.onResume()` recovery if `POST_NOTIFICATIONS` or full-screen intent is denied. |
| Vibration-Only Gentle Completion (`CompletionAlarmReceiver`, `AndroidPlatformServices::trigger_haptic`) | `W4` (**project choice**); Android 13+ background `BroadcastReceiver` `VibrationAttributes.USAGE_ALARM` & immutable `NotificationChannel` rules (**verified** via developer.android.com) | `CompletionAlarmReceiver` ([`CompletionAlarmReceiver.java:20`](../../android/app/src/main/java/com/unscreen/CompletionAlarmReceiver.java#L20)), `WakeupAlarmService.postSilentFallbackCompletionNotification` ([`WakeupAlarmService.kt:452`](../../android/app/src/main/kotlin/com/unscreen/WakeupAlarmService.kt#L452)), `AndroidPlatformServices::trigger_haptic` ([`android.rs:649`](../../crates/unscreen-app/src/platform/android.rs#L649)), `PlatformServices::play_completion_sound` ([`ports.rs:84`](../../crates/unscreen-core/src/ports.rs#L84)), `SessionCoordinator::tick` ([`coordinator.rs:234`](../../crates/unscreen-app/src/coordinator.rs#L234)) | `extend` / `replace` | Eliminates ignored chimes, fixes skipped custom vibration on the notifications-enabled path, prevents Android 13+ background `BroadcastReceiver` vibration drops, enforces a shared silent `v3` channel (`setSound(null, null)`, `enableVibration(false)`), and removes unused `play_completion_sound` / `PlatformError::Audio` / `sound_count`. |

---

## 3. Logical View, External Sequence & Dependency Boundaries

```mermaid
flowchart LR
    Native["Android Native (MainActivity.kt, CompletionAlarmReceiver.java, WakeupAlarmService.kt, WakeupAlarmActivity.kt)"]
    Adapters["Platform Adapters (AndroidPlatformServices, DesktopPlatformServices)"]
    App["Application and UI (SessionCoordinator, PresetPickerView, ActiveSessionView, FrictionDialog)"]
    Core["Domain Core and Ports (unscreen-core: DurationPreset, FocusSession, CompletionAlarmMode, JsonStore, PlatformServices)"]

    Native -->|JNI lifecycle & Alarm/Stop intents| Adapters
    App -->|orchestrates alarms & wake-up| Adapters
    App -->|depends on domain & storage| Core
    Adapters -->|implements PlatformServices| Core
```

```mermaid
sequenceDiagram
    participant User
    participant App as SessionCoordinator / UI
    participant Android as AndroidPlatformServices / AlarmManager
    participant Native as Receiver / WakeupAlarmService / WakeupAlarmActivity

    User->>App: Tap 'Wake-Up: Off' during active session
    App->>Android: schedule_completion_alarm(id, target_end, WakeUp)
    Android->>Android: Cancel slot 1001, then setAlarmClock(target_end)
    App->>App: Persist active_session.json (wake_up_alarm = true)
    Note over Native: Device sleeps, target_end arrives in Deep Doze
    Android->>Native: Broadcast ACTION_SESSION_COMPLETED (wake_up_alarm = true)
    Native->>Native: startForegroundService then startForeground(mediaPlayback)
    Native->>Native: Loop STREAM_ALARM + VibrationAttributes.USAGE_ALARM + full-screen Intent
    Native->>User: Display OLED WakeupAlarmActivity (Stop) + ongoing notification
    User->>Native: Tap Stop (or 300s auto-silence fires)
    Native->>Native: releaseResourcesAndStop(false), finish WakeupAlarmActivity
    User->>App: Open/resume MainActivity
    App->>App: restore_on_launch / tick logs 1 Completed record, CompletionView (no re-ring)
```

- **Downward Dependency Rule:** `android/` and `crates/unscreen-app` depend downward on `crates/unscreen-core`. `crates/unscreen-core` has zero dependencies on `unscreen-app`, Dioxus, Tokio, or Android JNI.
- **Authority Split:** `unscreen-core` owns `DurationPreset`, `FocusSession`, `CompletionAlarmMode`, countdown formatting helpers, `JsonStore`, and `PlatformServices`. `SessionCoordinator` owns `set_wake_up_alarm` rollback orchestration. Native Android classes own only sensory playback/vibration, wake locks, and the lock-screen dismissal UI.

---

## 4. Resource & Memory Lifecycle & Type-Anchored Invariants

### Type-Anchored Invariants
- **`CompletionAlarmMode { Gentle, WakeUp }`**: Replaces boolean flags on `PlatformServices::schedule_completion_alarm`, forcing every caller and mock to choose the delivery contract explicitly.
- **`FocusSession::alarm_mode(&self) -> CompletionAlarmMode`**: Derives alarm mode directly from `#[serde(default)] pub wake_up_alarm: bool` (`false` when missing in legacy JSON).
- **`CoordinatorError::NoActiveSession`**: Reuses existing `CoordinatorError::NoActiveSession` ([`coordinator.rs:51`](../../crates/unscreen-app/src/coordinator.rs#L51)) when toggling wake-up while idle, separating missing-session errors from `AlreadyActive` / `BlockedDuringFocus`.

### Native Android Alarm Lifecycle (`WakeupAlarmService` & `WakeupAlarmActivity`)
- **Single Resource Owner:** `WakeupAlarmService` exclusively owns `mediaPlayer: MediaPlayer?`, `vibrator: Vibrator?`, `audioFocusRequest: AudioFocusRequest?`, `wakeLock: PowerManager.WakeLock?` (`PARTIAL_WAKE_LOCK`, acquired with `310_000L` ms timeout covering the `300_000L` ms cap), and the `Handler(Looper.getMainLooper())` auto-silence `Runnable`.
- **Idempotent Teardown (`releaseResourcesAndStop(postFallbackCompletionNotification: Boolean)`):** Stops/releases `MediaPlayer`, cancels `Vibrator`, abandons `AudioFocusRequest`, removes the auto-silence callback, clears the ongoing alarm notification (`WAKEUP_NOTIFICATION_ID = 1002`), releases `WakeLock`, updates `lastStoppedSessionId = activeSessionId` only when `activeSessionId != -1L` and resets `activeSessionId = -1L`, finishes any weak-referenced `WakeupAlarmActivity`, and calls `stopForeground(STOP_FOREGROUND_REMOVE)` + `stopSelf()`. Called by `WakeupAlarmService.stop(context)` (`false`), 300s auto-silence (`true`, creating the silent channel via `CompletionAlarmReceiver.ensureCompletionChannel(notificationManager)` and posting a silent completion notification on `unscreen_completion_channel_v3` / `NOTIFICATION_ID = 1001`), and `onDestroy()` (`false`, so `stopService()` performs identical cleanup without clobbering `lastStoppedSessionId`).
- **Activity Lifecycle Safety:** `WakeupAlarmService` stores `WeakReference<WakeupAlarmActivity>` (registered in `onCreate()`, cleared in `onDestroy()`) so stopping from `WakeupAlarmActivity`'s `"Stop"` button (`WakeupAlarmService.stop(this)`), the notification `"Stop"` action, 300s auto-silence, or Rust `stop_wakeup_alarm()` always stops the service, clears notification `1002`, and finishes `WakeupAlarmActivity` without retaining strong references.
- **Silent Ongoing Alarm Channel, Broadcast `"Stop"` & `POST_NOTIFICATIONS` Denial Recovery:** `WakeupAlarmService` registers `unscreen_wakeup_alarm_channel_v1` (`IMPORTANCE_HIGH`, `setSound(null, null)`, `enableVibration(false)` so the notification never duplicates `MediaPlayer`/`Vibrator` cues). The ongoing notification (`WAKEUP_NOTIFICATION_ID = 1002`, `CATEGORY_ALARM`, `setOngoing(true)`, `setFullScreenIntent(fullScreenPendingIntent, true)`, `setContentIntent(fullScreenPendingIntent)`, request code `1005`) relies solely on channel `unscreen_wakeup_alarm_channel_v1` for silence and **must not** call `.setSilent(true)` when `includeFullScreenIntent == true`, because Android SystemUI suppresses both `fullScreenIntent` and heads-up peeking (`PEEK`) when `NotificationCompat.Builder.setSilent(true)` sets `GROUP_ALERT_SUMMARY` + `GROUP_KEY_SILENT` (`.setSilent(true)` is reserved strictly for the idle placeholder when `includeFullScreenIntent == false` and the shade-only 300s fallback notification `1001` in `WakeupAlarmService`). It attaches a `"Stop"` action built with `PendingIntent.getBroadcast` (`WAKEUP_STOP_REQUEST_CODE = 1003`, action `"com.unscreen.ACTION_STOP_WAKEUP_ALARM"`) targeting `CompletionAlarmReceiver`. `CompletionAlarmReceiver.onReceive` **must** check and dispatch `"com.unscreen.ACTION_STOP_WAKEUP_ALARM"` (`WakeupAlarmService.stop(context)`) **before** the `if (MainActivity.IS_FOREGROUNDED) return;` guard so tapping `"Stop"` in the shade works whether Unscreen is foregrounded or backgrounded (and avoids `BackgroundServiceStartNotAllowedException`). Because denying `POST_NOTIFICATIONS` on Android 13–14 suppresses both notification `1002` and its `fullScreenIntent` even while `WakeupAlarmService` rings, `MainActivity.onResume()` **must** check `WakeupAlarmService.isRinging()` and immediately launch `WakeupAlarmActivity` (`FLAG_ACTIVITY_NEW_TASK`) so opening Unscreen always provides an explicit `"Stop"` screen.
- **Silent Gentle Completion Channel & Finite 3-Pulse `USAGE_ALARM` Vibration:** `CompletionAlarmReceiver` owns `public static final String CHANNEL_ID = "unscreen_completion_channel_v3";` and exposes `public static void ensureCompletionChannel(NotificationManager notificationManager)` which, on API 26+, deletes legacy channels `"unscreen_completion_channel"` and `"unscreen_completion_channel_v2"` and creates `CHANNEL_ID` with `IMPORTANCE_HIGH`, `setSound(null, null)`, and `enableVibration(false)` so the OS notification banner never chimes or double-vibrates. `CompletionAlarmReceiver.postNotification(context)` uses `NotificationCompat.Builder` (migrating off `android.app.Notification.Builder`), calls `ensureCompletionChannel(notificationManager)`, and **must not** call `.setSilent(true)` so `IMPORTANCE_HIGH` heads-up peeking works over other apps while remaining silent via `unscreen_completion_channel_v3`. `WakeupAlarmService.postSilentFallbackCompletionNotification()` also calls `CompletionAlarmReceiver.ensureCompletionChannel(notificationManager)` and retains `.setSilent(true)` because the 300s auto-silence fallback is intentionally shade-only (never peeking or ringing). On `Gentle` completion (`wake_up_alarm == false`), `CompletionAlarmReceiver.onReceive` always acquires the 5s partial wake lock, calls `triggerVibration(context)` unconditionally regardless of notification permission or channel importance, and calls `postNotification(context)` only when `NotificationManagerCompat.from(context).areNotificationsEnabled()` is true (no `playNotificationSound()`). Both `CompletionAlarmReceiver.triggerVibration(context)` and `AndroidPlatformServices::trigger_haptic()` (using framework-only JNI classes per `AW2`) dispatch the identical finite non-looping 3-pulse waveform `longArrayOf(0L, 350L, 150L, 350L, 150L, 500L)` (repeat `-1`) via `VibratorManager` (API 31+) / `VIBRATOR_SERVICE` (API 30) with `VibrationAttributes.USAGE_ALARM` (API 33+) / `AudioAttributes.USAGE_ALARM` (API 30–32).
- **Android 12–14 `startForeground` & `session_id` Deduplication:**
  - `WakeupAlarmService.Companion` tracks `@Volatile var activeSessionId: Long = -1L` and `@Volatile var lastStoppedSessionId: Long = -1L`, exposing `@JvmStatic fun isRinging(): Boolean = activeSessionId != -1L` and `@JvmStatic fun stop(context: Context)`. Missing extras (`sessionId == -1L`) never match `-1L` sentinels and are ignored safely after any mandatory `startForeground` promotion.
  - **Background Path (`CompletionAlarmReceiver`):** When `action == "com.unscreen.ACTION_SESSION_COMPLETED"` and `wake_up_alarm` extra is `true`, skips if `MainActivity.IS_FOREGROUNDED`, `sessionId == -1L`, `sessionId == WakeupAlarmService.activeSessionId`, or `sessionId == WakeupAlarmService.lastStoppedSessionId`; otherwise calls `ContextCompat.startForegroundService` with `"started_as_foreground" = true`.
  - **Foreground Path (`AndroidPlatformServices::start_wakeup_alarm`):** Called only while `is_foreground() == true`; calls `context.startService` with `"started_as_foreground" = false` and `"session_id" = session_id`.
  - **Service Entry (`WakeupAlarmService.onStartCommand`):**
    1. Whenever `"started_as_foreground" == true`, call `ServiceCompat.startForeground(this, WAKEUP_NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)` **unconditionally first** so Android 12–14 never throws `ForegroundServiceDidNotStartInTimeException`: when `activeSessionId == -1L && (sessionId == -1L || sessionId == lastStoppedSessionId)`, build a minimal silent placeholder notification `1002` **without** `fullScreenIntent`; otherwise build notification `1002` with `if (activeSessionId != -1L) activeSessionId else sessionId`.
    2. If `sessionId == -1L || sessionId == lastStoppedSessionId`:
       - If `activeSessionId == -1L`: call `stopForeground(STOP_FOREGROUND_REMOVE)` (when promoted) and `stopSelf()` without mutating `lastStoppedSessionId`, and return `START_NOT_STICKY`.
       - Else (`activeSessionId != -1L`): ignore and keep the active session ringing (return `START_NOT_STICKY` **without** calling `stopSelf()`).
    3. Else if `sessionId == activeSessionId` (already actively ringing for this session): keep audio/vibration/timer running uninterrupted and return `START_NOT_STICKY` **without** calling `stopSelf()`.
    4. Else (`sessionId != -1L && sessionId != lastStoppedSessionId && sessionId != activeSessionId`): if `activeSessionId != -1L`, record `lastStoppedSessionId = activeSessionId` and release prior media/vibration/timer/wakeLock resources; then unconditionally call `ServiceCompat.startForeground(this, WAKEUP_NOTIFICATION_ID, notificationForNewSession, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)` with the new `sessionId` (refreshing notification `1002` and `PendingIntent` `1005`), set `activeSessionId = sessionId`, start audio/vibration/timer, and launch `WakeupAlarmActivity` when foregrounded (relying on `fullScreenIntent` when backgrounded).
- **Audio & Vibration Fallback Chain:** Audio resolves `RingtoneManager.getDefaultUri(TYPE_ALARM)` -> fallback `TYPE_RINGTONE` -> fallback `TYPE_NOTIFICATION`, configured with `AudioAttributes.USAGE_ALARM` + `CONTENT_TYPE_SONIFICATION`, `isLooping = true`, and `AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE`. Vibration resolves `VibratorManager` (API 31+) / `VIBRATOR_SERVICE` (API 30) with waveform `[0, 600, 400]` (repeat `0`) using `VibrationAttributes.USAGE_ALARM` (API 33+) or `AudioAttributes.USAGE_ALARM` (API 30–32). Audio preparation failures are caught so vibration and `WakeupAlarmActivity` still execute.
- **Lock-Screen `WakeupAlarmActivity`:** Minimal `AppCompatActivity` calling `setShowWhenLocked(true)`, `setTurnScreenOn(true)`, and `window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)` (explicitly **forbidding** `KeyguardManager.requestDismissKeyguard(...)`), rendering `#000000` background, white `"Focus Complete"` text, and a single `"Stop"` button invoking `WakeupAlarmService.stop(this)` (zero snooze, zero icons), and registering `OnBackPressedCallback(true)` as a no-op so Back swipes cannot hide an active ringing alarm.
- **Single-Slot Alarm Switching (`ALARM_REQUEST_CODE = 1001`):** `AndroidPlatformServices::schedule_completion_alarm` **must** construct all replacement JNI objects (`Intent`, `AlarmManager`, and for `WakeUp` the `showIntent`, `showPendingIntent`, and `AlarmClockInfo`) **before** cancelling any existing slot `1001` `PendingIntent` (`FLAG_NO_CREATE | FLAG_IMMUTABLE` -> `AlarmManager.cancel` + `pendingIntent.cancel()`), and then schedule `AlarmManager.setAlarmClock(AlarmClockInfo(targetMillis, showPendingIntent), pendingIntent)` (`WakeUp`, `SHOW_ALARM_REQUEST_CODE = 1004` targeting `MainActivity`) or `AlarmManager.setExactAndAllowWhileIdle(RTC_WAKEUP, targetMillis, pendingIntent)` (`Gentle`), preventing stale status-bar alarm-clock badges when toggling `WakeUp -> Gentle`.

---

## 5. Native Architecture Rules (`AW1`–`AW7`)

### AW1. Pure Core Preset, Formatting & Mode Port

`crates/unscreen-core` must remain pure synchronous Rust with zero Android/JNI, Dioxus, or async dependencies. `DurationPreset::SevenHours`, `FocusSession.wake_up_alarm`, `CompletionAlarmMode`, and shared `format_countdown` / `format_remaining_duration` helpers must reside in `unscreen-core`, and all alarm scheduling/playback transitions must pass through `PlatformServices`.

- Example: Inspecting `crates/unscreen-core/Cargo.toml` shows only `serde`, `serde_json`, and `thiserror`, and `format_countdown(3600)` returns `"1:00:00"` while `format_countdown(3599)` returns `"59:59"`.

### AW2. Bootstrap-ClassLoader-Safe JNI & Single-Intent Alarm Slot

`AndroidPlatformServices` must never call `JNIEnv::find_class` on `com.unscreen.*` classes from native threads. All alarm and service intents must use `Intent().setClassName(context, ...)` matching the normative Cross-Layer Intent Wire Contract (Section 6). `schedule_completion_alarm` must construct all replacement JNI objects before cancelling slot `1001` and registering the new alarm.

- Example: Toggling `Wake-Up: On` then `Wake-Up: Off` on Android constructs the replacement `Intent` and `AlarmManager` objects before cancelling slot `1001` and registering `setExactAndAllowWhileIdle`, leaving zero active `setAlarmClock` icon in the status bar and zero `ClassNotFoundException` on native threads.

### AW3. Android 14 Foreground Service, Manifest Permissions & Channel Isolation

`AndroidManifest.xml` must declare `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, and `USE_FULL_SCREEN_INTENT` alongside `USE_EXACT_ALARM`, `SCHEDULE_EXACT_ALARM` (`maxSdkVersion="32"`), `VIBRATE`, `WAKE_LOCK`, and `POST_NOTIFICATIONS`; must register `WakeupAlarmService` (`foregroundServiceType="mediaPlayback"`, `exported="false"`) and `WakeupAlarmActivity` (`showWhenLocked="true"`, `turnScreenOn="true"`, `launchMode="singleTop"`, `exported="false"`); and must declare zero network permissions. `WakeupAlarmService` must route audio and vibration via `USAGE_ALARM`, achieve silence on active full-screen notification `1002` solely via channel `unscreen_wakeup_alarm_channel_v1` (`setSound(null, null)`, `enableVibration(false)`) without calling `.setSilent(true)` when `includeFullScreenIntent == true` (reserving `.setSilent(true)` for the idle placeholder and the shade-only 300s auto-silence fallback notification `1001`), and auto-silence after `300_000` ms while posting a silent shade-only completion notification on `unscreen_completion_channel_v3` (`1001`).

- Example: Inspecting `AndroidManifest.xml` verifies `foregroundServiceType="mediaPlayback"` on `.WakeupAlarmService`, `showWhenLocked="true"` on `.WakeupAlarmActivity`, and zero `INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE` permissions.

### AW4. Lock-Screen UI Isolation & `POST_NOTIFICATIONS` / Full-Screen Intent Recovery

`MainActivity` must never enable `showWhenLocked` or `turnScreenOn`. Only `WakeupAlarmActivity` may render over the lock screen using `setShowWhenLocked(true)`, `setTurnScreenOn(true)`, and `WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON`, and must **never** call `KeyguardManager.requestDismissKeyguard(...)`. `WakeupAlarmActivity` must present pure `#000000` text-only `"Focus Complete"` status with a single `"Stop"` action, zero snooze controls, and Back navigation disabled while active. In `MainActivity.onResume()`, if `WakeupAlarmService.isRinging()`, `MainActivity` must immediately launch `WakeupAlarmActivity` so `"Stop"` remains reachable even when `POST_NOTIFICATIONS` or `fullScreenIntent` is denied.

On Android 14+ (`Build.VERSION.SDK_INT >= 34`), when enabling `Wake-Up: On`, `AndroidPlatformServices::ensure_full_screen_intent_permission()` must check `NotificationManager.canUseFullScreenIntent()` and, if `false`, launch `Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT` (`"android.settings.MANAGE_APP_USE_FULL_SCREEN_INTENT"`) with data URI `"package:<packageName>"` and `Intent.FLAG_ACTIVITY_NEW_TASK` using only Android framework JNI classes (`AW2`), failing open (best-effort) if the Settings activity is unavailable.

- Example: When a `Wake-Up: On` session expires while locked, `WakeupAlarmActivity` wakes the screen showing `"Focus Complete"` and `"Stop"` on `#000000` without dismissing the keyguard; pressing Back does not hide it, tapping `"Stop"` finishes `WakeupAlarmActivity` without exposing launcher controls, and opening `MainActivity` while ringing launches `WakeupAlarmActivity` even if notifications were denied.

### AW5. Sensory-Only Native Alarm Components, Stop Precedence & Idempotent Deduplication

`CompletionAlarmReceiver`, `WakeupAlarmService`, and `WakeupAlarmActivity` must remain sensory-only and must not read or write `active_session.json` or `session_history.json`. `CompletionAlarmReceiver.onReceive` must dispatch `"com.unscreen.ACTION_STOP_WAKEUP_ALARM"` to `WakeupAlarmService.stop(context)` **before** checking `MainActivity.IS_FOREGROUNDED`. `WakeupAlarmService.onStartCommand` must promote `startForeground` unconditionally whenever `"started_as_foreground" == true` (omitting `fullScreenIntent` on idle early-exit placeholders when `activeSessionId == -1L && (session_id == -1L || session_id == lastStoppedSessionId)`), evaluate `session_id == -1L || session_id == lastStoppedSessionId` first (stopping cleanly without mutating `lastStoppedSessionId` when `activeSessionId == -1L`, and ignoring without calling `stopSelf()` while `activeSessionId != -1L`), keep ringing (no `stopSelf()`) when `session_id == activeSessionId`, and for a genuinely distinct `session_id` record `lastStoppedSessionId = activeSessionId` and release prior session resources when `activeSessionId != -1L` before refreshing `startForeground` with the new `session_id`.

- Example: If `WakeupAlarmService` is ringing for `session_id = 42` and receives either a duplicate start for `42` or `start_wakeup_alarm(42)` on resume, it keeps ringing uninterrupted; if the user taps notification `"Stop"` while `MainActivity.IS_FOREGROUNDED == true`, `CompletionAlarmReceiver` stops `WakeupAlarmService` immediately; and if a stale duplicate arrives after `42` stopped, it promotes `startForeground` (if foreground-started) and stops cleanly without touching `active_session.json`.

### AW6. Fail-Closed Toggle Persistence & Lifecycle Durability

`SessionCoordinator::set_wake_up_alarm(enabled)` must reschedule the OS alarm via `PlatformServices::schedule_completion_alarm` before atomically saving `active_session.json`. If `schedule_completion_alarm(..., new_mode)` fails, it must attempt best-effort rollback to `prev_mode` and return `Err(CoordinatorError::Platform(_))` without mutating `active_session`; if `save_active` fails, it must restore `prev_mode` and keep the previous in-memory `wake_up_alarm` state. Navigation and lifecycle events (`Home`, `Back`, `Pause`, `Resume`, `AllApps`, app launch) must never reset `wake_up_alarm`.

- Example: Given `wake_up_alarm == false` and either `schedule_completion_alarm(true)` failing after slot cancellation or `JsonStore::save_active` returning `Err(StorageError::Io(_))`, `set_wake_up_alarm(true)` attempts best-effort reschedule of `CompletionAlarmMode::Gentle`, returns `Err(_)`, and leaves `active_session().unwrap().wake_up_alarm == false`.

### AW7. Vibration-Only Gentle Completion, Silent `v3` Channel & Anti-Phantom Audio Removal

On `Gentle` completion (`wake_up_alarm == false`), `CompletionAlarmReceiver.onReceive` must acquire the 5s partial wake lock, unconditionally invoke explicit finite 3-pulse vibration (`[0, 350, 150, 350, 150, 500]`, repeat `-1`) via `VibratorManager` (API 31+) / `VIBRATOR_SERVICE` (API 30) with `VibrationAttributes.USAGE_ALARM` (API 33+) / `AudioAttributes.USAGE_ALARM` (API 30–32), post an `IMPORTANCE_HIGH` heads-up notification (`NOTIFICATION_ID = 1001`, via `NotificationCompat.Builder`, **without** `.setSilent(true)` so SystemUI heads-up peeking works while channel silence prevents chimes/double-buzz) on `unscreen_completion_channel_v3` only when `NotificationManagerCompat.from(context).areNotificationsEnabled()` is true, and must not retain `playNotificationSound()`. `CompletionAlarmReceiver.ensureCompletionChannel(notificationManager)` must delete legacy channels `"unscreen_completion_channel"` and `"unscreen_completion_channel_v2"` and create `"unscreen_completion_channel_v3"` with `IMPORTANCE_HIGH`, `setSound(null, null)`, and `enableVibration(false)`. `WakeupAlarmService.postSilentFallbackCompletionNotification()` must delegate channel creation to `CompletionAlarmReceiver.ensureCompletionChannel(notificationManager)` and retain `.setSilent(true)` for shade-only fallback display. `AndroidPlatformServices::trigger_haptic()` must dispatch the identical 3-pulse waveform with `USAGE_ALARM` attributes via framework-only JNI (`AW2`), and `PlatformServices::play_completion_sound()`, `PlatformError::Audio`, and `MockPlatformServices::sound_count` must be removed with zero residual audio stubs across `crates/`.

- Example: Completing a `Gentle` session in the background while reading Chrome in Silent mode or DND triggers the finite 3-pulse `USAGE_ALARM` vibration and posts a silent heads-up banner on `unscreen_completion_channel_v3` (deleting `v1` and `v2`); completing with notifications disabled still triggers the 3-pulse vibration without posting a notification; and searching `crates/` finds zero references to `play_completion_sound`, `PlatformError::Audio`, or `sound_count`.

---

## 6. Boundary Types & Operation Contracts (`OC-W1`–`OC-W5`)

### Core & Port Signatures

```rust
// crates/unscreen-core/src/models.rs
pub enum DurationPreset {
    TenMinutes, TwentyMinutes, ThirtyMinutes, FortyFiveMinutes,
    SixtyMinutes, NinetyMinutes, OneHundredTwentyMinutes, SevenHours,
} // ALL: [DurationPreset; 8]; SevenHours => 25_200 secs, "7h"

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CompletionAlarmMode {
    #[default]
    Gentle,
    WakeUp,
}

pub struct FocusSession {
    pub id: SessionId,
    pub preset: DurationPreset,
    pub started_at_epoch_secs: u64,
    pub target_end_epoch_secs: u64,
    pub last_known_remaining_secs: u32,
    pub state: SessionState,
    #[serde(default)]
    pub wake_up_alarm: bool, // false on FocusSession::start(...)
}
impl FocusSession {
    pub fn alarm_mode(&self) -> CompletionAlarmMode;
}

// crates/unscreen-core/src/math.rs
pub fn format_countdown(remaining_secs: u32) -> String;          // >=3600 -> H:MM:SS, else MM:SS
pub fn format_remaining_duration(remaining_secs: u32) -> String; // >=3600 -> "{h}h {m:02}m {s:02}s", else "{m}m {s:02}s"

// crates/unscreen-core/src/ports.rs
pub trait PlatformServices: Send + Sync {
    fn schedule_completion_alarm(
        &self,
        session_id: SessionId,
        target_epoch_secs: u64,
        mode: CompletionAlarmMode,
    ) -> Result<(), PlatformError>;
    fn start_wakeup_alarm(&self, _session_id: SessionId) -> Result<(), PlatformError> { Ok(()) }
    fn stop_wakeup_alarm(&self) -> Result<(), PlatformError> { Ok(()) }
    fn ensure_full_screen_intent_permission(&self) {}
    // existing cancel_completion_alarm, trigger_haptic, cancel_notification, ...
}
// Removed: PlatformServices::play_completion_sound, PlatformError::Audio, MockPlatformServices::sound_count
// MockPlatformServices additions:
//   pub scheduled_alarms: Mutex<Vec<(SessionId, u64, CompletionAlarmMode)>>,
//   pub wakeup_alarm_started: Mutex<Vec<SessionId>>,
//   pub wakeup_alarm_stop_count: Mutex<usize>,
//   pub full_screen_intent_prompt_count: Mutex<usize>,
//   pub fail_wakeup_alarm: Mutex<bool>,

// crates/unscreen-app/src/coordinator.rs
// Reuses existing CoordinatorError::NoActiveSession
```

### Cross-Layer Intent & Notification Wire Contract

| Caller -> Target | Component / Delivery | Action String | Extras (Key: Type) | Request Code / Notif ID |
| :--- | :--- | :--- | :--- | :--- |
| Rust `schedule_completion_alarm` -> `AlarmManager` | `com.unscreen.CompletionAlarmReceiver` (`getBroadcast`) | `"com.unscreen.ACTION_SESSION_COMPLETED"` | `"session_id": Long`, `"wake_up_alarm": Boolean` | Request code `1001` |
| Rust `AlarmClockInfo` showIntent -> `MainActivity` | `com.unscreen.MainActivity` (`getActivity`) | default launch | — | Request code `1004` |
| `CompletionAlarmReceiver` -> `WakeupAlarmService` | `com.unscreen.WakeupAlarmService` (`startForegroundService`) | `"com.unscreen.ACTION_START_WAKEUP_ALARM"` | `"session_id": Long`, `"started_as_foreground": Boolean` (`true`) | Notif ID `1002` (`unscreen_wakeup_alarm_channel_v1`) |
| Rust `start_wakeup_alarm` -> `WakeupAlarmService` | `com.unscreen.WakeupAlarmService` (`startService`) | `"com.unscreen.ACTION_START_WAKEUP_ALARM"` | `"session_id": Long`, `"started_as_foreground": Boolean` (`false`) | Notif ID `1002` |
| Rust `stop_wakeup_alarm` / `WakeupAlarmActivity` `"Stop"` -> `WakeupAlarmService` | `WakeupAlarmService.stop(context)` / `stopService` | — | — | Clears Notif ID `1002` |
| Notification `"Stop"` -> `CompletionAlarmReceiver` | `com.unscreen.CompletionAlarmReceiver` (`getBroadcast`) | `"com.unscreen.ACTION_STOP_WAKEUP_ALARM"` | — | Request code `1003` |
| Ongoing Notification `fullScreenIntent` & `contentIntent` -> `WakeupAlarmActivity` | `com.unscreen.WakeupAlarmActivity` (`getActivity`) | default activity | `"session_id": Long` | Request code `1005` |
| Completion Receiver (`Gentle`) -> `NotificationManager` & `Vibrator` | `unscreen_completion_channel_v3` (`IMPORTANCE_HIGH`, `setSound(null, null)`, `enableVibration(false)`, `NotificationCompat.Builder`, **no** `.setSilent(true)` so heads-up peeking works) + `USAGE_ALARM` finite 3-pulse vibration (`[0, 350, 150, 350, 150, 500]`, repeat `-1`) | opens `MainActivity` (notification posted only if `areNotificationsEnabled()`) | — | Notif ID `1001` |
| 300s Auto-Silence Fallback -> `NotificationManager` | `unscreen_completion_channel_v3` (via `CompletionAlarmReceiver.ensureCompletionChannel`, `.setSilent(true)` shade-only) | opens `MainActivity` | — | Notif ID `1001` |
| Rust `ensure_full_screen_intent_permission` -> Android Settings | Settings full-screen intent screen (`startActivity`, `FLAG_ACTIVITY_NEW_TASK`, API 34+ only when `!canUseFullScreenIntent()`) | `"android.settings.MANAGE_APP_USE_FULL_SCREEN_INTENT"` | Data URI `"package:<packageName>"` | — |

### Operation Contracts

#### `OC-W1`: `SessionCoordinator::set_wake_up_alarm(&mut self, enabled: bool) -> Result<(), CoordinatorError>`
- If `self.active_session.is_none()`, must return `Err(CoordinatorError::NoActiveSession)` without calling `PlatformServices` or `JsonStore`.
- If `session.wake_up_alarm == enabled`, must return `Ok(())` as an idempotent no-op.
- Otherwise must compute `prev_mode = session.alarm_mode()` and `new_mode = if enabled { WakeUp } else { Gentle }`, and call `self.platform.schedule_completion_alarm(session.id, session.target_end_epoch_secs, new_mode)`. If that returns `Err(e)`, must attempt best-effort rollback `let _ = self.platform.schedule_completion_alarm(session.id, session.target_end_epoch_secs, prev_mode);`, keep `self.active_session` unchanged, and return `Err(CoordinatorError::Platform(e))`.
- Once rescheduling succeeds, must clone the session with `updated.wake_up_alarm = enabled` and call `self.store.save_active(&updated)`. If `save_active` fails, must roll back the OS alarm via `let _ = self.platform.schedule_completion_alarm(session.id, session.target_end_epoch_secs, prev_mode);` without mutating `self.active_session` and return `Err(CoordinatorError::Storage(_))`.
- After `save_active(&updated)` succeeds and `self.active_session = Some(updated)` is committed, if `enabled == true`, `set_wake_up_alarm` must invoke `self.platform.ensure_full_screen_intent_permission()` (best-effort; never called on idempotent no-op, `enabled == false`, scheduling/storage errors, or `restore_on_launch`).
- Example: Calling `set_wake_up_alarm(true)` during a `7h` session schedules `(id, target_end, CompletionAlarmMode::WakeUp)`, saves `wake_up_alarm: true` in `active_session.json`, and invokes `ensure_full_screen_intent_permission()`; if scheduling or saving fails, best-effort rollback restores `Gentle`, leaves `wake_up_alarm == false`, and skips `ensure_full_screen_intent_permission()`.

#### `OC-W2`: `SessionCoordinator::start_session` & `restore_on_launch` Alarm-Mode Propagation
- `start_session` must initialize `FocusSession` with `wake_up_alarm = false` and schedule `CompletionAlarmMode::Gentle`.
- `restore_on_launch` on `SessionRestoreResult::Resumed(session)` must reschedule `session.alarm_mode()` (`WakeUp` if `session.wake_up_alarm`, else `Gentle`), preserving `wake_up_alarm` across process death and reboots.
- Example: Killing the app while `wake_up_alarm == true` and calling `restore_on_launch` reschedules `CompletionAlarmMode::WakeUp` for the restored session.

#### `OC-W3`: `SessionCoordinator::tick` Completion Alert Routing
- On `SessionTickResult::Completed(log)` inside `tick`: always call `cancel_completion_alarm()`.
- Only when `current_epoch_secs <= log.ended_at_epoch_secs + 2` (stale-resume suppression):
  - If `session.wake_up_alarm`: call `self.platform.start_wakeup_alarm(log.id)` (falls back to `trigger_haptic()` only if `start_wakeup_alarm` returns `Err`).
  - Else: call `trigger_haptic()`.
- When `current_epoch_secs > log.ended_at_epoch_secs + 2` (or inside `restore_on_launch` `CompletedJustNow`), must not call `start_wakeup_alarm` or `trigger_haptic`.
- Example: Foreground `tick` at `target_end` with `wake_up_alarm == true` calls `start_wakeup_alarm(log.id)` once with zero `trigger_haptic()` call; foreground `tick` with `wake_up_alarm == false` (or `start_wakeup_alarm` returning `Err`) calls `trigger_haptic()` only; resuming 60s after `target_end` suppresses all completion alert triggers.

#### `OC-W4`: `SessionCoordinator::abandon` & `dismiss_completion` Cleanup
- `abandon` must cancel the completion alarm, must not start wake-up alerting, and `dismiss_completion` must defensively call `stop_wakeup_alarm()` alongside `cancel_notification()`.
- Example: Tapping `Return` on `CompletionView` cancels any residual notification and invokes `stop_wakeup_alarm()`.

#### `OC-W5`: `ActiveSessionView`, `PresetPickerView` & `FrictionDialog` Presentation Contracts
- `PresetPickerView` renders all 8 `DurationPreset::ALL` chips (`10m`–`120m`, `7h`) in a 2×4 grid with no wake-up toggle.
- `ActiveSessionView` accepts `wake_up_alarm: bool` and `on_toggle_wake_up: EventHandler<bool>`, renders `format_countdown(remaining_secs)` (`3.25rem` font when `remaining_secs >= 3600`, `4rem` when `< 3600`), and renders a single `#000000` text-only toggle button directly under `"Turn screen off to focus"` displaying `"Wake-Up: Off"` or `"Wake-Up: On"` (zero icons).
- `FrictionDialog` formats remaining time via `format_remaining_duration(remaining_secs)` (`"6h 45m 00s remaining"` vs `"15m 00s remaining"`).

---

## 7. Use-Case (+1) Cross-View Trace

**Scenario:** Start a 7-hour sleep session, toggle `Wake-Up: On`, sleep through Deep Doze, tap `Stop` on lock screen, and verify `CompletionView`.

1. **Start & Opt-In (`PresetPickerView` -> `ActiveSessionView` -> `SessionCoordinator`):** User taps `7h`. `start_session` creates `FocusSession { wake_up_alarm: false }`, schedules `Gentle` (`1001`), saves `active_session.json`, and `ActiveSessionView` displays `"Target: 7h"`, `"7:00:00"`, and `"Wake-Up: Off"`. User taps `"Wake-Up: Off"` -> `set_wake_up_alarm(true)` cancels `1001`, schedules `setAlarmClock` (`WakeUp`), persists `wake_up_alarm: true`, and UI updates to `"Wake-Up: On"`.
2. **Overnight Doze & Lock-Screen Wake (`AlarmManager` -> `CompletionAlarmReceiver` -> `WakeupAlarmService` -> `WakeupAlarmActivity`):** At `+25,200s`, `AlarmManager` wakes the device, `CompletionAlarmReceiver` starts `WakeupAlarmService` via `startForegroundService`, `WakeupAlarmService` promotes `mediaPlayback` foreground notification (`1002`), loops `TYPE_ALARM` on `USAGE_ALARM` + `VibrationAttributes.USAGE_ALARM`, and launches `WakeupAlarmActivity` over the lock screen showing `"Focus Complete"` and `"Stop"`.
3. **Stop & Single-Source Reconcile (`WakeupAlarmActivity` -> `MainActivity` -> `SessionCoordinator`):** User taps `"Stop"`, silencing audio/vibration, cancelling `1002`, and finishing `WakeupAlarmActivity`. User unlocks and opens Unscreen; `restore_on_launch` / `reconcile_nav_wakeup` writes one `Completed` `SessionLog` (`420m`), clears `active_session.json`, and renders `CompletionView` (`420 min`, `"Preset: 7h"`) with zero duplicate audio.

---

## Pending ADR Supersessions

- This design overrides `ADR-001` (`INV-04` gentle audio chime clause) and `ADR-002` (Section 5 `unscreen_completion_channel_v2` / `playNotificationSound` fallback clause) by moving baseline `Gentle` completion strictly to vibration-only (`USAGE_ALARM` finite 3-pulse waveform) with silent channel `unscreen_completion_channel_v3` and removing `PlatformServices::play_completion_sound()` / `PlatformError::Audio`.
- Existing accepted ADR files in `docs/decisions/` remain untouched here; a concise post-implementation ADR recording this supersession will be authored after implementation verification.
