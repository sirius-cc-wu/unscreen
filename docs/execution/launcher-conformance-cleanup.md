---
type: "Execution Plan"
title: "Slice Plan: Launcher Conformance Cleanup (GAP-1, GAP-2, GAP-4)"
description: "Just-in-time per-slice Builder plan to prune retired DeliberatePause and foreground_epoch symbols, enforce coordinator-level NoActiveSession and empty idle visible_apps, and bound requeue_nav_event to 64 entries."
status: "accepted"
date: "2026-12-01"
tags: [execution, launcher, rust, cleanup, conformance]
generated: { by: "agent/thinker", at: "2026-12-01T03:34:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-01T03:34:00+08:00" }
---

# Slice Plan: Launcher Conformance Cleanup (`GAP-1`, `GAP-2`, `GAP-4`)

- **Requirements:** [docs/requirements/launcher.md](../requirements/launcher.md) (`L1`, `L6`, `L7`, `L11`)
- **Living Architecture:** [docs/architecture/launcher.md](../architecture/launcher.md) (`A1`, `A3`, `Core Types`, `Lifecycle & Render`, `should_apply_nav_event`, `navigate_to`, `OC-L2`, `OC-L4`, `OC-L6`, `OC-L7`, `OC-L8`)
- **Decision Record:** [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) (`D1`, `D4`)
- **Conformance Gaps:** [docs/verification/conformance-launcher.md](../verification/conformance-launcher.md) (`GAP-1`, `GAP-2`, `GAP-4`)

---

## Deliverables & Exact File/Symbol Checklist

### 1. `unscreen-core` Port & Queue Helpers (`crates/unscreen-core/src/ports.rs`, `crates/unscreen-core/src/lib.rs`, `crates/unscreen-core/tests/domain_tests.rs`)
- Remove `PlatformServices::foreground_epoch`, `MockPlatformServices::foreground_epoch` (field, `Default` initializer, and trait impl), and the unused `AtomicU64` import (`ports.rs:5`).
- Simplify `MockPlatformServices::set_foreground` (`ports.rs:138-143`) to `self.foreground.store(val, Ordering::Release)`.
- Add pure synchronous queue-cap helpers in `crates/unscreen-core/src/ports.rs` and re-export them from `crates/unscreen-core/src/lib.rs`:
  - `pub const MAX_NAV_EVENTS: usize = 64;`
  - `pub fn enqueue_nav_event(queue: &mut VecDeque<LauncherNavEvent>, event: LauncherNavEvent)` — executes `while queue.len() >= MAX_NAV_EVENTS { queue.pop_front(); }`, then calls `queue.push_back(event)`, guaranteeing `queue.len() <= MAX_NAV_EVENTS` even for pre-populated queues of length `> MAX_NAV_EVENTS`.
  - `pub fn requeue_nav_event(queue: &mut VecDeque<LauncherNavEvent>, event: LauncherNavEvent)` — calls `if queue.len() < MAX_NAV_EVENTS { queue.push_front(event); }` (drop-stale-incoming no-op when full so newer back events are never evicted).
- Wire `MockPlatformServices::push_nav_event` and `MockPlatformServices::requeue_nav_event` through `enqueue_nav_event` / `requeue_nav_event`.
- Add host unit tests in `crates/unscreen-core/tests/domain_tests.rs` verifying `enqueue_nav_event` drop-oldest overflow (including pre-populated queues `> MAX_NAV_EVENTS` shrinking to `MAX_NAV_EVENTS`) and `requeue_nav_event` drop-stale-incoming-when-full (preserving newer `Pause` / `Resume` entries at the back), keeping 100% of test helpers outside production `src/`.

