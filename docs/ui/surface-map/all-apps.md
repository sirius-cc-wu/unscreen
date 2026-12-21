# Surface: `all-apps`

## Sub-features
- `AA-1`: Alphabetical text-only list of launchable installed apps (`Work`, `Occasional`, `Normal`, and `Distracting` apps holding an active 1-session temporary unlock; locked `Distracting` apps are filtered out) during an active focus session, with 1-tap launch. Temporarily unlocked `Distracting` apps auto-relock when that focus session completes or is abandoned.
- `AA-2`: Header `← Back` button (and Android `KEYCODE_BACK`) returns to `ActiveSessionView` (`Home` route).

## How to get to it (user POV)
Start any focus session (`10m`–`7h`), scroll to the footer of `ActiveSessionView`, and tap `All Apps`. Tap any app to launch it, or tap `← Back` / press Android Back to return to the countdown.

## Driving it with `scripts/verify-device.sh`
1. From `active-focus-session` (`TARGET: <PRESET>` visible):
   `scripts/verify-device.sh tap-text-scroll "All Apps" 2`
2. `scripts/verify-device.sh wait-text "← Back" 10`
3. `scripts/verify-device.sh snapshot all-apps`
4. Verify `"ALL APPS"` header and non-empty app list (or `"No apps available."`) in `target/verification/artifacts/all-apps/ui.xml`.
5. `scripts/verify-device.sh tap-text "← Back"` → `scripts/verify-device.sh wait-text "TARGET:" 10` (or `back`).

## Gotchas
- `AllAppsView` is gated behind an active session (`ViewRoute::AllApps` falls back to `PresetPickerView` if `active_session` is `None`).
- CSS `text-transform: uppercase` renders the `"All Apps"` `<h1>` heading as `text="ALL APPS"` in Android `uiautomator` XML.
- Pressing the Android Home button (`onNewIntent`) or launching an app from `AllAppsView` resets `current_route` back to `Home` (`ActiveSessionView`).
