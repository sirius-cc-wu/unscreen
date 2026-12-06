# Surface: `active-focus-session`

## Sub-features
- `AFS-1`: Live countdown ticks at 1Hz while foregrounded (`H:MM:SS` when `>= 1h` such as `7:00:00`, `MM:SS` below `1h` such as `09:59`).
- `AFS-2`: `WORK` app list is always expanded below the countdown for 1-tap launch during focus (`Normal` apps remain hidden under `All Apps`; `Distracting` apps are excluded).
- `AFS-3`: `OCCASIONAL (<N>)` collapsible drawer starts collapsed (`▸`) and expands in-place (`▾`) to reveal occasional utility apps.
- `AFS-4`: `All Apps` navigates to `AllAppsView` during an active session.
- `AFS-5`: `Quit` opens `FrictionDialog` (`"Abandon Focus Session?"` with `"Keep Focusing"` to resume and `"Give Up"` to abandon).
- `AFS-6`: `Wake-Up: Off` / `Wake-Up: On` pure text-only OLED button below `"Turn screen off to focus"` toggles per-session continuous Alarm-channel wake-up (`AlarmManager.setAlarmClock` + `WakeupAlarmService` + lock-screen `WakeupAlarmActivity`).

## How to get to it (user POV)
Tap any focus preset (`10m`–`7h`) on `PresetPickerView`.

## Driving it with `scripts/verify-device.sh`
1. From `home-preset-picker`, start a session (e.g. `scripts/verify-device.sh tap-text "7h"` → `scripts/verify-device.sh wait-text "TARGET: 7H" 10`).
2. `scripts/verify-device.sh snapshot active-focus-session-t0`
3. Verify countdown progression in both `MM:SS` and `H:MM:SS`: call `scripts/verify-device.sh timer`, wait 2s, call `scripts/verify-device.sh timer`, and verify the printed value decremented.
4. Toggle wake-up alarm: `scripts/verify-device.sh tap-prefix "Wake-Up:"` → `scripts/verify-device.sh wait-text "Wake-Up: On" 5` (then toggle back with `tap-prefix "Wake-Up:"`).
5. If occasional apps are configured, expand/collapse drawer: `scripts/verify-device.sh tap-prefix "OCCASIONAL ("`.
6. Open `All Apps`: `scripts/verify-device.sh tap-text-scroll "All Apps" 2` → `scripts/verify-device.sh wait-text "← Back" 10` → `scripts/verify-device.sh tap-text "← Back"`.
7. Open and cancel `FrictionDialog`: `scripts/verify-device.sh tap-text-scroll "Quit" 2` → `scripts/verify-device.sh wait-text "Abandon Focus Session?" 5` → `scripts/verify-device.sh snapshot friction-dialog` → `scripts/verify-device.sh tap-text "Keep Focusing"`.
8. Clean teardown: `scripts/verify-device.sh abandon`.

## Gotchas
- `restore_on_launch` persists active sessions across `am force-stop`; if a prior session is still active, `launch` opens directly on `ActiveSessionView` instead of `PresetPickerView`.
- Footer buttons (`All Apps`, `Quit`) may sit below the fold when many `WORK` apps are configured or `OCCASIONAL` is expanded; use `tap-text-scroll` instead of `tap-text`.
- On Android 14+ (API 34+), if `USE_FULL_SCREEN_INTENT` is not allowed (`appops` not `allow`), toggling `Wake-Up: Off` → `Wake-Up: On` launches Android Settings (`SpaActivity`) so the user can grant full-screen intent permission; use `back` to return to `MainActivity`.
- `onPause` collapses the `OCCASIONAL` drawer (`OC-L8`), and `onNewIntent` (Android Home button) returns `AllAppsView` and `FrictionDialog` back to `ActiveSessionView` (`OC-L6`).
