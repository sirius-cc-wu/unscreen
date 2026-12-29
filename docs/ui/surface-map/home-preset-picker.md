# Surface: `home-preset-picker`

## Sub-features
- `HPP-1`: Focus preset buttons (`5m`, `20m`, `30m`, `45m`, `60m`, `90m`, `120m`, `7h`) in a 2×4 grid start a focus session (`wake_up_alarm` defaults to `false`). Legacy `10m` history records continue displaying as `"10m"`.
- `HPP-2`: Footer navigation buttons (`Manage Apps`, `View History`).

## How to get to it (user POV)
Launch `unscreen` with no active or completed focus session, or tap `Return` on `Focus Complete`, or tap `← Back` (or press Android `Back`) from `Manage Apps` / `View History`.

## Driving it with `scripts/verify-device.sh`
1. `scripts/verify-device.sh doctor`
2. `scripts/verify-device.sh launch`
3. `scripts/verify-device.sh abandon` (if a prior active or completed session was restored)
4. `scripts/verify-device.sh wait-text "UNSCREEN" 10`
5. `scripts/verify-device.sh snapshot home-preset-picker`
6. `scripts/verify-device.sh tap-text "5m"` → `scripts/verify-device.sh wait-text "TARGET: 5M" 10`

## Gotchas
- CSS `text-transform: uppercase` causes `"Unscreen"` to appear as `text="UNSCREEN"` in Android `uiautomator` XML.
- On cold start, Android WebView finishes mounting accessibility nodes (`cr_A11yState`) ~2–5 seconds after `am start` returns; `launch` polls until `UNSCREEN` / `TARGET:` / `Focus Complete` appears.
- `restore_on_launch` persists active sessions across `am force-stop`; use `abandon` to normalize back to `UNSCREEN` when testing idle states.
