---
type: "Architecture"
title: "Unscreen Per-Session Wake-Up Alarm Architecture"
description: "Living subsystem architecture, Abstraction-to-Evidence Mapping, native Android wake-up and gentle vibration lifecycle, architecture rules (AW1-AW7), and operation contracts (OC-W1..OC-W5) for Unscreen's completion alerts and 7h sleep preset."
status: "accepted"
date: "2026-12-27"
tags: [architecture, rust, dioxus, android, wakeup-alarm, hexagonal]
generated: { by: "agent/thinker", at: "2026-12-01T04:18:00+08:00" }
---

# Unscreen Per-Session Wake-Up Alarm Architecture

Requirements: [Wake-Up Alarm Requirements](../requirements/wakeup-alarm.md)

---

## 1. Architectural Factors

| Factor | Requirement / Constraint | Design Choice & Verification Basis |
| :--- | :--- | :--- |
| **Deep Doze Overnight Reliability** | `7h` sleep and nap sessions with `Wake-Up: On` must fire reliably through Android Doze (`W5`, `W9`). | `setAlarmClock()` for `WakeUp` (high-priority wakeup + Android 14 FGS exemption); `setExactAndAllowWhileIdle()` for `Gentle` (`AW2`, `AW3`). |
| **Silent/Vibrate & Lock-Screen Wake** | `Wake-Up: On` must ring continuously on the Alarm stream, vibrate, and show a lock-screen `Stop` UI without snooze (`W5`, `W6`). | Dedicated native `WakeupAlarmService` (`mediaPlayback`, `USAGE_ALARM`) + `WakeupAlarmActivity` + ongoing `Stop` notification + 300s auto-silence (`AW3`, `AW4`, `AW5`). |
| **Noticeable Vibration-Only Gentle Completion** | `Wake-Up: Off` (`Gentle`) must be felt while reading another app, in Silent mode, or under standard DND without ignored chimes (`W4`). | Unconditional finite 3-pulse `USAGE_ALARM` waveform across background and foreground paired with silent `v3` heads-up channel (`AW7`). |
| **Bootstrap ClassLoader JNI Safety** | Worker threads attached via `AttachCurrentThread` cannot resolve app classes with `FindClass`. | Framework-only JNI classes and `Intent.setClassName(context, ...)` (`AW2`). |
| **Single-Source Storage & Idempotent Deduplication** | Native alarm components stay JSON-free (`W7`), and foreground/background paths must not double-fire or lose `wake_up_alarm` (`W3`). | `unscreen-core` owns `active_session.json` and `session_history.json`; `WakeupAlarmService` tracks `activeSessionId` / `lastStoppedSessionId` (`AW5`). |
| **Air-Gapped Privacy & Pure Core** | Zero network permissions (`W8`) and deterministic host testing without Android NDK or Dioxus runtime. | `AndroidManifest.xml` omits all network permissions (`AW3`); `unscreen-core` stays pure synchronous Rust (`AW1`). |

---

## 2. Abstraction-to-Evidence Mapping

