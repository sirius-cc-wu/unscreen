---
type: "Architecture Decision"
title: "ADR-007: Per-Session Wake-Up Alarm Architecture and 7h Sleep Preset"
description: "Schedule wake-up sessions via AlarmManager.setAlarmClock(), isolate lock-screen ringing in a native mediaPlayback WakeupAlarmService and WakeupAlarmActivity, keep JNI bootstrap-safe, and model CompletionAlarmMode and DurationPreset::SevenHours in unscreen-core."
id: "ADR-007"
status: "accepted"
date: "2026-12-01"
supersedes: ""
superseded_by: ""
tags: [architecture, decision, rust, dioxus, android, wakeup-alarm, focus]
generated: { by: "agent/thinker", at: "2026-12-01T04:21:00+08:00" }
verified: { by: "operator:sirius + process:gate3-device", at: "2026-12-04T23:28:54+08:00" }
---

# ADR-007: Per-Session Wake-Up Alarm Architecture and 7h Sleep Preset

Status: accepted

Date: 2026-12-01

Amends: [ADR-001](adr-001-cross-platform-architecture.md) (INV-04 sensory background completion), [ADR-002](adr-002-canonical-dioxus-mobile-architecture.md) (alarm scheduling & classloader-safe JNI).

## Context

Unscreen's baseline completion cue fires a single notification chime and brief vibration via `CompletionAlarmReceiver` (`setExactAndAllowWhileIdle`). Users relying on Unscreen for naps or a 7-hour sleep cannot reliably wake up when the device is in Deep Doze, on Silent/Vibrate, or locked, and the maximum `120m` preset does not cover overnight sleep. Reusing `MainActivity` (`WryActivity` WebView) over the lock screen risks exposing launcher controls and fighting WebView pause/resume recovery, while Android 14 enforces strict foreground service types (`mediaPlayback`), `USE_FULL_SCREEN_INTENT` checks, and background service start exemptions.

## Decision

D1. **`AlarmManager.setAlarmClock()` for Wake-Up Sessions vs. `setExactAndAllowWhileIdle()` for Gentle Sessions.**
When `wake_up_alarm` is enabled (`CompletionAlarmMode::WakeUp`), `AndroidPlatformServices` schedules slot `1001` via `AlarmManager.setAlarmClock(AlarmClockInfo(targetMillis, showPendingIntent), pendingIntent)`; when disabled (`CompletionAlarmMode::Gentle`), it continues using `setExactAndAllowWhileIdle()`. `schedule_completion_alarm` constructs all replacement JNI objects (`Intent`, `AlarmManager`, `showIntent`, `showPendingIntent`, `AlarmClockInfo`) before cancelling any existing slot `1001` `PendingIntent`, so switching `Wake-Up: On -> Off` clears any status-bar alarm-clock badge while minimizing partial cancellation risk.
Reason: `setAlarmClock()` is Android's highest-priority wakeup signal through overnight Doze and grants an explicit background foreground-service start exemption on Android 14, whereas keeping `setExactAndAllowWhileIdle()` for normal focus sessions avoids unnecessary status-bar alarm icons.

D2. **Dedicated Native `WakeupAlarmService` (`mediaPlayback`) and `WakeupAlarmActivity` vs. Reusing `MainActivity`.**
Continuous Alarm-channel ringing (`AudioAttributes.USAGE_ALARM`), repeating vibration (`VibrationAttributes.USAGE_ALARM` on API 33+), partial wake lock, and the 300-second auto-silence safety cap run in a dedicated sensory-only Android `Service` (`WakeupAlarmService`, `foregroundServiceType="mediaPlayback"`). Lock-screen display runs in a dedicated pure-Kotlin `WakeupAlarmActivity` configured with `setShowWhenLocked(true)`, `setTurnScreenOn(true)`, `WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON`, Back disabled, and `KeyguardManager.requestDismissKeyguard(...)` explicitly forbidden, rendering only `"Focus Complete"` and `"Stop"` on `#000000`. It is paired with an ongoing alarm notification on `unscreen_wakeup_alarm_channel_v1` (`1002`, where the channel sets `setSound(null, null)` and `enableVibration(false)` so the active full-screen notification omits `NotificationCompat.Builder.setSilent(true)` and avoids Android 15/16 `VisualInterruptionDecisionProvider` FSI suppression) carrying a `"Stop"` broadcast action; on Android 14+ (`SDK_INT >= 34`), toggling `Wake-Up: On` checks `NotificationManager.canUseFullScreenIntent()` and opens `Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT` if not yet granted (essential for sideloaded APKs), while `MainActivity.onResume()` launches `WakeupAlarmActivity` whenever `WakeupAlarmService.isRinging()` if `POST_NOTIFICATIONS` or `fullScreenIntent` is denied.
Reason: Isolating lock-screen dismissal from `MainActivity` prevents bypassing the lock screen into launcher surfaces, keeps WebView lifecycle recovery untouched, ensures sideloaded users can grant full-screen lock-screen wake once, and ensures `"Stop"` stays reachable even when notifications are denied.

