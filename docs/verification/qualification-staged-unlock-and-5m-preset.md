---
type: "Qualification"
title: "Qualification: Test Hygiene, 5m Preset, Staged 30s/60s Unlock Wait & ActiveOverlay Policy Picker"
description: "Combined Gate 2 two-lane Goldfish verdicts for PR #24, PR #25, and PR #26 plus live Gate 3 Android SH-M27 verification receipts for main 631ccc3."
status: "accepted"
date: "2026-12-30"
tags: [verification, qualification, gate2, gate3, launcher, presets, android]
generated: { by: "agent/thinker", at: "2026-12-30T00:04:00+08:00" }
verified: { by: "process:gate-3", at: "2026-12-30T00:03:40+08:00" }
---

# Qualification: Test Hygiene, `5m` Preset, Staged `30s`/`60s` Unlock Wait & `ActiveOverlay` Policy Picker

**Overall Verdict:** **`VERIFIED`** (Gate 2 + CI APK + live Gate 3 on `SH-M27`)

## Governed Changes

| PR | Merge Commit | Scope | Host Tests (`-D warnings`) | Clippy / Fmt | Gate 2 Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **#24** | `c3fe52e` | Shared `CoordinatorTestHarness`, split `coordinator/` test binary, exhaustive `AppPolicy` 4×4 matrix, 2 deterministic property tests (`src/` frozen) | `88 passed, 0 failed` | `0 warnings` / pass | `APPROVE` / `VERIFIED` |
| **#25** | `d00b224` | `DurationPreset::FiveMinutes` replacing `10m` in `ALL` (keeping legacy `TenMinutes` serde) + `scripts/verify-device.sh` | `89 passed, 0 failed` | `0 warnings` / pass | Clean / `VERIFIED` |
| **#26** | `631ccc3` | Staged `30s`/`60s` `UnlockWait`, `ActiveOverlay` enum, `PolicyPickerDialog`, deletion of `next_app_policy()` and `.is_ready()`, overlay-identity `modal_error` | `90 passed` (PR branch) / `91 passed` (merged `main` `631ccc3`) | `0 warnings` / pass | `APPROVE` / `VERIFIED` |

## CI Build Receipt (`main` `631ccc3`)

- **Workflow Run:** `52557381469` (`CI & Release`) — **`success`**
  - `Build Android APK`: passed in `2m22s` (signed release APK uploaded and verified)
  - `Test & Lint (Host & Android Target)`: passed in `5m33s` (formatting, workspace tests, host clippy, Android target clippy, release desktop binary)

## Live Gate 3 Receipts (`SH-M27` / `SX4LHMB491800667`, In-Place `install -r`)

- **Install:** `adb -s SX4LHMB491800667 install -r /tmp/unscreen-gate3-apk/unscreen-android-apk/app-release.apk` → `Performing Streamed Install` / `Success` (app data preserved).
- **`doctor` & `prove-lifecycle` (`5m`):**
  - `DOCTOR OK`: `com.unscreen (versionCode=14 minSdk=30 targetSdk=34 versionName=0.7.0)`
  - `PRE-PAUSE OK`: timer ticked `04:53 -> 04:47`
  - `POST-RESUME TIMER OK`: `04:40 -> 04:34`
  - `POST-RESUME ONCLICK OK`: navigated to `All Apps` post-resume
  - `ABANDON OK`: abandoned cleanly back to `UNSCREEN`
- **Home Preset Picker (`home-5m`):** Rendered `['UNSCREEN', 'Commit to deep focus. Turn off screen.', '5m', '20m', '30m', '45m', '60m', '90m', '120m', '7h', 'Manage Apps', 'View History']` (`10m` absent).
- **`Manage Apps` & `PolicyPickerDialog` (non-destructive):**
  - Updated subtitle confirmed: `"Tap an app to choose its policy (tap Distracting to unlock)"`.
  - Tapping `"Authenticator Occasional"` opened `PolicyPickerDialog` with `['Authenticator', 'Work', 'Occasional', 'Normal', 'Distracting', 'Cancel']`.
  - `KEYCODE_BACK` dismissed `PolicyPickerDialog` while remaining on `MANAGE APPS` with `"Authenticator Occasional"` unchanged.
- **Staged `30s`/`60s` `UnlockWaitDialog` (non-destructive):**
  - Tapping `"Chrome Distracting"` (`unlock-wait-t0`): `"Wait in the foreground: 30s for 1 session, 60s for Normal."`, countdown `53s`, `Unlock for 1 Session` (`enabled="false"`), `Mark as Normal` (`enabled="false"`), `Cancel` (`enabled="true"`).
  - After ~32s continuous foreground (`unlock-wait-t32`): countdown `18s`, **`Unlock for 1 Session` (`enabled="true"`)**, **`Mark as Normal` (`enabled="false"`)**, `Cancel` (`enabled="true"`).
  - Tapping `Cancel` closed the modal with `"Chrome Distracting"` unchanged; `KEYCODE_BACK` returned to `UNSCREEN`.
- **Logcat Crash Audit:** Zero fatal crashes (`FATAL EXCEPTION` / `SIGSEGV` / `SIGABRT`) for `com.unscreen`.

## Trace

- Decisions: [`ADR-010`](../decisions/adr-010-staged-unlock-wait-and-policy-picker.md) (supersedes `ADR-008`)
- Requirements: [`launcher.md`](../requirements/launcher.md), [`unscreen.md`](../requirements/unscreen.md), [`wakeup-alarm.md`](../requirements/wakeup-alarm.md)
- Surface Map: [`docs/ui/surface-map/`](../ui/surface-map/README.md)
