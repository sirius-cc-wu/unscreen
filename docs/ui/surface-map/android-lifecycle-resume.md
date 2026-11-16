# Surface: `android-lifecycle-resume`

## Sub-features
- `ALR-1`: `1Hz` countdown continues updating in the WebView after `onPause` → `onResume`.
- `ALR-2`: WebView `onclick` handlers (`All Apps`, `Quit`, `Return`, presets) remain responsive after `onPause` → `onResume`.

## How to get to it (user POV)
Start a focus session (or open any screen), press the Android Home button (or switch to another app / lock and unlock screen), return to `unscreen`, and observe the countdown and tap buttons.

## Driving it with `scripts/verify-device.sh`
Run the automated end-to-end proof:
```bash
scripts/verify-device.sh prove-lifecycle
```
Proof artifacts are written to `target/verification/artifacts/lifecycle-{before-pause,after-resume-1,after-resume-2,after-resume-tap}/`.

## Gotchas
- **Known Regression on `v0.3.0` and `v0.3.1`**: After `KEYCODE_HOME` (`onPause`→`onStop`) followed by `am start` (`onStart`→`onResume`), the WebView renders **one** post-resume update and then freezes—both the 1Hz timer and all `onclick` handlers stop responding while the process remains alive.
- Keep **Stay awake** (**保持清醒**) enabled in Developer Options during USB testing so keyguard lock does not interrupt `uiautomator`.
