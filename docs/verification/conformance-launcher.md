---
type: "Verification"
title: "Launcher Conformance Record (v0.4.1)"
status: "accepted"
generated:
  by: "thinker"
  at: "2026-12-01T01:45:00+08:00"
---

# Launcher Conformance Record (v0.4.1)

**Baseline:** `4577ede` (`v0.4.1`, incorporating PR #1 `26234e0` and PR #2 `edbe608`)  
**Specifications:** [ADR-004](../decisions/adr-004-minimalist-launcher-architecture.md), [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md), [Launcher Requirements](../requirements/launcher.md), [Launcher System Contracts](../contracts/launcher.md)

---

## Rule & Contract Conformance

| ID | Status | Evidence | Gap | Follow-up owner |
| :--- | :--- | :--- | :--- | :--- |
| `L1` | Partial | `crates/unscreen-app/src/views/preset_view.rs:7-61`; `crates/unscreen-app/src/lib.rs:60-104, 225-233` | UI renders only presets, `Manage Apps`, and `View History` when idle and blocks `AllAppsView` via `render_all_apps_if_active`; however, `SessionCoordinator::navigate_to(ViewRoute::AllApps)` (`crates/unscreen-app/src/coordinator.rs:412-424`) still returns `Ok(())` instead of `Err(CoordinatorError::NoActiveSession)` when `active_session.is_none()` | Builder (`GAP-2`) |
| `L2` | Conforms | `crates/unscreen-app/src/views/preset_view.rs:14`; `active_view.rs:56`; `all_apps_view.rs:14`; `manage_apps_view.rs:33` | — | — |
| `L3` | Conforms | `crates/unscreen-core/src/models.rs:242-253` | — | — |
| `L4` | Conforms | `crates/unscreen-core/src/models.rs:210-217` (`#[serde(alias = "Pinned")]`); `crates/unscreen-app/src/views/manage_apps_view.rs:7-23, 49-52` | — | — |
| `L6` | Partial | `crates/unscreen-app/src/coordinator.rs:439-457, 487-489`; `crates/unscreen-app/src/lib.rs:80-92` | Active-session `visible_apps()` omits `Distracting`, active-session `request_app_launch` returns `Err(CoordinatorError::BlockedDuringFocus)`, and UI exposes no launch path while idle; however, `visible_apps()` while idle still returns `Distracting` in `all_apps` and `request_app_launch` (`coordinator.rs:490-498`) accepts idle calls and retains the retired `PendingPause` branch | Builder (`GAP-1`, `GAP-2`) |
| `L7` | Partial | `android/app/src/main/kotlin/com/unscreen/MainActivity.kt:64-73`; `crates/unscreen-app/src/coordinator.rs:552-575` | `on_back_pressed()` invokes `cancel_deliberate_pause()` on `ViewRoute::DeliberatePause` (`coordinator.rs:544-549, 567`), transitioning to `ViewRoute::AllApps` while idle; `reset_navigation_state()` also clears vestigial `pending_pause` | Builder (`GAP-1`) |
| `L8` | Conforms | `crates/unscreen-core/src/models.rs:232-238`; `crates/unscreen-core/src/storage.rs:26, 42-64, 137-158`; `android/app/src/main/AndroidManifest.xml:1-20` | — | — |
| `L9` | Conforms | `crates/unscreen-app/src/views/active_view.rs:35-123`; `crates/unscreen-app/src/coordinator.rs:110-115, 351-358, 419-421, 503, 572, 580` | — | — |
| `L10` | Conforms | `crates/unscreen-app/src/coordinator.rs:413-415, 468-470` | — | — |
| `L11` | Partial | `crates/unscreen-app/src/lib.rs:60-104, 225-233`; `crates/unscreen-app/src/coordinator.rs:439-457, 480-507` | UI exposes no app launch path while idle, but `SessionCoordinator::visible_apps()` still populates non-empty fields while idle and `SessionCoordinator::request_app_launch` still launches `Work`/`Occasional`/`Normal` apps while idle instead of returning `Err(CoordinatorError::NoActiveSession)` | Builder (`GAP-2`) |
| `Core Types` | Partial | `crates/unscreen-core/src/models.rs:202-253`; `crates/unscreen-core/src/ports.rs:10-34`; `crates/unscreen-app/src/coordinator.rs:15-75` | `ViewRoute::DeliberatePause`, `PendingDeliberatePause`, `LaunchOutcome`, and `CoordinatorError::{PauseNotElapsed, NoPendingPause}` remain present, while `CoordinatorError::NoActiveSession` is not yet defined | Builder (`GAP-1`, `GAP-2`) |
| `Lifecycle & Render` | Partial | `crates/unscreen-app/src/coordinator.rs:94-297`; `crates/unscreen-app/src/lib.rs:123-299` | `App()` routes `AllApps` through `render_all_apps_if_active` and `new`/`restore_on_launch`/transitions reset `occasional_drawer_open`, but `lib.rs:259-287` retains the `ViewRoute::DeliberatePause` match arm and `pause_tick` signal | Builder (`GAP-1`) |
| `should_apply_nav_event` | Partial | `crates/unscreen-app/src/coordinator.rs:371-392` | Checks `occasional_drawer_open`, `friction_dialog_open`, `completed_session`, and `current_route != ViewRoute::Home`, but retains retired `pending_pause.is_some()` and `ViewRoute::DeliberatePause` conditions on `Home` and `Pause` | Builder (`GAP-1`) |
| `navigate_to` | Partial | `crates/unscreen-app/src/coordinator.rs:412-424` | Blocks `ManageApps` during active focus and collapses `occasional_drawer_open` off `Home`, but does not yet reject `ViewRoute::AllApps` with `Err(CoordinatorError::NoActiveSession)` when idle and retains `route != ViewRoute::DeliberatePause` cleanup | Builder (`GAP-1`, `GAP-2`) |
| `OC-L1` | Conforms | `crates/unscreen-app/src/coordinator.rs:427-435, 601-617` | — | — |
| `OC-L2` | Partial | `crates/unscreen-app/src/coordinator.rs:44-49, 439-457` | Partitions `work_apps`, `occasional_apps`, and `all_apps` and excludes `Distracting` while focusing, but still returns non-empty lists (including `Distracting`) when `active_session.is_none()` instead of `VisibleApps::default()` | Builder (`GAP-2`) |
| `OC-L3` | Conforms | `crates/unscreen-app/src/coordinator.rs:460-477` | — | — |
| `OC-L4` | Partial | `crates/unscreen-app/src/coordinator.rs:480-507` | Active-session launch & `occasional_drawer_open = false` reset conform; still takes vestigial `now: Instant` and returns `LaunchOutcome`, lacks idle `Err(CoordinatorError::NoActiveSession)` check, and retains `AppPolicy::Distracting => PendingPause` | Builder (`GAP-1`, `GAP-2`) |
| `OC-L6` | Conforms | `crates/unscreen-app/src/coordinator.rs:110-115, 552-554` | Still clears vestigial `pending_pause` inside `reset_navigation_state()` (`coordinator.rs:112`) | Builder (`GAP-1`) |
| `OC-L7` | Partial | `crates/unscreen-app/src/coordinator.rs:557-575` | Retains retired `ViewRoute::DeliberatePause => self.cancel_deliberate_pause()` arm (`coordinator.rs:567`), which routes idle `DeliberatePause` back to `AllApps` | Builder (`GAP-1`) |
| `OC-L8` | Partial | `crates/unscreen-app/src/coordinator.rs:579-582` | Collapses `occasional_drawer_open`, but invokes vestigial `cancel_deliberate_pause()` (`coordinator.rs:581`), which transitions `ViewRoute::DeliberatePause` to `ViewRoute::AllApps` | Builder (`GAP-1`) |
| `OC-L9` | Conforms | `crates/unscreen-app/src/coordinator.rs:637-669` | — | — |

---

## Tracked Follow-Up Gaps

- **`GAP-1` (Vestigial `DeliberatePause` Cleanup — Builder):** Remove dormant code retired by [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) `D4` (ensuring zero warnings under `cargo clippy --workspace --all-targets -- -D warnings`):
  - `crates/unscreen-app/src/views/pause_view.rs` (`DeliberatePauseView`) and its re-exports in `crates/unscreen-app/src/views/mod.rs:6, 14` and `crates/unscreen-app/src/lib.rs:19`
  - `crates/unscreen-app/src/lib.rs:14, 26, 46-58, 82, 97, 137, 166-171, 209, 232, 259-287` (`PendingDeliberatePause` re-export, `Instant` import, `pause_tick` signal/args, `pause_remaining_secs` polling, and `ViewRoute::DeliberatePause` render arm)
  - `crates/unscreen-app/src/coordinator.rs:4, 11, 20, 26-30, 51-56, 69-72, 87, 112, 305-323, 375, 387, 416-418, 490-498, 510-549, 567, 581` (`Duration`/`Instant` imports, `DELIBERATE_PAUSE_DURATION`, `ViewRoute::DeliberatePause`, `PendingDeliberatePause`, `LaunchOutcome`, `CoordinatorError::{PauseNotElapsed, NoPendingPause}`, `pending_pause`, `pause_remaining_secs`, `confirm_deliberate_pause`, `cancel_deliberate_pause`, and `now: Instant` parameter on `request_app_launch`)
  - Audit `PlatformServices::foreground_epoch` (`crates/unscreen-core/src/ports.rs:63, 101, 119, 141, 214-216`, `crates/unscreen-app/src/platform/android.rs:34, 91, 500-502`), whose only production consumer was `PendingDeliberatePause`, and confirm with the operator whether to prune or retain it.
- **`GAP-2` (Coordinator-Level Active-Session Guard & Tests — Builder):** Enforce the active-session gate ([ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) `D1`, `D4`) directly inside `SessionCoordinator` alongside `GAP-1`:
  - Add `CoordinatorError::NoActiveSession`.
  - Reject `navigate_to(ViewRoute::AllApps)` with `Err(CoordinatorError::NoActiveSession)` when `active_session.is_none()`.
  - Make `visible_apps()` return `VisibleApps::default()` when `active_session.is_none()` and exclude `AppPolicy::Distracting` in all states.
  - Update `request_app_launch(&mut self, app: InstalledApp) -> Result<(), CoordinatorError>` to check `active_session.is_none()` (`Err(CoordinatorError::NoActiveSession)`) before `AppPolicy::Distracting` (`Err(CoordinatorError::BlockedDuringFocus)`).
  - Replace retired ADR-004 / `DeliberatePause` tests in `crates/unscreen-app/tests/coordinator_tests.rs` (including lines `484-490, 533, 596-675, 694-766, 841-843, 891-965, 1108, 1317`) with tests verifying `NoActiveSession`, `BlockedDuringFocus`, and empty idle `visible_apps()`.
- **`GAP-3` (Runtime Verification Harness Advisory):** In `scripts/verify-device.sh:211-219`, `prove-lifecycle` taps `"All Apps"` without scrolling first, which can fail if enough `WORK` apps are configured to push the footer below the fold (as noted in [active-focus-session.md](../ui/surface-map/active-focus-session.md)); `Occasional (<N>)` drawer expand/collapse and `Manage Apps` 4-tier policy cycling are not yet covered by automated `verify-device.sh` commands. Note that `ActiveSessionView` suppresses empty `Work` and `Occasional (<N>)` sections on fresh installs (`crates/unscreen-app/src/views/active_view.rs:83-113`).

---

## Retired Rules & Contracts Traceability

Historical execution and qualification artifacts ([qualification-s4.md](qualification-s4.md)–[qualification-s6.md](qualification-s6.md)) reference launcher rules from [ADR-004](../decisions/adr-004-minimalist-launcher-architecture.md) prior to [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md):

| Retired Identifier | Disposition | Governing Decision |
| :--- | :--- | :--- |
| `Rule L5` (Idle 5-second `DeliberatePause`) | Retired; `Distracting` apps are unlaunchable from `unscreen` in all states | [ADR-006 D4](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) |
| `OC-L5` (`confirm_deliberate_pause`) | Retired; vestigial code tracked for removal in `GAP-1` | [ADR-006 D4](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) |
| `OC-L5b` (`cancel_deliberate_pause`) | Retired; vestigial code tracked for removal in `GAP-1` | [ADR-006 D4](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) |
