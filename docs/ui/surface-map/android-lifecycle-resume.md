# Surface: `android-lifecycle-resume`

## Sub-features
- `ALR-1`: `1Hz` countdown continues updating in the WebView after `onPause` → `onResume`.
- `ALR-2`: WebView `onclick` handlers (`All Apps`, `Quit`, `Return`, presets) remain responsive after `onPause` → `onResume`.
- `ALR-3`: Rapid multi-cycle `onPause` → `onResume` bursts preserve WebView DOM ↔ Rust `VirtualDom` synchronization without dropping Sledgehammer mutation batches.

## How to get to it (user POV)
Start a focus session (or open any screen), press the Android Home button (or switch to another app / lock and unlock screen, including rapid back-to-back transitions), return to `unscreen`, and observe that the countdown ticks and buttons respond normally.

## Driving it with `scripts/verify-device.sh`
Run the single-cycle proof:
```bash
scripts/verify-device.sh prove-lifecycle
```
Proof artifacts are written to `target/verification/artifacts/lifecycle-{before-pause,after-resume-1,after-resume-2,after-resume-tap}/`.

Run the rapid pause/resume burst stress test (`N` cycles, default `5`):
```bash
scripts/verify-device.sh prove-lifecycle-burst 5
```
Proof artifacts are written to `target/verification/artifacts/lifecycle-burst-{before,after-1,after-2,after-tap}/`. Both commands automatically abandon the test session at teardown while preserving artifacts on disk.

## Gotchas
- **Known `v0.5.0` (ADR-005) DOM Desync Hazard**: While single-cycle `prove-lifecycle` passes under ADR-005, unacknowledged `/__edits` `fetch()` aborts during `handleResume` or `onPause` races (or rapid `onResume` → `onPause` → `onResume` bursts, e.g., dismissing `WakeupAlarmActivity`) can silently drop a Sledgehammer mutation batch while clearing `edits_in_progress`. When that happens, the WebView DOM freezes on an older screen (and button `ElementId` clicks become silent no-ops against an already-transitioned Rust `VirtualDom`), even though `prove-lifecycle` passed.
- **Historical `v0.3.0`/`v0.3.1` Regression**: Prior to ADR-005, a single `KEYCODE_HOME` → `am start` permanently latched `WryQueueInner::edits_in_progress = true`, freezing both 1Hz ticks and `onclick` handlers after one post-resume frame.
- Keep **Stay awake** (**保持清醒**) enabled in Developer Options during USB testing so keyguard lock does not interrupt `uiautomator`.