| Abstraction | Governing requirement or standard | Existing types | Decision | Brief reason |
| :--- | :--- | :--- | :--- | :--- |
| `DurationPreset::SevenHours` & `format_countdown` / `format_remaining_duration` | `W9` (**project choice**) | `DurationPreset` ([`models.rs:12`](../../crates/unscreen-core/src/models.rs#L12)), `format_countdown` ([`active_view.rs:50`](../../crates/unscreen-app/src/views/active_view.rs#L50)), `format_remaining_duration` ([`friction_dialog.rs:12`](../../crates/unscreen-app/src/components/friction_dialog.rs#L12)) | `extend` / `introduce` | Adds `7h` (`25,200s`) in ascending order and pure shared formatters above `3599s`. |
| `FocusSession.wake_up_alarm` & `CompletionAlarmMode` | `W1`, `W3`–`W5` (**project choice**) | `FocusSession` ([`models.rs:83`](../../crates/unscreen-core/src/models.rs#L83)), `PlatformServices::schedule_completion_alarm` ([`ports.rs:55`](../../crates/unscreen-core/src/ports.rs#L55)) | `extend` / `introduce` | Persists per-session opt-in (`#[serde(default)]` false) and replaces raw booleans with typed `CompletionAlarmMode`. |
| `AlarmManager.setAlarmClock` vs `setExactAndAllowWhileIdle` | `W5`, `W9`; Android 14 exact-alarm FGS exemption (**verified** via developer.android.com) | `AndroidPlatformServices::schedule_completion_alarm` ([`android.rs:545`](../../crates/unscreen-app/src/platform/android.rs#L545)) | `extend` | High-priority Doze wakeup and FGS exemption for `WakeUp`; no alarm-clock badge for `Gentle`. |
| `WakeupAlarmService` (`mediaPlayback`, `USAGE_ALARM`) | `W5`–`W7`; Android 14 `FOREGROUND_SERVICE_MEDIA_PLAYBACK` & API 33+ `VibrationAttributes.USAGE_ALARM` (**verified** via developer.android.com) | `CompletionAlarmReceiver` ([`CompletionAlarmReceiver.java:21`](../../android/app/src/main/java/com/unscreen/CompletionAlarmReceiver.java#L21)) | `introduce` | Isolates looping Alarm-channel audio, repeating vibration, WakeLock, and 300s cap from `MainActivity`. |
| `WakeupAlarmActivity` (`showWhenLocked`, `turnScreenOn`, `FLAG_KEEP_SCREEN_ON`) | `W5`, `W6`; Android 14 `USE_FULL_SCREEN_INTENT`, `canUseFullScreenIntent()`, & `POST_NOTIFICATIONS` (**verified** via developer.android.com) | `MainActivity` ([`MainActivity.kt:9`](../../android/app/src/main/kotlin/com/unscreen/MainActivity.kt#L9)) | `introduce` | Isolates lock-screen `Stop` UI from `MainActivity` and keeps `"Stop"` reachable when notifications are denied. |
| Vibration-Only Gentle Completion | `W4` (**project choice**); Android 13+ background `BroadcastReceiver` `VibrationAttributes.USAGE_ALARM` & immutable `NotificationChannel` rules (**verified** via developer.android.com) | `CompletionAlarmReceiver` ([`CompletionAlarmReceiver.java:21`](../../android/app/src/main/java/com/unscreen/CompletionAlarmReceiver.java#L21)), `WakeupAlarmService.postSilentFallbackCompletionNotification` ([`WakeupAlarmService.kt:452`](../../android/app/src/main/kotlin/com/unscreen/WakeupAlarmService.kt#L452)), `AndroidPlatformServices::trigger_haptic` ([`android.rs:837`](../../crates/unscreen-app/src/platform/android.rs#L837)), `PlatformServices::trigger_haptic` ([`ports.rs:79`](../../crates/unscreen-core/src/ports.rs#L79)), `SessionCoordinator::tick` ([`coordinator.rs:203`](../../crates/unscreen-app/src/coordinator.rs#L203)) | `extend` / `replace` | Ensures tactile completion in background/Silent/DND via `USAGE_ALARM`, preserves heads-up peeking via silent `v3` channel, and removes unused completion audio port. |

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

- **Downward Dependency Rule:** `android/` and `crates/unscreen-app` depend downward on `crates/unscreen-core`, which has zero dependencies on `unscreen-app`, Dioxus, Tokio, or Android JNI.
- **Authority Split:** `unscreen-core` owns domain types, formatting helpers, `JsonStore`, and `PlatformServices`. `SessionCoordinator` owns `set_wake_up_alarm` rollback orchestration. Native Android classes own sensory playback/vibration, wake locks, and lock-screen dismissal UI.

---

## 4. Native Lifecycle & Verification Boundary

- **Single Resource Owner & Teardown (`WakeupAlarmService`):** Exclusively owns `MediaPlayer`, `Vibrator`, `AudioFocusRequest`, `PARTIAL_WAKE_LOCK` (`310_000L` ms timeout covering the `300_000L` ms auto-silence cap), and the auto-silence `Runnable`. `releaseResourcesAndStop(postFallbackCompletionNotification)` stops media/vibration, abandons audio focus, clears notification `1002`, releases the wake lock, records `lastStoppedSessionId = activeSessionId` only when `activeSessionId != -1L` before resetting `activeSessionId = -1L`, finishes any `WeakReference<WakeupAlarmActivity>`, optionally posts the shade-only silent fallback notification `1001` via `CompletionAlarmReceiver.ensureCompletionChannel`, and calls `stopForeground(STOP_FOREGROUND_REMOVE)` + `stopSelf()`.
- **Audio & Vibration Fallback Chain:** Wake-up audio tries `TYPE_ALARM` → `TYPE_RINGTONE` → `TYPE_NOTIFICATION` (`USAGE_ALARM`, looping, `AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE`), catching audio failures so vibration and `WakeupAlarmActivity` still proceed. Wake-up vibration loops `[0, 600, 400]` (`repeat = 0`) with `USAGE_ALARM`; Gentle vibration uses the finite 3-pulse contract in `AW7`.
- **Android 12–14 `startForeground` & Deduplication (`WakeupAlarmService.onStartCommand`):**
  1. When `started_as_foreground == true`, call `ServiceCompat.startForeground(..., FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)` unconditionally first (silent placeholder without `fullScreenIntent` when idle with missing/stopped `session_id`).
  2. For `session_id == -1L || session_id == lastStoppedSessionId`: stop cleanly without mutating `lastStoppedSessionId` if idle, or ignore without `stopSelf()` if another session is ringing.
  3. For `session_id == activeSessionId`: keep ringing uninterrupted (no `stopSelf()`).
  4. For a distinct new `session_id`: stop and record the previous active session if any, refresh `startForeground` with the new `session_id`, start audio/vibration/timer, and launch `WakeupAlarmActivity` if foregrounded.
- **Verification Boundary (Host-Testable vs. Target-Only):**
  - *Host-testable (`cargo test --workspace` + Android target clippy):* `DurationPreset::SevenHours`, formatting helpers, legacy JSON defaults, `SessionCoordinator` rollback/routing/stale-resume suppression (`OC-W1`–`OC-W4`), `AndroidManifest.xml` permissions/components, and source-contract assertions for `CompletionAlarmReceiver`, `WakeupAlarmService`, and `android.rs`.
  - *Target-only (live Android device):* `USAGE_ALARM` vibration feel in Silent/DND over another foreground app, `unscreen_completion_channel_v3` heads-up peeking & `v1`/`v2` deletion, Deep Doze `setAlarmClock` wakeup, lock-screen `WakeupAlarmActivity` wake/Back-lock, and Android 14+ `canUseFullScreenIntent()` Settings prompt.

---

## 5. Native Architecture Rules (`AW1`–`AW7`)

### AW1. Pure Core Preset, Formatting & Mode Port

`crates/unscreen-core` must remain pure synchronous Rust with zero Android/JNI, Dioxus, or async dependencies. `DurationPreset::SevenHours`, `FocusSession.wake_up_alarm`, `CompletionAlarmMode`, and `format_countdown` / `format_remaining_duration` must reside in `unscreen-core`, and all alarm transitions must pass through `PlatformServices`.

- Example: `crates/unscreen-core/Cargo.toml` lists only `serde`, `serde_json`, and `thiserror`; `format_countdown(3600)` returns `"1:00:00"` and `format_countdown(3599)` returns `"59:59"`.

### AW2. Bootstrap-ClassLoader-Safe JNI & Single-Intent Alarm Slot

`AndroidPlatformServices` must never call `JNIEnv::find_class` on `com.unscreen.*` classes from native threads; all alarm and service intents must use `Intent().setClassName(context, ...)` per Section 6. `schedule_completion_alarm` must construct all replacement JNI objects (`Intent`, `AlarmManager`, and for `WakeUp` the `showIntent`, `showPendingIntent`, `AlarmClockInfo`) before cancelling slot `1001` (`FLAG_NO_CREATE | FLAG_IMMUTABLE`), then schedule `setAlarmClock` (`WakeUp`) or `setExactAndAllowWhileIdle` (`Gentle`).

- Example: Toggling `Wake-Up: On` then `Off` clears the status-bar alarm-clock badge with zero `ClassNotFoundException` on native threads.

### AW3. Android 14 Foreground Service, Manifest Permissions & Channel Isolation

`AndroidManifest.xml` must declare `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `USE_FULL_SCREEN_INTENT`, `USE_EXACT_ALARM`, `SCHEDULE_EXACT_ALARM` (`maxSdkVersion="32"`), `VIBRATE`, `WAKE_LOCK`, and `POST_NOTIFICATIONS`; register `WakeupAlarmService` (`foregroundServiceType="mediaPlayback"`, `exported="false"`) and `WakeupAlarmActivity` (`showWhenLocked="true"`, `turnScreenOn="true"`, `launchMode="singleTop"`, `exported="false"`); and declare zero network permissions. `WakeupAlarmService` must route audio and vibration via `USAGE_ALARM`, silence active full-screen notification `1002` solely via channel `unscreen_wakeup_alarm_channel_v1` (`setSound(null, null)`, `enableVibration(false)`) without calling `.setSilent(true)` when `includeFullScreenIntent == true`, reserve `.setSilent(true)` for the idle placeholder and the shade-only 300s fallback notification `1001`, and auto-silence after `300_000` ms.

- Example: `AndroidManifest.xml` declares `foregroundServiceType="mediaPlayback"` on `.WakeupAlarmService`, `showWhenLocked="true"` on `.WakeupAlarmActivity`, and zero `INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE` permissions.

### AW4. Lock-Screen UI Isolation & Permission Recovery

`MainActivity` must never enable `showWhenLocked` or `turnScreenOn`. Only `WakeupAlarmActivity` may set `setShowWhenLocked(true)`, `setTurnScreenOn(true)`, and `FLAG_KEEP_SCREEN_ON`; it must never call `KeyguardManager.requestDismissKeyguard(...)`, and must render pure `#000000` text-only `"Focus Complete"` with a single `"Stop"` button, zero snooze controls, and Back disabled while active. `MainActivity.onResume()` must immediately launch `WakeupAlarmActivity` whenever `WakeupAlarmService.isRinging()`. On Android 14+ (`SDK_INT >= 34`), enabling `Wake-Up: On` must invoke `ensure_full_screen_intent_permission()` using framework-only JNI to open `android.settings.MANAGE_APP_USE_FULL_SCREEN_INTENT` with data URI `package:<packageName>` (`FLAG_ACTIVITY_NEW_TASK`) if `!canUseFullScreenIntent()`, failing open if unavailable.

- Example: When a `Wake-Up: On` session expires while locked, `WakeupAlarmActivity` wakes over the keyguard without dismissing it, ignores Back, and closes on `"Stop"`; opening `MainActivity` while ringing launches `WakeupAlarmActivity` even if notifications are denied.

### AW5. Sensory-Only Native Components, Stop Precedence & Deduplication

`CompletionAlarmReceiver`, `WakeupAlarmService`, and `WakeupAlarmActivity` must not read or write `active_session.json` or `session_history.json`. `CompletionAlarmReceiver.onReceive` must dispatch `"com.unscreen.ACTION_STOP_WAKEUP_ALARM"` to `WakeupAlarmService.stop(context)` before checking `MainActivity.IS_FOREGROUNDED`. `WakeupAlarmService.onStartCommand` must follow the Section 4 deduplication sequence.

- Example: Tapping notification `"Stop"` while `MainActivity.IS_FOREGROUNDED == true` stops `WakeupAlarmService` immediately; a stale duplicate after stop exits cleanly without touching `active_session.json`.

### AW6. Fail-Closed Toggle Persistence & Lifecycle Durability

`SessionCoordinator::set_wake_up_alarm(enabled)` must reschedule the OS alarm before atomically saving `active_session.json`. On either reschedule failure or `save_active` failure, it must attempt best-effort rollback to `prev_mode` and leave in-memory `wake_up_alarm` unchanged. Launcher navigation and lifecycle events (`Home`, `Back`, `Pause`, `Resume`, `AllApps`, app launch) must never reset `wake_up_alarm`.

- Example: When `JsonStore::save_active` returns `Err(StorageError::Io(_))` during `set_wake_up_alarm(true)`, the coordinator restores `CompletionAlarmMode::Gentle`, returns `Err(_)`, and leaves `wake_up_alarm == false`.

### AW7. Vibration-Only Gentle Completion, Silent `v3` Channel & Audio Removal

On `Gentle` completion (`wake_up_alarm == false`), `CompletionAlarmReceiver.onReceive` must acquire a 5s partial wake lock, unconditionally dispatch the finite 3-pulse waveform `[0, 350, 150, 350, 150, 500]` (repeat `-1`) via `VibratorManager` (API 31+) / `VIBRATOR_SERVICE` (API 30) with `VibrationAttributes.USAGE_ALARM` (API 33+) / `AudioAttributes.USAGE_ALARM` + `CONTENT_TYPE_SONIFICATION` (API 30–32), and post an `IMPORTANCE_HIGH` heads-up notification (`1001`, `NotificationCompat.Builder`, without `.setSilent(true)`) on `unscreen_completion_channel_v3` only when `areNotificationsEnabled()` is true. `CompletionAlarmReceiver.ensureCompletionChannel(notificationManager)` must delete `"unscreen_completion_channel"` and `"unscreen_completion_channel_v2"` and create `"unscreen_completion_channel_v3"` with `IMPORTANCE_HIGH`, `setSound(null, null)`, and `enableVibration(false)`. `WakeupAlarmService.postSilentFallbackCompletionNotification()` must delegate channel creation to `ensureCompletionChannel` and retain `.setSilent(true)`. `AndroidPlatformServices::trigger_haptic()` must dispatch the identical 3-pulse `USAGE_ALARM` waveform via framework-only JNI (`AW2`). `playNotificationSound()`, `PlatformServices::play_completion_sound()`, `PlatformError::Audio`, and `MockPlatformServices::sound_count` must not exist.

- Example: Completing a `Gentle` session in the background while reading Chrome in Silent or DND fires the 3-pulse `USAGE_ALARM` vibration and posts a silent heads-up banner on `unscreen_completion_channel_v3` (deleting `v1` and `v2`); completing with notifications disabled still fires the 3-pulse vibration with no notification; searching `crates/` finds zero references to `play_completion_sound`, `PlatformError::Audio`, or `sound_count`.

---

## 6. Boundary Types, Wire Contract & Operation Contracts (`OC-W1`–`OC-W5`)

### Core & Port Boundary Summary

| Symbol | Location | Contract |
| :--- | :--- | :--- |
| `DurationPreset` | `unscreen-core/src/models.rs` | 8 variants in `ALL` (`10m`–`120m`, `SevenHours` => `25_200s`, `"7h"`). |
| `CompletionAlarmMode` | `unscreen-core/src/models.rs` | `{ Gentle (#[default]), WakeUp }`; derived via `FocusSession::alarm_mode()`. |
| `FocusSession.wake_up_alarm` | `unscreen-core/src/models.rs` | `#[serde(default)] pub wake_up_alarm: bool` (`false` on `start` and legacy JSON). |
| `format_countdown` / `format_remaining_duration` | `unscreen-core/src/math.rs` | `>= 3600`: `H:MM:SS` / `{h}h {m:02}m {s:02}s`; `< 3600`: `MM:SS` / `{m}m {s:02}s`. |
| `PlatformServices` | `unscreen-core/src/ports.rs` | `schedule_completion_alarm(id, target_epoch_secs, mode)`, `start_wakeup_alarm(id)`, `stop_wakeup_alarm()`, `ensure_full_screen_intent_permission()`, `cancel_completion_alarm()`, `trigger_haptic()`, `cancel_notification()`. *(Removed: `play_completion_sound`, `PlatformError::Audio`, `MockPlatformServices::sound_count`.)* |
| `MockPlatformServices` | `unscreen-core/src/ports.rs` | Tracks `scheduled_alarms`, `wakeup_alarm_started`, `wakeup_alarm_stop_count`, `full_screen_intent_prompt_count`, `haptic_count`, `fail_wakeup_alarm`. |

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
| Completion Receiver (`Gentle`) -> `NotificationManager` & `Vibrator` | `unscreen_completion_channel_v3` (no `.setSilent(true)`) + `USAGE_ALARM` 3-pulse vibration (`AW7`) | opens `MainActivity` (if `areNotificationsEnabled()`) | — | Notif ID `1001` |
| 300s Auto-Silence Fallback -> `NotificationManager` | `unscreen_completion_channel_v3` (via `ensureCompletionChannel`, `.setSilent(true)`) | opens `MainActivity` | — | Notif ID `1001` |
| Rust `ensure_full_screen_intent_permission` -> Android Settings | Settings full-screen intent screen (API 34+ only when `!canUseFullScreenIntent()`) | `"android.settings.MANAGE_APP_USE_FULL_SCREEN_INTENT"` | Data URI `"package:<packageName>"` | — |

### Operation Contracts

- **`OC-W1` (`SessionCoordinator::set_wake_up_alarm(enabled)`):** Returns `Err(NoActiveSession)` when idle; idempotent `Ok(())` when unchanged. Otherwise reschedules `new_mode`, attempts best-effort rollback to `prev_mode` on either schedule error (`Err(Platform)`) or `save_active` error (`Err(Storage)`) without mutating `active_session`, and invokes `ensure_full_screen_intent_permission()` only after committing `enabled == true`.
- **`OC-W2` (`start_session` & `restore_on_launch`):** `start_session` initializes `wake_up_alarm = false` and schedules `Gentle`; `restore_on_launch(Resumed)` reschedules `session.alarm_mode()`.
- **`OC-W3` (`SessionCoordinator::tick`):** On `Completed(log)`, always cancels completion alarm. Only when `current_epoch_secs <= log.ended_at_epoch_secs + 2`: if `wake_up_alarm`, calls `start_wakeup_alarm(log.id)` (falling back to `trigger_haptic()` only on `Err`); else calls `trigger_haptic()`. Stale resumes (`> 2s`) and `CompletedJustNow` suppress all alert triggers.
- **`OC-W4` (`abandon` & `dismiss_completion`):** `abandon` cancels completion alarm and calls `stop_wakeup_alarm()`; `dismiss_completion` defensively calls `stop_wakeup_alarm()` alongside `cancel_notification()`.
- **`OC-W5` (Presentation Contracts):** `PresetPickerView` renders 8 `DurationPreset::ALL` chips in a 2×4 grid with no wake-up toggle. `ActiveSessionView` displays `format_countdown(remaining_secs)` (`3.25rem` when `>= 3600`, else `4rem`) and a single `#000000` text-only `"Wake-Up: Off"` / `"Wake-Up: On"` button below `"Turn screen off to focus"`. `FrictionDialog` formats via `format_remaining_duration(remaining_secs)`.

---

## 7. Use-Case (+1) Cross-View Trace

1. **Start & Opt-In:** User taps `7h` → `start_session` persists `wake_up_alarm: false` and schedules `Gentle` (`1001`); `ActiveSessionView` shows `"Target: 7h"`, `"7:00:00"`, `"Wake-Up: Off"`. Tapping `"Wake-Up: Off"` reschedules `setAlarmClock` (`WakeUp`) and persists `wake_up_alarm: true`.
2. **Overnight Doze & Lock-Screen Wake:** At `+25,200s`, `CompletionAlarmReceiver` starts `WakeupAlarmService` (`startForegroundService`), promotes notification `1002`, loops `USAGE_ALARM` audio/vibration, and wakes `WakeupAlarmActivity` (`"Focus Complete"`, `"Stop"`).
3. **Stop & Reconcile:** Tapping `"Stop"` tears down sensory resources, cancels `1002`, and finishes `WakeupAlarmActivity`. Resuming Unscreen logs one `Completed` record (`420m`), clears `active_session.json`, and renders `CompletionView` with zero replay.

---

## Accepted ADR Rationale

- Continuous lock-screen wake-up alarm architecture (`setAlarmClock`, `WakeupAlarmService`, `WakeupAlarmActivity`, bootstrap-safe JNI, `CompletionAlarmMode`, and `7h` preset): [`ADR-007`](../decisions/adr-007-wakeup-alarm-architecture.md).
- Vibration-only baseline `Gentle` completion (replacing the earlier gentle-chime / `unscreen_completion_channel_v2` clauses of `ADR-001` `INV-04` and `ADR-002` Section 5): [`ADR-009`](../decisions/adr-009-vibration-only-gentle-completion.md).
