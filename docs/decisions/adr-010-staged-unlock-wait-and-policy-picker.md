---
type: "Architecture Decision"
title: "ADR-010: Staged 30s/60s Unlock Wait and ActiveOverlay Policy Picker"
description: "Replace uniform 60s unlock waiting and linear policy cycling with a pure-core staged 30s/60s foreground UnlockWait and a mutually exclusive ActiveOverlay backing a direct PolicyPickerDialog."
id: "ADR-010"
status: "accepted"
date: "2026-12-30"
supersedes: "ADR-008"
superseded_by: ""
tags: [architecture, decision, rust, dioxus, android, launcher, focus]
generated: { by: "agent/thinker", at: "2026-12-30T00:04:00+08:00" }
verified: { by: "process:gate-1", at: "2026-12-29T16:10:52Z" }
---

# ADR-010: Staged 30s/60s Unlock Wait and `ActiveOverlay` Policy Picker

## Context

Requiring 60s foreground wait for a 1-session exemption on a `Distracting` app added disproportionate friction versus permanent `Normal` reclassification. The linear `Manage Apps` tap ring forced `Occasional -> Work` or `Occasional -> Normal` edits through `Distracting`, and separate modal flags risked overlapping overlays. This decision supersedes `ADR-008` and replaces `ADR-006`'s tap ring and unconditional `Distracting` unreachability (`D2`, `D4`, `I2`), keeping `ADR-006`'s session-gated launcher, 4-tier `AppPolicy` enum, `Pinned` alias, and `Work`/`Occasional` split intact.

## Decision

D1. **Pure-Core Staged 30s/60s Foreground `UnlockWait`.**
Leaving `Distracting` requires a foreground-only `UnlockWait` starting at 60 seconds in the domain core, reusing monotonic clamping (`calculate_remaining_secs`) with normal Android screen timeout (no `FLAG_KEEP_SCREEN_ON`). `UnlockResolution` defines staged thresholds: `TemporaryOneSession` unlocks after 30 continuous foreground seconds (`<= 30s` remaining); `PermanentNormal` requires 60 continuous foreground seconds (`0s` remaining). `UnlockWait::is_ready_for(resolution)` replaces any untyped readiness check. `set_app_policy` rejects direct exits from `Distracting` with `UnlockWaitRequired` (`InvalidPackageName > BlockedDuringFocus > UnlockWaitRequired`). Any interruption (`Cancel`, `Back`, `Home`, `Pause`, `Resume` overflow guard, route exit, session start, or launch restore) cancels the wait and discards progress even past 30s elapsed.
Reason: Proportional staging lowers impulse friction for temporary access while keeping permanent unblocking deliberate and air-gapped.

D2. **Mutually Exclusive `ActiveOverlay` and Direct `PolicyPickerDialog`.**
The session coordinator stores all modals (`FrictionDialog`, `UnlockWait(UnlockWait)`, `PolicyPicker(InstalledApp)`) in a single `active_overlay: Option<ActiveOverlay>` field. `set_friction_dialog_open(true)` applies only during an active focus session with no conflicting overlay. Tapping a non-`Distracting` app while idle opens an OLED `PolicyPickerDialog` (`Work`, `Occasional`, `Normal`, `Distracting`, `Cancel`) that persists the selected policy directly without cycling through `Distracting` when switching among non-`Distracting` tiers; `next_app_policy` is removed. `Pause` and `Resume` clear `UnlockWait` and `PolicyPicker` while preserving `FrictionDialog`. Modal error state clears only when overlay identity (variant plus target app) changes, never on 1Hz countdown ticks.
Reason: A single sum type makes overlapping modals unrepresentable, collapses `Back`/`Home` logic, and eliminates the `Occasional -> Work` trap without view-local modal state.

D3. **Fail-Closed Confirmation, Sparse `temporary_unlocks`, and Pre-Mutation Auto-Relock.**
Confirming a ready `UnlockWait` or `PolicyPickerDialog` selection is fail-closed: storage failure leaves config unchanged and keeps the modal open. Tapping a temporarily unlocked `Distracting` app while idle revokes its unlock in one tap. `LauncherConfig` persists a sparse, serde-defaulted `temporary_unlocks` set in `launcher_config.json`, omitted when empty and pruned on load for any non-`Distracting` package. Temporarily unlocked apps stay hidden while idle, appear solely in `All Apps` during the next focus session, and relock together on termination (`tick`, `restore_on_launch`, `abandon`). When non-empty, cleared unlocks persist atomically before mutating active session state, cancelling alarms, firing cues, writing history, or clearing `active_session.json`; empty sets skip config writes.
Reason: Pre-mutation relock and load-time pruning prevent stale unlocks, lost alarms, or corrupted history across crashes.

### Invariants

- **I1 (Staged Exit Barrier):** No idle operation leaves `Distracting` or grants a `Temporary Unlock` outside `confirm_unlock_wait` (`>= 30s` `TemporaryOneSession`, `60s` `PermanentNormal`).
- **I2 (Single Overlay):** At most one overlay exists in `SessionCoordinator`; no `UnlockWait` or `PolicyPicker` survives `Cancel`, `Back`, `Home`, `Pause`, `Resume`, route exit, session start, or launch restore.
- **I3 (Subset & Foreground-Only):** Every `temporary_unlocks` entry has policy `Distracting`, and `MainActivity` omits `FLAG_KEEP_SCREEN_ON` for `UnlockWait`.
- **I4 (Fail-Closed Relock & Errors):** Storage failures keep state unchanged and active modals open across ticks; non-empty relock persists before irreversible session side effects.

## Consequences

- Temporary 1-session unlocks drop from 60s to 30s, permanent reclassification stays 60s, and `Occasional -> Work` switches directly.
- Legacy `launcher_config.json` files stay compatible; Android native code stays untouched and air-gapped.
- Accepted after Gate 2 (`VERIFIED`, 90/90 on PR #26 branch / 91/91 on merged `main` `631ccc3`, zero warnings) and live Gate 3 proof on Android (`SH-M27`).

## Trace

- Affected subsystems: domain models, session coordinator, launcher views and modal dialogs, verification harness.
- Requirements: [`launcher.md`](../requirements/launcher.md).
- Verification: [`qualification-staged-unlock-and-5m-preset.md`](../verification/qualification-staged-unlock-and-5m-preset.md).