### 2. `unscreen-app` Android Adapter (`crates/unscreen-app/src/platform/android.rs`)
- Remove `FOREGROUND_EPOCH`, its `fetch_add` in `nativeSetForeground`, `AndroidPlatformServices::foreground_epoch`, and the unused `AtomicU64` import (`android.rs:17`).
- Replace local `MAX_NAV_EVENTS` / `enqueue_nav_event_locked` (`android.rs:25, 51-56`) and unbounded `requeue_nav_event` (`android.rs:504-509`) with calls to `unscreen_core::enqueue_nav_event` and `unscreen_core::requeue_nav_event` under `NAV_EVENTS.lock().unwrap_or_else(|e| e.into_inner())`.

### 3. `unscreen-app` Coordinator (`crates/unscreen-app/src/coordinator.rs`)
- Remove retired `DeliberatePause` symbols and unused imports: `use std::time::{Duration, Instant};`, `DELIBERATE_PAUSE_DURATION`, `ViewRoute::DeliberatePause`, `PendingDeliberatePause`, `LaunchOutcome`, `CoordinatorError::{PauseNotElapsed, NoPendingPause}`, `pending_pause` field/init/reset/accessor, `pause_remaining_secs`, `confirm_deliberate_pause`, `cancel_deliberate_pause`, and retired `DeliberatePause` / `pending_pause` branches in `should_apply_nav_event`, `navigate_to`, `on_back_pressed`, and `on_pause_lifecycle`.
- Add `CoordinatorError::NoActiveSession` (`#[error("Operation requires an active focus session")]`).
- Update `navigate_to`: return `Err(CoordinatorError::NoActiveSession)` when `route == ViewRoute::AllApps && self.active_session.is_none()`.
- Update `visible_apps`: return `VisibleApps::default()` immediately when `self.active_session.is_none()`; when focusing, partition `Work` / `Occasional` / `Normal` preserving sort order while excluding `Distracting`.
- Update `request_app_launch(&mut self, app: InstalledApp) -> Result<(), CoordinatorError>` (removing `now: Instant` and `LaunchOutcome`): check `self.active_session.is_none()` first (`Err(CoordinatorError::NoActiveSession)`), then `AppPolicy::Distracting` (`Err(CoordinatorError::BlockedDuringFocus)`), otherwise call `self.platform.launch_app(&app.package_name, &app.activity_name)?`, set `self.current_route = ViewRoute::Home`, set `self.occasional_drawer_open = false`, and return `Ok(())`.

### 4. `unscreen-app` UI & Exports (`crates/unscreen-app/src/views/pause_view.rs`, `views/mod.rs`, `lib.rs`)
- Delete `crates/unscreen-app/src/views/pause_view.rs`.
- Remove `pub mod pause_view;` and `pub use pause_view::DeliberatePauseView;` from `crates/unscreen-app/src/views/mod.rs`.
- Update `crates/unscreen-app/src/lib.rs`:
  - Remove `LaunchOutcome`, `PendingDeliberatePause`, and `DeliberatePauseView` re-exports, remove `Instant` import (retain `Duration`), remove `pause_tick` signal and `pause_remaining_secs` polling block, and remove `ViewRoute::DeliberatePause` match arm.
  - Simplify `handle_app_launch(coordinator, app)` and `render_all_apps_if_active(coordinator)`, preserving `log_unexpected_coordinator_error` filtering only `Platform(_)` and `Storage(_)`.
  - Preserve `ManageAppsView` reading `coord_read.installed_apps()` directly.

