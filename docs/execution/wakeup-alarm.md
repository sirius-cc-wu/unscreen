---
type: "Execution Plan"
title: "Slice Plan: Per-Session Wake-Up Alarm & 7h Sleep Preset"
description: "Just-in-time Stage 4 Builder plan implementing per-session wake-up alarm opt-in, 7h sleep preset with multi-hour formatting, Android 14 WakeupAlarmService/WakeupAlarmActivity, and full host test coverage."
status: "accepted"
date: "2026-12-02"
tags: [execution, wakeup-alarm, android, rust, dioxus, tdd]
generated: { by: "agent/thinker", at: "2026-12-02T01:40:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-02T01:22:37+08:00" }
---

# Slice Plan: Per-Session Wake-Up Alarm & `7h` Sleep Preset

- **Confirmed Intent:** [docs/intent/wakeup-alarm.md](../intent/wakeup-alarm.md)
- **Requirements:** [docs/requirements/wakeup-alarm.md](../requirements/wakeup-alarm.md) (`W1`–`W9`)
- **Living Architecture:** [docs/architecture/wakeup-alarm.md](../architecture/wakeup-alarm.md) (`AW1`–`AW6`, `OC-W1`–`OC-W5`, Cross-Layer Intent Wire Contract)
- **Decision Record:** [ADR-007](../decisions/adr-007-wakeup-alarm-architecture.md) (`D1`–`D4`, `I1`–`I4`)

---

## Deliverables & Exact File/Symbol Checklist

### 1. `unscreen-core` Domain, Formatting & Port Seam (`crates/unscreen-core/src/{models.rs, math.rs, ports.rs, lib.rs}`, `crates/unscreen-core/tests/{domain_tests.rs, storage_tests.rs}`)
- **`models.rs`**:
  - Add `DurationPreset::SevenHours` (`25_200` secs, `"7h"`) appended after `OneHundredTwentyMinutes`, updating `DurationPreset::ALL` to `[DurationPreset; 8]`.
  - Add `#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)] pub enum CompletionAlarmMode { #[default] Gentle, WakeUp }`.
  - Add `#[serde(default)] pub wake_up_alarm: bool` to `FocusSession` (initialized `false` in `FocusSession::start`), plus `pub fn alarm_mode(&self) -> CompletionAlarmMode`.
- **`math.rs`**:
  - Add `pub fn format_countdown(remaining_secs: u32) -> String` (`>= 3600` -> `"{h}:{m:02}:{s:02}"`, `< 3600` -> `"{m:02}:{s:02}"`).
  - Add `pub fn format_remaining_duration(remaining_secs: u32) -> String` (`>= 3600` -> `"{h}h {m:02}m {s:02}s"`, `< 3600` -> `"{m}m {s:02}s"`).
- **`ports.rs` & `lib.rs`**:
  - Update `PlatformServices::schedule_completion_alarm(&self, session_id: SessionId, target_epoch_secs: u64, mode: CompletionAlarmMode) -> Result<(), PlatformError>`.
  - Add default trait methods `start_wakeup_alarm(&self, _session_id: SessionId) -> Result<(), PlatformError> { Ok(()) }` and `stop_wakeup_alarm(&self) -> Result<(), PlatformError> { Ok(()) }`.
  - Update `MockPlatformServices` (keeping a single configurable fake per `T3`, never multiplying stub structs):
    - `pub scheduled_alarms: Mutex<Vec<(SessionId, u64, CompletionAlarmMode)>>`
    - `pub wakeup_alarm_started: Mutex<Vec<SessionId>>`
    - `pub wakeup_alarm_stop_count: Mutex<usize>`
    - `pub fail_wakeup_alarm: Mutex<bool>` (`set_fail_wakeup_alarm(&self, fail: bool)`)
    - Optional sequence/fail-after-N-calls hook on `fail_alarm` (or `set_fail_next_n_alarms` / countdown) if needed to test rollback cleanly without extra mock structs.
  - Re-export `CompletionAlarmMode`, `format_countdown`, and `format_remaining_duration` from `crates/unscreen-core/src/lib.rs`.
