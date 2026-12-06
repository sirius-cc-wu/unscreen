# Surface: `manage-apps`

## Sub-features
- `MA-1`: Idle-only alphabetical list of all installed launchable apps showing each app's current policy (`Normal`, `Work`, `Occasional`, `Distracting`) and cycling `Normal → Work → Occasional → Distracting → Normal` on tap (persisted immediately to `LauncherConfig`).
- `MA-2`: Header `← Back` button (and Android `KEYCODE_BACK`) returns to `PresetPickerView`.

## How to get to it (user POV)
When no focus session is active, tap `Manage Apps` in the footer of `PresetPickerView`. Tap any app row to cycle its policy, or tap `← Back` to return home.

## Driving it with `scripts/verify-device.sh`
1. From `home-preset-picker` (`UNSCREEN` visible):
   `scripts/verify-device.sh tap-text "Manage Apps"`
2. `scripts/verify-device.sh wait-text "← Back" 10`
3. `scripts/verify-device.sh snapshot manage-apps`
4. Verify `"MANAGE APPS"` heading and `"Tap an app to cycle: Normal -> Work -> Occasional -> Distracting"` helper text in `target/verification/artifacts/manage-apps/ui.xml`.
5. Return without mutating operator policies: `scripts/verify-device.sh tap-text "← Back"` → `scripts/verify-device.sh wait-text "UNSCREEN" 10`.

## Gotchas
- `ManageAppsView` is blocked during an active focus session (`CoordinatorError::BlockedDuringFocus`); navigate here only while idle (`UNSCREEN`).
- CSS `text-transform: uppercase` renders the `"Manage Apps"` `<h1>` heading as `text="MANAGE APPS"` in `uiautomator` XML, and each app row merges the app label and policy `<span>` into `text="<Label> <Policy>"` (e.g., `"Discord Normal"`).
- On a real operator device, tapping an app row immediately persists a policy change to disk; do not tap rows during automated harness passes unless testing policy cycling and explicitly cycling the row 4 times back to its original state.
