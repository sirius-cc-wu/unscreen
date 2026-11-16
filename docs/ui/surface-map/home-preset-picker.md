# Surface: `home-preset-picker`

## Sub-features
- `HPP-1`: Focus preset buttons (`10m`, `20m`, `30m`, `45m`, `60m`, `90m`, `120m`) start a focus session.
- `HPP-2`: Pinned app list (`PINNED`) launches an app via deliberate pause.
- `HPP-3`: Footer navigation buttons (`All Apps`, `Manage Apps`, `View History`).

## How to get to it (user POV)
Launch `unscreen` with no active or completed focus session, or tap `Return` on `Focus Complete`, or tap `Back` from `All Apps` / `Manage Apps` / `View History`.

## Driving it with `scripts/verify-device.sh`
1. `scripts/verify-device.sh doctor`
2. `scripts/verify-device.sh launch`
3. `scripts/verify-device.sh wait-text "UNSCREEN" 10`
4. `scripts/verify-device.sh snapshot home-preset-picker`
5. `scripts/verify-device.sh tap-text "10m"` → `scripts/verify-device.sh wait-text "TARGET: 10M" 10`

## Gotchas
- On cold start, Android WebView finishes mounting accessibility nodes (`cr_A11yState`) ~2–5 seconds after `am start` returns; `launch` polls until `UNSCREEN` / `TARGET:` / `Focus Complete` appears.
- Footer buttons (`All Apps`, `Manage Apps`, `View History`) may sit below the fold when many `PINNED` apps are configured; scroll down before tapping if `bounds` height is `0`.