- **Core Tests**:
  - Update `crates/unscreen-core/tests/domain_tests.rs` (`DurationPreset::ALL.len() == 8`, `SevenHours`, `FocusSession::start` default `wake_up_alarm == false`, `alarm_mode()`).
  - Add `format_countdown` (`0`, `59`, `3599 -> "59:59"`, `3600 -> "1:00:00"`, `25200 -> "7:00:00"`) and `format_remaining_duration` (`900 -> "15m 00s"`, `3599 -> "59m 59s"`, `3600 -> "1h 00m 00s"`, `24300 -> "6h 45m 00s"`) unit tests in `math.rs` or `domain_tests.rs`.
  - Add legacy JSON deserialization test in `crates/unscreen-core/tests/storage_tests.rs` proving an `active_session.json` without `"wake_up_alarm"` loads with `wake_up_alarm == false`.

### 2. `unscreen-app` Coordinator, Desktop Adapter & UI (`crates/unscreen-app/src/{coordinator.rs, lib.rs, views/active_view.rs, components/friction_dialog.rs, platform/desktop.rs}`, `crates/unscreen-app/tests/{coordinator_tests.rs, view_tests.rs}`)
- **`coordinator.rs`**:
  - Implement `pub fn set_wake_up_alarm(&mut self, enabled: bool) -> Result<(), CoordinatorError>` (`OC-W1`, `AW6`):
    - Reuse existing `CoordinatorError::NoActiveSession` when `self.active_session.is_none()`.
    - Idempotent `Ok(())` no-op if `session.wake_up_alarm == enabled`.
    - Compute `prev_mode = session.alarm_mode()` and `new_mode`; call `self.platform.schedule_completion_alarm(session.id, session.target_end_epoch_secs, new_mode)`. On `Err(e)`, attempt best-effort rollback `let _ = self.platform.schedule_completion_alarm(session.id, session.target_end_epoch_secs, prev_mode);`, leave `self.active_session` untouched, and return `Err(CoordinatorError::Platform(e))`.
    - Clone session with `updated.wake_up_alarm = enabled`, call `self.store.save_active(&updated)`. On `Err(e)`, attempt best-effort rollback to `prev_mode`, leave `self.active_session` untouched, and return `Err(CoordinatorError::Storage(e))`.
    - Commit `self.active_session = Some(updated)`.
  - Update `start_session` (`CompletionAlarmMode::Gentle`) and `restore_on_launch` (`Resumed` reschedules `active_session.alarm_mode()`; `CompletedJustNow` cancels alarm and never triggers wake-up/gentle audio).
  - Update `tick` (`OC-W3`): on `Completed(log)`, always cancel completion alarm; if `current_epoch_secs <= log.ended_at_epoch_secs + 2`: when `session.wake_up_alarm`, call `self.platform.start_wakeup_alarm(log.id)` (falling back to `trigger_haptic()` + `play_completion_sound()` only if `start_wakeup_alarm` returns `Err`); else call `trigger_haptic()` + `play_completion_sound()`.
  - Update `abandon` & `dismiss_completion` (`OC-W4`): defensively call `let _ = self.platform.stop_wakeup_alarm();`.
