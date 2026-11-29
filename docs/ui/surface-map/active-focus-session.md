# Surface: `active-focus-session`

## Sub-features
- `AFS-1`: Live `MM:SS` countdown ticks at 1Hz while foregrounded.
- `AFS-2`: `WORK` app list is always expanded below the countdown for 1-tap launch during focus.
- `AFS-3`: `OCCASIONAL (<N>)` collapsible drawer starts collapsed and expands in-place for occasional utility apps.
- `AFS-4`: `All Apps` navigates to `AllAppsView` during an active session.
- `AFS-5`: `Quit` opens `FrictionDialog` (`Confirm Quit` / `Cancel`) to abandon or continue focus.

## How to get to it (user POV)
Tap any focus preset (`10m`–`120m`) on `PresetPickerView`.

## Driving it with `scripts/verify-device.sh`
1. From `home-preset-picker`, run `scripts/verify-device.sh tap-text "10m"`.
2. `scripts/verify-device.sh wait-text "TARGET: 10M" 10`
3. `scripts/verify-device.sh snapshot active-focus-session-t0`
4. Wait 2s, `scripts/verify-device.sh snapshot active-focus-session-t1` and verify `MM:SS` decremented.
5. `scripts/verify-device.sh tap-text "All Apps"` (or `"Quit"`) and verify route/dialog change.

## Gotchas
- `restore_on_launch` persists active sessions across `am force-stop`; if a prior session is still active, `launch` opens directly on `ActiveSessionView` instead of `PresetPickerView`.
- Footer buttons (`All Apps`, `Quit`) may sit below the fold when many `WORK` apps are configured or `OCCASIONAL` is expanded; scroll down before tapping if `bounds` height is `0`.
