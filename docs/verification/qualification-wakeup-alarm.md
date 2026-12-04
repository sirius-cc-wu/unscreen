---
type: "Verification"
title: "Gate 2 & Gate 3 Qualification Report: Per-Session Wake-Up Alarm & 7h Sleep Preset"
description: "Two-lane Gate 2 Goldfish qualification verdict (VERIFIED), CI build proof, and Gate 3 live Android 16 device verification receipts for feat/wakeup-alarm."
status: "accepted"
date: "2026-12-04"
tags: [verification, qualification, gate2, gate3, wakeup-alarm, android, focus]
generated: { by: "agent/thinker", at: "2026-12-02T02:07:00+08:00" }
verified: { by: "operator:sirius + process:gate2-goldfish + process:gate3-device", at: "2026-12-04T23:28:54+08:00" }
---

# Gate 2 & Gate 3 Qualification Report — Per-Session Wake-Up Alarm & `7h` Sleep Preset

- **Branch / Commits:** `feat/wakeup-alarm` (`828d194a64cbd1e4b456a96db87040af40669a70` initial implementation + `21743d5e95b678c72d53cbd36dede4bdbae5c28d` Round 2 remediation + `b3976260c36462fde8ae79d1079f0255eb1d8291` Android 14+ full-screen intent permission prompt + `5e6a6b2615d3091a338c63152bedc553e723a54b` omit `.setSilent(true)` on active FSI notification; diff against `9bae00b48b1dd1d0a17864dc89d034cc104e9d1e`)
- **Execution Plan:** [wakeup-alarm.md](../execution/wakeup-alarm.md)
- **Governing Specifications:** [Wake-Up Alarm Requirements](../requirements/wakeup-alarm.md), [Wake-Up Alarm Architecture](../architecture/wakeup-alarm.md), [ADR-007](../decisions/adr-007-wakeup-alarm-architecture.md) (`accepted`)
- **Canonical Verdict:** **`VERIFIED`** (Gate 2 Passed, CI APK Build Green, Gate 3 Live Android 16 Hardware Verification Passed)

---

## Two-Lane Goldfish Panel Summary (Rounds 1–4)

| Qualification Lane | Round 1 (`828d194`) | Round 2 (`21743d5`) | Round 3 (`b397626` Option A) | Round 4 (`5e6a6b2` FSI fix) | Key Audit Scope |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `code-review-and-quality` | Request changes (`5` Required) | **Approve** (`0 / 0 / 7`) | **Approve** (`0 / 0 / 4` non-blocking) | **Approve** (`0 / 0 / 2` non-blocking) | Initial 5 fixes, Android 14+ `ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT` JNI prompt (`AW4`/`AW2`/`OC-W1`), and moving `.setSilent(true)` solely to `!includeFullScreenIntent` idle placeholders (`AW3`); pure production API preserved (`0` `#[allow]` / `#[cfg(test)]` in `src/`). |
| `spec-qualification` | **`VERIFIED`** | **`VERIFIED`** | **`VERIFIED`** (`0 / 0 / 0`) | **`VERIFIED`** (`0 / 0 / 0`) | 100% traceability across `W1`–`W9`, `AW1`–`AW6`, `OC-W1`–`OC-W5`, Cross-Layer Intent Wire Contract (`9/9`), and `ADR-007` (`D1`–`D4`, `I1`–`I4`); `64` host tests verified against `#[test]` inventory. |

---

## Deliverables Verified (`828d194` + `21743d5`)

1. **`unscreen-core` Domain, Formatting & Ports:**
   - Added `DurationPreset::SevenHours` (`25_200`s, `"7h"`, 8 presets in `DurationPreset::ALL`), `CompletionAlarmMode { Gentle, WakeUp }`, `FocusSession.wake_up_alarm` (`#[serde(default)]`, `false` on `start`), and `FocusSession::alarm_mode()` (`crates/unscreen-core/src/models.rs`).
   - Added `format_countdown` (`H:MM:SS` >= 3600s, `MM:SS` < 3600s) and `format_remaining_duration` (`{h}h {m:02}m {s:02}s` >= 3600s, `{m}m {s:02}s` < 3600s) (`crates/unscreen-core/src/math.rs`, re-exported in `lib.rs`).
   - Updated `PlatformServices::schedule_completion_alarm(..., mode)` + `start_wakeup_alarm` / `stop_wakeup_alarm` and extended configurable `MockPlatformServices` (`crates/unscreen-core/src/ports.rs`).