- **UI & Desktop Adapter**:
  - `views/active_view.rs`: accept `wake_up_alarm: bool` and `on_toggle_wake_up: EventHandler<bool>`; render `format_countdown(remaining_secs)` (`3.25rem` font when `remaining_secs >= 3600`, `4rem` when `< 3600`); render a single `#000000` text-only button directly under `"Turn screen off to focus"` displaying `"Wake-Up: On"` or `"Wake-Up: Off"` with zero icons/badges (`W2`, `OC-W5`).
  - `lib.rs`: pass `wake_up_alarm` (`active.wake_up_alarm`) and `on_toggle_wake_up` calling `coordinator.write().set_wake_up_alarm(enabled)` (logging errors via `log_unexpected_coordinator_error`).
  - `components/friction_dialog.rs`: replace inline `mins`/`secs` math with `unscreen_core::format_remaining_duration(remaining_secs)`.
  - `platform/desktop.rs`: update `schedule_completion_alarm` signature and implement `start_wakeup_alarm` / `stop_wakeup_alarm` no-ops.
- **Host Tests (`coordinator_tests.rs`, `view_tests.rs`)**:
  - Update existing `scheduled_alarms` 3-tuple assertions in `coordinator_tests.rs` and `ActiveSessionView` callers in `view_tests.rs` (Watchpoint #6).
  - Add behavioral tests covering `W1`–`W9` and `OC-W1`–`OC-W5` (including fail-closed rollback on both `schedule_completion_alarm` failure and `save_active` failure, `restore_on_launch` durability, `tick` WakeUp vs Gentle & stale-resume > 2s suppression, fallback to gentle cues on `start_wakeup_alarm` `Err`, `dismiss_completion` calling `stop_wakeup_alarm()`, `7h` grid & `H:MM:SS` / `6h 45m 00s` rendering).

### 3. `unscreen-app` Android JNI Adapter (`crates/unscreen-app/src/platform/android.rs`)
- Raise `with_env_and_context`'s `with_local_frame` capacity from `32` to `64` (Watchpoint #9).
- Never call `JNIEnv::find_class` on `com.unscreen.*` classes (`AW2`).
- Update `schedule_completion_alarm(session_id, target_epoch_secs, mode)`:
  - Construct ALL replacement JNI objects FIRST (`Intent` targeting `com.unscreen.CompletionAlarmReceiver`, action `"com.unscreen.ACTION_SESSION_COMPLETED"`, `"session_id": Long`, `"wake_up_alarm": Boolean`; `AlarmManager`; and for `WakeUp` the `showIntent` targeting `com.unscreen.MainActivity`, `showPendingIntent` with `SHOW_ALARM_REQUEST_CODE = 1004`, and `AlarmManager$AlarmClockInfo`), **before** cancelling any existing slot `1001` `PendingIntent` (`FLAG_NO_CREATE | FLAG_IMMUTABLE` -> `cancel` + `cancel()`).
  - Create broadcast `PendingIntent` (`ALARM_REQUEST_CODE = 1001`, `FLAG_UPDATE_CURRENT | FLAG_IMMUTABLE`) and invoke `AlarmManager.setAlarmClock` (`WakeUp`) or `AlarmManager.setExactAndAllowWhileIdle` (`Gentle`).
- Implement `start_wakeup_alarm(session_id)`: build `Intent` via `setClassName(context, "com.unscreen.WakeupAlarmService")`, `setAction("com.unscreen.ACTION_START_WAKEUP_ALARM")`, `"session_id": Long`, `"started_as_foreground": Boolean(false)`, and invoke `context.startService(intent)` (catching/mapping `IllegalStateException` if `onPause` raced — Watchpoint #5).
- Implement `stop_wakeup_alarm()`: build `Intent` via `setClassName(context, "com.unscreen.WakeupAlarmService")` and invoke `context.stopService(intent)`.

### 4. Android Native Components & Manifest (`android/app/src/main/...`, `crates/unscreen-app/tests/manifest_tests.rs`)
- **`AndroidManifest.xml` & `manifest_tests.rs`**:
  - Add `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, and `USE_FULL_SCREEN_INTENT` (zero network permissions!).
  - Register `<service android:name=".WakeupAlarmService" android:exported="false" android:foregroundServiceType="mediaPlayback" />`.
  - Register `<activity android:name=".WakeupAlarmActivity" android:exported="false" android:excludeFromRecents="true" android:launchMode="singleTop" android:showWhenLocked="true" android:turnScreenOn="true" android:taskAffinity="" android:theme="@style/WakeupAlarmTheme" />`.
  - Update `crates/unscreen-app/tests/manifest_tests.rs` (3-arg `schedule_completion_alarm`, 3-tuple `scheduled_alarms`, and manifest checks for new permissions, service, activity, and zero network permissions).
- **`res/values/styles.xml`** (Watchpoint #4):
  - Add `WakeupAlarmTheme` (`parent="Theme.AppCompat.NoActionBar"`) with pure `#000000` `android:windowBackground`, `android:statusBarColor`, and `android:navigationBarColor`.
- **`CompletionAlarmReceiver.java`**:
  - Check `ACTION_STOP_WAKEUP_ALARM` (`"com.unscreen.ACTION_STOP_WAKEUP_ALARM"`) **before** `if (MainActivity.IS_FOREGROUNDED) return;` and call `WakeupAlarmService.stop(context)`.
  - For `"com.unscreen.ACTION_SESSION_COMPLETED"`: after `MainActivity.IS_FOREGROUNDED` guard, check `wake_up_alarm` boolean extra (`false` default). If `true`: skip if `sessionId == -1L`, `sessionId == WakeupAlarmService.activeSessionId`, or `sessionId == WakeupAlarmService.lastStoppedSessionId`; otherwise call `ContextCompat.startForegroundService` targeting `WakeupAlarmService` with `"com.unscreen.ACTION_START_WAKEUP_ALARM"`, `"session_id" = sessionId`, `"started_as_foreground" = true`. If `false`: keep existing gentle one-shot completion behavior unchanged.
- **`WakeupAlarmService.kt`** (NEW, sensory-only — zero JSON I/O):
  - Companion (`@JvmField @Volatile` `activeSessionId: Long = -1L`, `@JvmField @Volatile` `lastStoppedSessionId: Long = -1L`, `@JvmStatic fun isRinging(): Boolean`, `@JvmStatic fun stop(context: Context)` with Watchpoints #7 & #8/#15 synchronous teardown before finishing `WakeupAlarmActivity`).
  - Channel `unscreen_wakeup_alarm_channel_v1` (`IMPORTANCE_HIGH`, `setSound(null, null)`, `enableVibration(false)`), notification ID `1002`, broadcast `"Stop"` action (`1003`, `"com.unscreen.ACTION_STOP_WAKEUP_ALARM"`), `fullScreenIntent` & `contentIntent` (`1005`, `WakeupAlarmActivity` with `"session_id"`).
  - Exact 4-step `onStartCommand`:
    1. If `"started_as_foreground" == true`, unconditionally call `ServiceCompat.startForeground(this, 1002, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)` first (omitting `fullScreenIntent` on idle early-exit placeholders when `activeSessionId == -1L && (sessionId == -1L || sessionId == lastStoppedSessionId)`, else using `if (activeSessionId != -1L) activeSessionId else sessionId` — Watchpoint #11).
    2. If `sessionId == -1L || sessionId == lastStoppedSessionId`: if `activeSessionId == -1L`, `stopForeground(STOP_FOREGROUND_REMOVE)` (when promoted) + `stopSelf(startId)` (Watchpoint #12) without mutating `lastStoppedSessionId`, return `START_NOT_STICKY`; else (`activeSessionId != -1L`) ignore and keep active session ringing (`START_NOT_STICKY`, no `stopSelf`).
    3. Else if `sessionId == activeSessionId`: keep ringing uninterrupted, return `START_NOT_STICKY` (no `stopSelf`).
    4. Else (`sessionId` genuinely new): if `activeSessionId != -1L`, record `lastStoppedSessionId = activeSessionId` and tear down prior `MediaPlayer`, `Vibrator`, `AudioFocusRequest`, `Handler`, and `WakeLock` (Watchpoint #14); unconditionally call `ServiceCompat.startForeground(...)` with new `sessionId`; set `activeSessionId = sessionId`; acquire `310_000L` ms `PARTIAL_WAKE_LOCK`, loop `TYPE_ALARM` (fallback `TYPE_RINGTONE` -> `TYPE_NOTIFICATION`) with `AudioAttributes.USAGE_ALARM` + `AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE` (catch audio errors so vibration/activity still run), start repeating `[0, 600, 400]` vibration (`VibrationAttributes.USAGE_ALARM` API 33+ / `AudioAttributes.USAGE_ALARM` API 30–32), schedule `300_000L` ms auto-silence timer, and launch `WakeupAlarmActivity` (`FLAG_ACTIVITY_NEW_TASK`) when `MainActivity.IS_FOREGROUNDED` (relying on `fullScreenIntent` in background).
  - Single idempotent `releaseResourcesAndStop(postFallbackCompletionNotification: Boolean)`: only updates `lastStoppedSessionId = activeSessionId` when `activeSessionId != -1L` (Watchpoint #1); `300s` auto-silence passes `true`, creating `unscreen_completion_channel_v2` with audible `IMPORTANCE_HIGH` / `enableVibration(true)` if missing and posting `setSilent(true)` notification `1001` (Watchpoints #3 & #10).
- **`WakeupAlarmActivity.kt`** (NEW, pure OLED `#000000` `AppCompatActivity`):
  - Watchpoint #13: check `if (!WakeupAlarmService.isRinging()) { finish(); return }` in `onCreate()`, register `WeakReference`, call `setShowWhenLocked(true)`, `setTurnScreenOn(true)`, `window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)` (NEVER `requestDismissKeyguard`), disable Back via `OnBackPressedCallback(true)`, render `#000000` layout with white `"Focus Complete"` and single `"Stop"` button invoking `WakeupAlarmService.stop(this)` (zero snooze, zero icons).
- **`MainActivity.kt`**:
  - In `onResume()`, if `WakeupAlarmService.isRinging()`, immediately launch `WakeupAlarmActivity` (`FLAG_ACTIVITY_NEW_TASK`) as `POST_NOTIFICATIONS` / `fullScreenIntent` denial recovery. Never set `showWhenLocked` or `turnScreenOn` on `MainActivity`.

---

### Test Design & Hygiene Constraints (Builder Stage 4)
- **Declarative What, Factored How**: Do NOT copy-paste 50+ line tests to add new cases. Once >=3 tests share setup, framing, or teardown steps, extract a local Test Driver / Fixture in the test module (`tests/` or `#[cfg(test)]`).
- **One Configurable Fake**: Do NOT create separate mock/stub structs per failure mode; extend a single configurable test double with barriers/flags/closures.
- **Builders & Parameterization**: Use Test Data Builders for verbose configs/tables and shared `run_*_case(...)` helpers or table loops for matrix variants.
- **Deterministic Async**: Use paused/virtual clocks and explicit `Notify`/`oneshot` barriers; never introduce wall-clock sleeps or `yield_now()` polling guesses.
- **Modular Test Files & Pure Prod API**: Split test files past ~600–800 lines into `tests/{mod.rs, <concern>.rs}`; keep 100% of test utilities out of production `src/`.
- **No Tautological Constant Tests**: Never write runtime unit tests asserting a literal `const` equals itself; verify constants through live behavioral tests (or a 1-line compile-time `const` assert if a contracted constant must be pinned).

---

## Verification Commands (CI Parity, Zero Warnings Required)

```bash
cargo fmt --check
RUSTFLAGS="-D warnings" cargo test --workspace
RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets -- -D warnings
RUSTFLAGS="-D warnings" cargo clippy --target aarch64-linux-android -p unscreen-app --no-default-features --features mobile -- -D warnings
```
