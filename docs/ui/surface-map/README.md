# Unscreen Glass Surface Map

Runtime verification harness: [`scripts/verify-device.sh`](../../../scripts/verify-device.sh)  
Proof artifacts directory: `target/verification/artifacts/<surface-id>/` (`ui.xml`, `screen.png`, `logcat.txt`)

## Quick Start

```bash
scripts/verify-device.sh doctor
scripts/verify-device.sh prove-lifecycle
```

## Mapped Surfaces

| Surface ID | File | Scope |
| :--- | :--- | :--- |
| `home-preset-picker` | [home-preset-picker.md](home-preset-picker.md) | `PresetPickerView` presets, footer navigation (`Manage Apps`, `View History`) |
| `active-focus-session` | [active-focus-session.md](active-focus-session.md) | `ActiveSessionView` 1Hz countdown, `Work` + collapsible `Occasional` apps, `All Apps`, `Quit` + `FrictionDialog` |
| `android-lifecycle-resume` | [android-lifecycle-resume.md](android-lifecycle-resume.md) | `onPause` → `onResume` survival for timer ticks & WebView `onclick` |
