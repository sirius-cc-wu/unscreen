# Surface: `history`

## Sub-features
- `HIST-1`: Displays aggregated daily focus summary cards (`Today` / `Yesterday` / `YYYY-MM-DD`, `<N> min` completed, `<N> attempts`) and a `RECENT ACTIVITY` list (`<preset>`, `Completed` / `Abandoned` / `Active`, `<elapsed>m / <planned>m`), or `"No focus sessions yet."` when empty.
- `HIST-2`: Header `← Back` button (and Android `KEYCODE_BACK`) returns to `PresetPickerView`.

## How to get to it (user POV)
When idle on `PresetPickerView`, tap `View History` in the footer to review focus totals and recent sessions, then tap `← Back` (or press Android Back) to return home.

## Driving it with `scripts/verify-device.sh`
1. From `home-preset-picker` (`UNSCREEN` visible):
   `scripts/verify-device.sh tap-text "View History"`
2. `scripts/verify-device.sh wait-text "← Back" 10`
3. `scripts/verify-device.sh snapshot history`
4. Verify `"HISTORY"` heading and either `"RECENT ACTIVITY"` or `"No focus sessions yet."` in `target/verification/artifacts/history/ui.xml`.
5. `scripts/verify-device.sh tap-text "← Back"` → `scripts/verify-device.sh wait-text "UNSCREEN" 10`.

## Gotchas
- CSS `text-transform: uppercase` renders `"History"` as `text="HISTORY"` and `"Recent Activity"` as `text="RECENT ACTIVITY"` in `uiautomator` XML.
- Each `RECENT ACTIVITY` row combines its preset and state `<span>` elements into a single accessibility string without a separator (e.g., `text="90mCompleted"`, `text="10mAbandoned"`), and summary attempt counts always use the plural suffix (e.g., `text="1 attempts"`).
- Daily summaries are grouped by the device's local timezone offset at render time and read from durable `JsonStore` history on view mount.
