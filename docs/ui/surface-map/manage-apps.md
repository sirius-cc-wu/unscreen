# Surface: `manage-apps`

## Sub-features
- `MA-1`: Idle-only alphabetical list of all installed launchable apps showing each app's current policy (`Normal`, `Work`, `Occasional`, `Distracting`, or `Unlocked (1 session)` for a `Distracting` app holding an active temporary unlock). Tapping a non-`Distracting` app opens `PolicyPickerDialog` (direct `Work` / `Occasional` / `Normal` / `Distracting` selection or `Cancel`, persisted to `LauncherConfig` without passing through `Distracting`); tapping an `"Unlocked (1 session)"` app immediately revokes its temporary unlock back to locked `Distracting` in 1 tap.
- `MA-2`: Header `← Back` button (and Android `KEYCODE_BACK`) dismisses an open `PolicyPickerDialog` or `UnlockWaitDialog` while staying on `ManageAppsView`, or returns to `PresetPickerView` when no overlay is open.
- `MA-3`: Staged `30s`/`60s` foreground-only `UnlockWaitDialog` opened when tapping a locked `Distracting` app: shows the target app label, live countdown (`60s` → `0s`), `"Wait in the foreground: 30s for 1 session, 60s for Normal."`, primary `"Unlock for 1 Session"` (enabled once remaining time `<= 30s`), secondary `"Mark as Normal"` (enabled at `0s`), and enabled `"Cancel"`. Preserves normal Android screen timeout (no `FLAG_KEEP_SCREEN_ON`); any interruption (`Cancel`, `Back`, `Home`, `onPause`, screen lock, or route exit) cancels and resets countdown progress even after `30s` elapsed.

## How to get to it (user POV)
When no focus session is active, tap `Manage Apps` in the footer of `PresetPickerView`. Tap non-`Distracting` apps to open `PolicyPickerDialog` and choose a policy directly, tap a locked `Distracting` app to start the staged `30s`/`60s` foreground unlock wait, tap an `"Unlocked (1 session)"` app to re-lock it in 1 tap, or tap `← Back` to return home.

## Driving it with `scripts/verify-device.sh`
1. From `home-preset-picker` (`UNSCREEN` visible):
   `scripts/verify-device.sh tap-text "Manage Apps"`
2. `scripts/verify-device.sh wait-text "← Back" 10`
3. `scripts/verify-device.sh snapshot manage-apps`
4. Verify `"MANAGE APPS"` heading and `"Tap an app to choose its policy (tap Distracting to unlock)"` helper text in `target/verification/artifacts/manage-apps/ui.xml`.
5. Non-destructive `PolicyPickerDialog` proof:
   - `scripts/verify-device.sh tap-text "<Label> Occasional"` → `scripts/verify-device.sh wait-text "Cancel" 10`
   - `scripts/verify-device.sh snapshot policy-picker-open` → confirm `"Work"`, `"Occasional"`, `"Normal"`, `"Distracting"`, `"Cancel"`.
   - `scripts/verify-device.sh back` → confirm dialog closed while staying on `MANAGE APPS` with `"<Label> Occasional"` unchanged.
6. Non-destructive staged `UnlockWaitDialog` proof (requires an existing locked `Distracting` row, e.g., `"Chrome Distracting"`):
   - `scripts/verify-device.sh tap-text "<Label> Distracting"` → `scripts/verify-device.sh wait-text "Cancel" 10`
   - `scripts/verify-device.sh snapshot unlock-wait-t0` → confirm countdown (`<= 60s`), `"Wait in the foreground: 30s for 1 session, 60s for Normal."`, `Unlock for 1 Session` and `Mark as Normal` have `enabled="false"`, and `Cancel` has `enabled="true"`.
   - `sleep 32` → `scripts/verify-device.sh snapshot unlock-wait-t32` → confirm countdown (`<= 30s`), `Unlock for 1 Session` has `enabled="true"`, and `Mark as Normal` remains `enabled="false"`.
   - `scripts/verify-device.sh tap-text "Cancel"` → confirm dialog closed while staying on `MANAGE APPS` with `"<Label> Distracting"` unchanged.
   - Reopen (`tap-text "<Label> Distracting"` → `wait-text "Cancel" 10`), verify countdown restarted fresh near `60s`, then run `scripts/verify-device.sh pause-resume` → confirm dialog cancelled and returned to `UNSCREEN`.

## Gotchas
- `ManageAppsView` is blocked during an active focus session (`CoordinatorError::BlockedDuringFocus`); navigate here only while idle (`UNSCREEN`).
- CSS `text-transform: uppercase` renders the `"Manage Apps"` `<h1>` heading as `text="MANAGE APPS"` in `uiautomator` XML, and each app row merges the app label and status `<span>` into `text="<Label> <Status>"` (e.g., `"Chrome Distracting"`, `"Discord Normal"`).
- Opening `PolicyPickerDialog` and backing out/cancelling is non-mutating; tapping a policy inside it immediately persists to disk. Tapping a **locked `Distracting`** row is non-mutating as long as you cancel before confirming; tapping an **`Unlocked (1 session)`** row immediately revokes its temporary unlock.
- `PolicyPickerDialog` and `UnlockWaitDialog` overlay nodes appear at the **end** of `uiautomator` XML after the full installed-app list.
- `scripts/verify-device.sh pause-resume` sends `KEYCODE_HOME`, which both cancels `UnlockWaitDialog` and navigates `ManageAppsView` back to `UNSCREEN` (do not expect `← Back` afterward).
- Right after `pause-resume` returns to foreground, `uiautomator dump` can occasionally return only the outer `FrameLayout` transiently while Chromium rebuilds the accessibility tree; re-running `dump` / `prove-lifecycle` confirms WebView state.
