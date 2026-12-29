# Unscreen Glass Surface Map

Runtime verification harness: [`scripts/verify-device.sh`](../../../scripts/verify-device.sh)  
Proof artifacts directory: `target/verification/artifacts/<surface-id>/` (`ui.xml`, `screen.png`, `logcat.txt`)

## Quick Start

```bash
scripts/verify-device.sh doctor
scripts/verify-device.sh prove-lifecycle
scripts/verify-device.sh prove-lifecycle-burst 5
```

## Mapped Surfaces

| Surface ID | File | Scope |
| :--- | :--- | :--- |
| `home-preset-picker` | [home-preset-picker.md](home-preset-picker.md) | `PresetPickerView` presets (`5m`–`7h`), footer navigation (`Manage Apps`, `View History`) |
| `active-focus-session` | [active-focus-session.md](active-focus-session.md) | `ActiveSessionView` 1Hz countdown (`MM:SS` / `H:MM:SS`), `Wake-Up` toggle, `Work` + collapsible `Occasional` apps, `All Apps`, `Quit` + `FrictionDialog` |
| `all-apps` | [all-apps.md](all-apps.md) | `AllAppsView` active-session alphabetical app launcher and `← Back` navigation |
| `manage-apps` | [manage-apps.md](manage-apps.md) | `ManageAppsView` direct `PolicyPickerDialog` (`Work`/`Occasional`/`Normal`/`Distracting`), staged `30s`/`60s` foreground `UnlockWaitDialog`, `"Unlocked (1 session)"` 1-tap re-lock, and `← Back` navigation |
| `history` | [history.md](history.md) | `HistoryView` aggregated daily summaries, recent session activity, and `← Back` navigation |
| `wakeup-alarm-and-completion` | [wakeup-alarm-and-completion.md](wakeup-alarm-and-completion.md) | Lock-screen `WakeupAlarmActivity` + `WakeupAlarmService` ring/stop, baseline `Wake-Up: Off` 3-pulse `USAGE_ALARM` vibration + silent `v3` heads-up completion (`WAC-3`), and `CompletionView` (`Focus Complete`, `Return`) |
| `android-lifecycle-resume` | [android-lifecycle-resume.md](android-lifecycle-resume.md) | `onPause` → `onResume` survival (single cycle & rapid burst) for timer ticks, WebView `onclick`, and DOM sync |
