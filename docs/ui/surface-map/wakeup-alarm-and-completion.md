# Surface: `wakeup-alarm-and-completion`

## Sub-features
- `WAC-1`: Lock-screen `WakeupAlarmActivity` (`Focus Complete` + single `Stop` button, `KEYCODE_BACK` disabled while ringing) backed by foreground `WakeupAlarmService` (`USAGE_ALARM` audio + vibration, ongoing notification `1002` with `Stop` action, 300s auto-silence).
- `WAC-2`: `CompletionView` rendered inside `MainActivity` after session completion (`✓`, `Focus Complete`, `<N> min`, `Preset: <preset>`, `Return` button).
- `WAC-3`: Baseline `Wake-Up: Off` (`Gentle`) completion — finite 3-pulse `USAGE_ALARM` vibration (`350ms–150ms–350ms–150ms–500ms`, zero chime, bypasses Silent/standard DND) in both background and foreground, plus a silent `IMPORTANCE_HIGH` heads-up notification (`1001`) on `unscreen_completion_channel_v3` (no `.setSilent(true)` so banner peeking works) when backgrounded and notifications are enabled.

## How to get to it (user POV)
Start a focus session (the shortest preset is `10m`), optionally toggle `Wake-Up: On` for continuous alarm playback, wait for the session timer to expire, tap `Stop` on the wake-up alarm screen/notification if `Wake-Up` was enabled, and then tap `Return` (or press Android Back) on `CompletionView`.

## Driving it with `scripts/verify-device.sh`
Because all completion components are non-exported on release builds, automated non-root harness runs verify alarm scheduling/teardown state rather than directly launching `WakeupAlarmActivity`:
1. Arm and verify alarm registration:
   - For `Wake-Up: On`: `scripts/verify-device.sh tap-text "10m"` → `scripts/verify-device.sh tap-prefix "Wake-Up:"`
   - For `Wake-Up: Off` (`Gentle`): `scripts/verify-device.sh tap-text "10m"` → `scripts/verify-device.sh wait-text "Wake-Up: Off" 10`
   - `adb shell dumpsys alarm | grep -iE "ACTION_SESSION_COMPLETED|com\.unscreen"` (confirm `RTC_WAKEUP` / `AlarmClockInfo` is scheduled)
   - For `Gentle`, natural `10m` expiry exercises `CompletionAlarmReceiver` end-to-end (3-pulse `USAGE_ALARM` vibration with zero chime, silent `unscreen_completion_channel_v3` heads-up banner over another app if notifications are enabled).
2. After natural `10m` completion (when `WakeupAlarmActivity` or `CompletionView` is visible):
   - `scripts/verify-device.sh snapshot wakeup-alarm` (if `WakeupAlarmActivity` is ringing) → `scripts/verify-device.sh tap-text "Stop"`
   - `scripts/verify-device.sh wait-text "Focus Complete" 10` → `scripts/verify-device.sh snapshot completion-view`
   - `scripts/verify-device.sh tap-text "Return"` → `scripts/verify-device.sh wait-text "UNSCREEN" 10`
3. Verify zero lingering alarm or foreground notification:
   - `adb shell dumpsys alarm | grep -i "ACTION_SESSION_COMPLETED"` (only `Removal history`, zero active pending alarms)
   - `adb shell dumpsys notification --noredact | grep -i "com.unscreen"`

## Gotchas
- **Automated Reachability Prerequisite (`verified-unreachable` in short harness runs):** In `AndroidManifest.xml`, `CompletionAlarmReceiver`, `WakeupAlarmService`, and `WakeupAlarmActivity` are all `android:exported="false"`, and `DurationPreset::ALL` has a `10m` minimum duration. On a non-root release APK, `adb shell am start` / `am broadcast` cannot trigger them directly; live end-to-end verification requires arming a `10m` session and waiting the full 10 minutes.
- On Android 14+ (API 34+), `WakeupAlarmService` full-screen launch over the lock screen requires `USE_FULL_SCREEN_INTENT` permission (`appops` mode `allow`); check `scripts/verify-device.sh doctor`.
- `WakeupAlarmActivity` disables Android `Back` (`OnBackPressedCallback`) while ringing; only tapping `Stop` (on the activity or notification `1002`) silences the alarm and closes `WakeupAlarmActivity`.