### 5. Host Unit Tests (`crates/unscreen-app/tests/coordinator_tests.rs`)
- Remove unused imports (`Duration`, `Instant` on line 3; `LaunchOutcome` on line 6; `PlatformServices` on line 12).
- Replace retired ADR-004 / `DeliberatePause` blocks and update idle gating tests:
  - Replace `484-492` with idle `visible_apps()` returning `VisibleApps::default()` (`L11`, `OC-L2`), and idle `navigate_to(ViewRoute::AllApps)` returning `Err(CoordinatorError::NoActiveSession)` (`L1`).
  - Rename `test_launcher_oc_l4_l5_deliberate_pause_and_saturating_duration` (`574-673`) for `OC-L4` / `L6` / `L11`, add a `Normal` sample app alongside `Work`, `Occasional`, and `Distracting`, and assert:
    - Idle `request_app_launch` for `Work`, `Occasional`, `Normal`, and `Distracting` returns `Err(CoordinatorError::NoActiveSession)` with zero platform launches.
    - Active-session `request_app_launch` for `Distracting` returns `Err(CoordinatorError::BlockedDuringFocus)` with zero platform launches; for `Work`/`Occasional`/`Normal`, launches cleanly, sets `current_route = ViewRoute::Home`, and sets `occasional_drawer_open = false`.
  - In `test_launcher_oc_l5b_l6_l7_l8_navigation_and_lifecycle_reconciliation` (`675-768`): rename to `test_launcher_oc_l6_l7_l8_navigation_and_lifecycle_reconciliation`, remove unused `youtube` setup (`681-685`), `let t0 = Instant::now();` (`693`), and `DeliberatePause` steps (`694-717`), while **preserving** root-`Home` `on_back_pressed()` no-op (`719-720`), idle `ManageApps`/`History` Back assertions (`722-731`), active-session assertions (`741-768`), and **adapting** `733-739` (`OC-L6`: navigate to `ViewRoute::History` or active `ViewRoute::AllApps`, set `friction_dialog_open(true)`, call `on_home_pressed()`, and assert `!friction_dialog_open()` and `current_route() == ViewRoute::Home`). Preserve `532-539` active-session restart assertions as well.
  - In `test_should_apply_nav_event_noop_and_active_transitions` (`788-849`): remove unused `youtube` (`788, 791-793`), `pending_pause` (`797`), and the `DeliberatePause` block (`839-849`), while **preserving** `827-837` sub-route coverage by splitting idle (`ManageApps`, `History`) from active-session (`AllApps`, `History`) sub-route assertions.
  - Delete `test_foreground_continuity_and_epoch_in_confirm_deliberate_pause` (`890-967`).
  - In `test_oc_l9_mid_drain_backgrounding_requeues_and_breaks_with_zero_writes` (`1108`, `1143`), switch both `1108` and `1143` to `ViewRoute::History` (or start an active session first) while preserving `assert_eq!(host.peek_count.get(), 11)` at `1151` (and preserving `1194`, `1259` peek-count checks if refactoring file layout).

---

### Test Design & Hygiene Constraints (Builder Stage 4)
- **Declarative What, Factored How**: Do NOT copy-paste 50+ line tests to add new cases. Once >=3 tests share setup, framing, or teardown steps, extract a local Test Driver / Fixture in the test module (`tests/` or `#[cfg(test)]`).
- **One Configurable Fake**: Do NOT create separate mock/stub structs per failure mode; extend a single configurable test double with barriers/flags/closures.
- **Builders & Parameterization**: Use Test Data Builders for verbose configs/tables and shared `run_*_case(...)` helpers or table loops for matrix variants.
- **Deterministic Async**: Use paused/virtual clocks and explicit `Notify`/`oneshot` barriers; never introduce wall-clock sleeps or `yield_now()` polling guesses.
- **Modular Test Files & Pure Prod API**: Keep 100% of test utilities out of production `src/`. Note: keep `coordinator_tests.rs` cleanly factored (`T1`–`T5`), and only split into `tests/{mod.rs, ...}` if adding substantial new boilerplate; if split, preserve `ObservableHost` and all exact `peek_count` assertions (`1151`, `1194`, `1259`).

---

## Verification Commands (CI Parity, Zero Warnings Required)

```bash
cargo fmt --check
RUSTFLAGS="-D warnings" cargo test --workspace
RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets -- -D warnings
RUSTFLAGS="-D warnings" cargo clippy --target aarch64-linux-android -p unscreen-app --no-default-features --features mobile -- -D warnings
```
