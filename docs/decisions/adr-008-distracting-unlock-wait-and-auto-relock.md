---
type: "Architecture Decision"
title: "ADR-008: 60-Second Foreground Unlock Wait and Fail-Closed 1-Session Auto-Relock"
description: "Replace 1-tap Distracting exit with a pure-core 60s foreground-only UnlockWait preserving normal screen timeout, plus persisted 1-session unlocks with fail-closed auto-relock."
id: "ADR-008"
status: "accepted"
date: "2026-12-22"
supersedes: ""
superseded_by: ""
tags: [architecture, decision, rust, dioxus, android, launcher, focus]
generated: { by: "agent/thinker", at: "2026-12-22T04:30:00+08:00" }
verified: { by: "process:gate2-goldfish", at: "2026-12-22T04:23:36+08:00" }
---

# ADR-008: 60-Second Foreground Unlock Wait and Fail-Closed 1-Session Auto-Relock

Amends: [ADR-006](adr-006-session-gated-launcher-and-work-occasional-split.md) (D2, D4, and I2).

## Context

Under [ADR-006](adr-006-session-gated-launcher-and-work-occasional-split.md), `Manage Apps` cycled `Distracting -> Normal` in one tap and barred `Distracting` apps unconditionally. That created a low-friction impulse bypass and let forgotten one-off unblocks revert silently to `Normal`. Within Unscreen's air-gapped, no-Device-Admin boundary, unlocking a `Distracting` app must require deliberate foreground waiting and automatic re-locking across focus sessions.

## Decision

D1. **Asymmetric Exit Guard and Pure-Core 60-Second Foreground `UnlockWait`.**
Moving toward `Distracting` stays one tap per step. Leaving `Distracting` requires a 60-second foreground-only `UnlockWait` in `unscreen-core` reusing monotonic clamping (`calculate_remaining_secs`). `set_app_policy` rejects direct exits from `Distracting` with `UnlockWaitRequired` (`InvalidPackageName > BlockedDuringFocus > UnlockWaitRequired`, with `InvalidPackageName > BlockedDuringFocus` shared across package-taking mutators). `MainActivity.kt` keeps normal screen timeout without `FLAG_KEEP_SCREEN_ON`. Any interruption (`Cancel`, `Back`, `Home`, `Pause`, `Resume` overflow guard, route change, session start, or launch restore) cancels the wait and discards progress.
Reason: Wall-clock foreground waiting defeats muscle-memory tapping without keyboard or Device Admin complexity; clearing on `Resume` prevents surviving a dropped `Pause` under queue overflow.

D2. **Dual Resolution at Zero and 1-Tap Re-Lock.**
At `0`s, `UnlockWaitDialog` enables primary `"Unlock for 1 Session"` (retaining `Distracting`) and secondary `"Mark as Normal"`. Confirmation is fail-closed: storage failure keeps config unchanged and leaves the modal open at `0`s. Tapping a temporarily unlocked `Distracting` app while idle revokes its unlock in one tap.
Reason: Defaulting to a 1-session exemption limits accidental permanent unblocking while keeping manual re-locking effortless.

D3. **Sparse `temporary_unlocks` with Load-Time Normalization.**
`LauncherConfig` persists a sparse, serde-defaulted `temporary_unlocks` set atomically in `launcher_config.json`, omitted when empty. `load_launcher_config()` normalizes loaded configs to prune orphaned entries whose policy is not `Distracting`, and `is_temporarily_unlocked` verifies both policy and set membership.
Reason: Existing configs load unchanged, empty sets avoid JSON noise, and dual checks eliminate invalid policy-unlock states.

D4. **Session-Scoped Exemption and Pre-Mutation Auto-Relock.**
Temporarily unlocked `Distracting` apps stay hidden while idle (`NoActiveSession`), appear solely in `All Apps` (never `Work` or `Occasional`) during the next active focus session, and relock together when that session terminates (`tick`, `restore_on_launch`, or `abandon`). When any unlock is active, `SessionCoordinator` persists the cleared set atomically before mutating `active_session`, cancelling alarms, firing cues, writing history, or clearing `active_session.json`; when empty, it skips writing `launcher_config.json`.
Reason: Persisting relock before irreversible termination side effects prevents history corruption, lost alarms, or stale unlocks across crashes; skipping empty writes avoids unnecessary I/O and protects unreadable configs on boot fallback.

### Invariants

- **I1 (Exit Barrier):** No idle operation leaves `Distracting` or grants a `Temporary Unlock` outside a completed 60-second `confirm_unlock_wait`.
- **I2 (Subset Invariant):** Every entry in `temporary_unlocks` has stored policy `Distracting`.
- **I3 (Foreground-Only):** `MainActivity.kt` omits `FLAG_KEEP_SCREEN_ON` for `UnlockWait`; no wait survives backgrounding, `Pause`, `Resume`, `Home`, `Back`, or route exit.
- **I4 (Fail-Closed Relock):** Storage failure while clearing unlocks on termination leaves session, snapshot, history, alarm, and unlock state unchanged.

## Consequences

- Unblocking a `Distracting` app costs 60 continuous foreground seconds without forcing the screen awake; re-locking is one tap and automatic per session.
- Legacy `launcher_config.json` files migrate transparently; `android/` stays unchanged and air-gapped.
- Accepted after Gate 2 (`VERIFIED`, 82/82 tests, zero warnings) in PR #13 (`6d506a4`); live Android Gate 3 follows CI APK delivery.

## Trace

- Blueprint: [`docs/architecture/launcher.md`](../architecture/launcher.md)
- Requirements: [`docs/requirements/launcher.md`](../requirements/launcher.md)
- Verification: [`docs/verification/qualification-distracting-unlock-friction.md`](../verification/qualification-distracting-unlock-friction.md)
- Amended ADR: [`ADR-006`](adr-006-session-gated-launcher-and-work-occasional-split.md)