D3. **Bootstrap-ClassLoader-Safe JNI `Intent.setClassName`, Foreground `startService` / `stopService`, and Stop Precedence.**
`AndroidPlatformServices` must never invoke `JNIEnv::find_class` on `com.unscreen.*` classes from native threads; all alarm, receiver, and service intents are constructed using framework `Intent.setClassName(context, ...)` against the normative wire contract in the architecture blueprint. Foreground zero-crossing starts `WakeupAlarmService` with `context.startService` (`"started_as_foreground" = false`), while background alarm broadcasts use `ContextCompat.startForegroundService` (`"started_as_foreground" = true`) and promote `ServiceCompat.startForeground` unconditionally before deduplication exits. All `"Stop"` triggers (`WakeupAlarmActivity` button, notification broadcast `"com.unscreen.ACTION_STOP_WAKEUP_ALARM"`, and Rust `stop_wakeup_alarm()`) converge on `WakeupAlarmService.stop(context)` / `stopService(...)`, and `CompletionAlarmReceiver.onReceive` dispatches `"com.unscreen.ACTION_STOP_WAKEUP_ALARM"` before the `MainActivity.IS_FOREGROUNDED` early return.
Reason: Native Tokio threads attach with the system bootstrap `ClassLoader` (where `FindClass` on app classes fails), differentiating `startService` from `startForegroundService` prevents `ForegroundServiceDidNotStartInTimeException`, and handling `"Stop"` broadcasts before `IS_FOREGROUNDED` avoids silently dropping shade dismissals while foregrounded.

D4. **Typed `CompletionAlarmMode` Port, Backward-Compatible `FocusSession.wake_up_alarm`, and `DurationPreset::SevenHours`.**
`FocusSession` adds `#[serde(default)] pub wake_up_alarm: bool` (defaulting `false` on `start` and legacy snapshots), `PlatformServices` replaces boolean ambiguity with `CompletionAlarmMode { Gentle, WakeUp }` plus `start_wakeup_alarm` / `stop_wakeup_alarm`, and `DurationPreset` appends `SevenHours` (`25,200` seconds, `"7h"`) with pure `unscreen-core` formatting helpers (`H:MM:SS` / `MM:SS` and `{h}h {m:02}m {s:02}s`). `SessionCoordinator::set_wake_up_alarm` reuses existing `CoordinatorError::NoActiveSession` when idle, reschedules the OS alarm before persisting `active_session.json`, and attempts best-effort OS alarm rollback to `prev_mode` if either `schedule_completion_alarm(..., new_mode)` or `save_active` fails.
Reason: Pure domain modeling keeps `unscreen-core` zero-NDK and host-testable while guaranteeing fail-closed toggle durability and multi-hour readability.

### Invariants

- **I1 (Per-Session Opt-In Default):** Every `FocusSession::start` initializes `wake_up_alarm = false`, and deserializing snapshots without the field yields `false`.
- **I2 (Sensory-Only Native Isolation):** `CompletionAlarmReceiver`, `WakeupAlarmService`, and `WakeupAlarmActivity` never read or write `active_session.json` or `session_history.json`.
- **I3 (Single-Owner Idempotent Teardown & Deduplication):** `WakeupAlarmService` exclusively owns `MediaPlayer`, `Vibrator`, `AudioFocusRequest`, `WakeLock`, and the 300s timer. `onStartCommand` evaluates `session_id == -1L || session_id == lastStoppedSessionId` first (stopping cleanly without overwriting `lastStoppedSessionId` when `activeSessionId == -1L`, and ignoring without `stopSelf()` while `activeSessionId != -1L`), keeps ringing without `stopSelf()` when `session_id == activeSessionId`, and for a distinct `session_id` records `lastStoppedSessionId = activeSessionId` and tears down prior resources when `activeSessionId != -1L` before starting.
- **I4 (Air-Gapped & Scope-Bounded):** `AndroidManifest.xml` retains zero network permissions, `MainActivity` never sets `showWhenLocked`, `WakeupAlarmActivity` never calls `requestDismissKeyguard`, and zero snooze or picker controls exist.

## Consequences

- Android requires `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, and `USE_FULL_SCREEN_INTENT` permissions; on Android 14+ (`SDK_INT >= 34`), sideloaded APKs start with `USE_FULL_SCREEN_INTENT` runtime appop unset, so enabling `Wake-Up: On` checks `NotificationManager.canUseFullScreenIntent()` and opens `Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT` if needed. If `canUseFullScreenIntent()` remains denied, the channel-silenced ongoing `CATEGORY_ALARM` notification with `"Stop"` remains active, and if `POST_NOTIFICATIONS` is denied, opening `MainActivity` launches `WakeupAlarmActivity` immediately while ringing.
- `MockPlatformServices` and `DesktopPlatformServices` implement the updated `PlatformServices` signatures so all existing host tests compile and verify alarm mode switching and rollback deterministically.
- Accepted following Gate 2 qualification (`VERIFIED`) and Gate 3 live Android 16 (`SH-M27`) verification, including the Option A Settings deep-link check, the live `10m` background wake-up ring, automatic lock-screen `WakeupAlarmActivity` wake-up, Back-navigation lock, and `"Stop"` teardown test (see [qualification-wakeup-alarm.md](../verification/qualification-wakeup-alarm.md)).

## Trace

- Blueprint: [`docs/architecture/wakeup-alarm.md`](../architecture/wakeup-alarm.md)
- Requirements: [`docs/requirements/wakeup-alarm.md`](../requirements/wakeup-alarm.md)
- Intent: [`docs/intent/wakeup-alarm.md`](../intent/wakeup-alarm.md)
- Amended ADRs: [`ADR-001`](adr-001-cross-platform-architecture.md), [`ADR-002`](adr-002-canonical-dioxus-mobile-architecture.md)