2. **`unscreen-app` Coordinator, UI & Android JNI Adapter:**
   - Implemented `SessionCoordinator::set_wake_up_alarm` with fail-closed OS alarm rollback on both scheduling and `save_active` failures, alarm-mode propagation in `start_session` / `restore_on_launch`, completion routing + stale-resume suppression in `tick`, and `stop_wakeup_alarm()` cleanup in `abandon` / `dismiss_completion` (`crates/unscreen-app/src/coordinator.rs`).
   - Updated `ActiveSessionView` (`Wake-Up: Off` / `Wake-Up: On` pure `#000000` text-only button, `3.25rem` / `4rem` countdown sizing), `FrictionDialog`, `lib.rs`, and `DesktopPlatformServices`.
   - Updated `crates/unscreen-app/src/platform/android.rs` (`with_local_frame(64)`, bootstrap-classloader-safe `Intent.setClassName`, null-checked `get_alarm_manager`, pre-construction of replacement JNI objects before slot `1001` cancellation, `setAlarmClock` vs `setExactAndAllowWhileIdle`, `start_wakeup_alarm`, and `stop_wakeup_alarm`).
3. **Android Native Wake-Up Alarm Components & Tests:**
   - Updated `AndroidManifest.xml`, `styles.xml` (`WakeupAlarmTheme`), `CompletionAlarmReceiver.java`, and `MainActivity.kt`, and added `WakeupAlarmService.kt` + `WakeupAlarmActivity.kt` enforcing `USAGE_ALARM` audio/vibration, `300_000L` ms auto-silence, lock-screen `Stop` UI without `requestDismissKeyguard`, and zero JSON I/O.
   - Verified host behavior via `crates/unscreen-core/tests/{domain_tests.rs, storage_tests.rs}` and `crates/unscreen-app/tests/{coordinator_tests.rs, manifest_tests.rs, view_tests.rs, wakeup_alarm_tests.rs}`.

*(Non-blocking observations noted by `code-review-and-quality`: Android Gradle APK compilation awaits CI since local JDK/Android SDK platforms are absent; `android.rs` is at 928 lines and can be split into submodules in a future cleanup; optional `.distinct()` on URI candidates, XML tag-name span check in `extract_component_block`, redundant null check in `CompletionAlarmReceiver.java:42`, module doc comment in `android.rs:5`, and parameterizing 3 `ActiveSessionView` test wrappers in `view_tests.rs`.)*

---

## Builder Zero-Warning Verification & CI Receipts

Run on commits `b3976260c36462fde8ae79d1079f0255eb1d8291` and `5e6a6b2615d3091a338c63152bedc553e723a54b` inside `.worktrees/feat-wakeup-alarm`:

1. `cargo fmt --check` — **exit code 0**
2. `RUSTFLAGS="-D warnings" cargo test --workspace` — **exit code 0** (`64 passed, 0 failed, 0 ignored`: `unscreen-core` 5 unit + 15 `domain_tests` + 5 `storage_tests`; `unscreen-app` 20 `coordinator_tests` + 5 `manifest_tests` + 7 `view_tests` + 7 `wakeup_alarm_tests`)
3. `RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets -- -D warnings` — **exit code 0** (`0 warnings`)
4. `RUSTFLAGS="-D warnings" cargo clippy --target aarch64-linux-android -p unscreen-app --no-default-features --features mobile -- -D warnings` — **exit code 0** (`0 warnings`)
5. **GitHub Actions CI (`CI & Release` run `47362583518` on `5e6a6b2`):**
   - `Test & Lint (Host & Android Target)` — **passed** (`1m30s`: formatting, workspace tests, host + Android clippy, release desktop binary)
   - `Build Android APK` — **passed** (`2m38s`: `cargo ndk` + `./gradlew assembleRelease` + `scripts/verify-apk.sh` + uploaded `unscreen-android-apk`)

---

## Gate 3: Live Android Device Verification Receipts

Executed on physical hardware `SX4LHMB491800667` (`SHARP SH-M27`, Android 16 / API 36) running CI release APK `versionName=0.4.1`, `versionCode=10`.

1. **Install Permissions & Baseline Lifecycle Harness ([`scripts/verify-device.sh`](../../scripts/verify-device.sh), CI run `46711130763`):**
   - `USE_EXACT_ALARM`, `USE_FULL_SCREEN_INTENT`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `VIBRATE`, and `WAKE_LOCK` granted; `POST_NOTIFICATIONS` granted via first-launch runtime prompt.
   - `./scripts/verify-device.sh doctor` and `./scripts/verify-device.sh prove-lifecycle` exited `0` (`LAUNCH OK`, `PRE-PAUSE OK: timer ticked (09:56 -> 09:50)`, `POST-RESUME TIMER OK: 09:43 -> 09:37`, `POST-RESUME ONCLICK OK`).
