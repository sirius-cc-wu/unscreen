---
type: "Execution Plan"
title: "Slice Plan: Vibration-Only Gentle Completion (USAGE_ALARM)"
description: "Ephemeral Stage 4 Builder brief implementing vibration-only baseline Gentle completion with USAGE_ALARM 3-pulse waveform, silent unscreen_completion_channel_v3, and removal of play_completion_sound / PlatformError::Audio."
status: "ready"
date: "2026-12-27"
tags: [execution, wakeup-alarm, android, rust, tdd]
generated: { by: "agent/thinker", at: "2026-12-27T22:34:00+08:00" }
---

# Slice Plan: Vibration-Only Gentle Completion (`USAGE_ALARM`)

## Governing Specifications (Do Not Duplicate)
- **Requirements:** [`docs/requirements/wakeup-alarm.md`](../requirements/wakeup-alarm.md) (`W4`, `W7`), [`docs/requirements/unscreen.md`](../requirements/unscreen.md) (`Rule 4`, `Example 2.3`)
- **Architecture:** [`docs/architecture/wakeup-alarm.md`](../architecture/wakeup-alarm.md) (`AW2`, `AW3`, `AW7`, `OC-W3`, Cross-Layer Wire Contract, `## Pending ADR Supersessions`)
- **Contract:** [`docs/contracts/unscreen.md`](../contracts/unscreen.md) (`PlatformServices`, `PlatformError`, `OC-5`, `OC-7`, `OC-8`)

## Explicit File Scope
1. `crates/unscreen-core/src/ports.rs`
   - Remove `PlatformError::Audio(String)`.
   - Remove `PlatformServices::play_completion_sound`.
   - Remove `MockPlatformServices::sound_count` and its `Default`/`PlatformServices` impl.
2. `crates/unscreen-app/src/coordinator.rs`
   - In `tick()` on `SessionTickResult::Completed(log)` within `ended_at_epoch_secs + 2`: dispatch `trigger_haptic()` only for `Gentle` completion and `start_wakeup_alarm` error fallback.
3. `crates/unscreen-app/src/platform/desktop.rs`
   - Remove `play_completion_sound`.
4. `crates/unscreen-app/src/platform/android.rs`
   - Remove `play_completion_sound` and the stale `RingtoneManager` chime bullet from the module doc comment.
   - Upgrade `trigger_haptic()` using framework-only JNI (`AW2`): `Build$VERSION.SDK_INT`, `VibratorManager` (API 31+) / `VIBRATOR_SERVICE` (API 30 fallback), `hasVibrator()` guard, `VibrationEffect.createWaveform([0, 350, 150, 350, 150, 500], -1)`, `VibrationAttributes$Builder` with `USAGE_ALARM` (API 33+) or `AudioAttributes$Builder` with `USAGE_ALARM` + `CONTENT_TYPE_SONIFICATION` (API 30–32), reading integer constants via `get_static_field(..., "I")`. Ensure `with_local_frame(64, ...)` covers all local refs.
5. `android/app/src/main/java/com/unscreen/CompletionAlarmReceiver.java`
   - Bump `CHANNEL_ID` to `"unscreen_completion_channel_v3"`.
   - Expose `public static void ensureCompletionChannel(NotificationManager notificationManager)` deleting `"unscreen_completion_channel"` and `"unscreen_completion_channel_v2"`, creating `CHANNEL_ID` with `IMPORTANCE_HIGH`, `setSound(null, null)`, and `enableVibration(false)` on API 26+.
   - In `onReceive` (`wakeUpAlarm == false`), acquire 5s partial wake lock, **unconditionally** call `triggerVibration(context)`, and call `postNotification(context)` only when `NotificationManagerCompat.from(context).areNotificationsEnabled()`.
   - Update `triggerVibration(context)` to `[0L, 350L, 150L, 350L, 150L, 500L]` (repeat `-1`) with `VibratorManager` (API 31+) / `VIBRATOR_SERVICE` (API 30 fallback), `hasVibrator()` guard, and `VibrationAttributes.USAGE_ALARM` (API 33+) / `AudioAttributes.USAGE_ALARM` (API 30–32).
   - Migrate `postNotification(context)` to `androidx.core.app.NotificationCompat.Builder(context, CHANNEL_ID)` calling `ensureCompletionChannel(notificationManager)` and **omitting** `.setSilent(true)` so SystemUI heads-up peeking works while channel silence suppresses chimes/double-buzz.
   - Delete `playNotificationSound(Context)` and unused `Ringtone`, `RingtoneManager`, `Uri` imports.
6. `android/app/src/main/kotlin/com/unscreen/WakeupAlarmService.kt`
   - In `postSilentFallbackCompletionNotification()`, replace inline channel creation (`enableVibration(true)`) with `CompletionAlarmReceiver.ensureCompletionChannel(notificationManager)` while keeping `.setSilent(true)` for shade-only 300s auto-silence fallback.
7. Tests: `crates/unscreen-app/tests/coordinator_tests.rs`, `crates/unscreen-app/tests/manifest_tests.rs`, `crates/unscreen-app/tests/wakeup_alarm_tests.rs`, `crates/unscreen-app/tests/unlock_wait_tests.rs`
   - Remove `sound_count` / `play_completion_sound` assertions; verify `haptic_count` matches `OC-W3`.
   - Add host contract assertions covering `CompletionAlarmReceiver.java`, `WakeupAlarmService.kt`, and `android.rs` structural invariants (`unscreen_completion_channel_v3`, legacy `v1`/`v2` deletion, `setSound(null, null)`, `enableVibration(false)`, `USAGE_ALARM`, `[0, 350, 150, 350, 150, 500]`, `ensureCompletionChannel` delegation, absence of `playNotificationSound` and `.setSilent(true)` in `CompletionAlarmReceiver.java`, and zero `play_completion_sound` / `PlatformError::Audio` / `sound_count` references).

## Stage 4 Builder Invariants
- **Strict TDD (Red-Green-Refactor)**: Author/update failing tests before changing production code.
- **Pure Production API & Framework-Only JNI (`AW2`)**: Zero test backdoors or `#[cfg(test)]` hooks in `src/`; zero `find_class("com/unscreen/...")`.
- **Zero Function-Body Comments**: Never add inline comments inside Rust/Java/Kotlin function or method bodies; express intent via names, extracted helpers, and docstrings only.
- **Zero Warnings & Formatting**: Verify `cargo fmt --check`, `cargo test --workspace`, `RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets -- -D warnings`, and `aarch64-linux-android` clippy if the target is installed.
- **Isolation & Explicit Staging**: Never modify `docs/verification/`, `docs/decisions/`, or `docs/execution/`. Stage only modified code/test files via explicit paths (`git add <file>...`; never `git add .` or `git add -A`).