2. **`7h` Sleep Preset, Multi-Hour Formatting & Per-Session Toggle Durability (`W1`–`W3`, `W9`):**
   - Idle `PresetPickerView` rendered all 8 presets (`10m, 20m, 30m, 45m, 60m, 90m, 120m, 7h`) in a 2×4 grid with zero `Wake-Up` toggle.
   - Starting `7h` rendered `TARGET: 7H`, ticked in `H:MM:SS` (`6:59:55 -> 6:59:50`), defaulted to `Wake-Up: Off`, and scheduled standard `RTC_WAKEUP` `com.unscreen.ACTION_SESSION_COMPLETED` (`flags=0x5`).
   - Toggling `Wake-Up: Off -> On` scheduled `AlarmManager.AlarmClockInfo` (`flags=0x3`), survived both `pause-resume` and `am force-stop com.unscreen` cold relaunch (automatically re-arming `AlarmClockInfo` on launch), rendered `"6h 58m 02s remaining"` in `FrictionDialog`, removed `AlarmClockInfo` when toggled back to `Wake-Up: Off`, and left zero pending alarms upon session abandonment.
3. **Android 14+ Full-Screen Intent Settings Prompt (`AW4`, `OC-W1`, CI run `47362583518` on `5e6a6b2`):**
   - With `appops set com.unscreen USE_FULL_SCREEN_INTENT ignore`, tapping `"Wake-Up: Off"` launched `com.android.settings/.spa.SpaActivity` (`全螢幕通知` for `Unscreen 0.4.1`) directly.
   - Tapping the Settings switch granted `Uid mode: USE_FULL_SCREEN_INTENT: allow`, Back returned to `MainActivity` (`TARGET: 10M`, `Wake-Up: On`), and re-toggling `Wake-Up: On -> Off -> On` did not re-open Settings once `canUseFullScreenIntent()` was `true`.
4. **Live `10m` Lock-Screen End-to-End Wake-Up Ring, Back-Lock & `Stop` Teardown (`W5`–`W8`, `I2`–`I4`, CI run `47362583518` on `5e6a6b2`):**
   - Armed `10m` session with `Wake-Up: On` (`triggerTime=2026-12-04 23:28:05.000 +0800`), backgrounded via `KEYCODE_HOME`, and locked device (`mAwake=false`, `mScreenOnFully=false`, `isKeyguardShowing=true`).
   - At `23:28:05.005`–`23:28:05.336`: `AlarmManager.setAlarmClock` woke `WakeupAlarmService` (`ALARM_MANAGER_ALARM_CLOCK` FGS `1002`, `mediaPlayback`), started `MediaPlayer` (`USAGE_ALARM` / `STREAM_ALARM(4)`, `state:started`, `mutedState:none`), engaged vibration (`*vibrator*`), acquired `unscreen:wakeup_alarm_wakelock`, and SystemUI allowed full-screen launch (`VisualInterruptionDecisionProvider: FSI allowed: device is not interactive (key=0|com.unscreen|1002|null|10418)`).
   - `WakeupAlarmActivity` automatically woke the screen over the active keyguard (`mAwake=true`, `mScreenOnFully=true`, `isKeyguardShowing=true`, `mCurrentFocus=Window{... com.unscreen/com.unscreen.WakeupAlarmActivity}`), rendering `#000000` with `"Focus Complete"` and a single `"Stop"` button (zero snooze, zero launcher controls).
   - Pressing `KEYCODE_BACK` left `WakeupAlarmActivity` focused (`OnBackPressedCallback` no-op); tapping `"Stop"` immediately stopped `WakeupAlarmService`, released `MediaPlayer` and audio focus, stopped vibration, released wake locks (`ZERO_UNSCREEN_WAKELOCKS`), cleared notification `1002`, left zero pending alarms, closed `WakeupAlarmActivity` cleanly onto the locked shade (`isKeyguardShowing=true` preserved, zero keyguard bypass), and produced zero errors or crashes in `com.unscreen` `logcat`.
   - Prior run on `46711130763` (`22:27:41`–`22:27:43`) also confirmed `MainActivity.onResume()` recovery launching `WakeupAlarmActivity` while ringing and reconciling to `CompletedView` (`Focus Complete`, `10min`, `Preset: 10m`, `Return`) after `Stop`.
