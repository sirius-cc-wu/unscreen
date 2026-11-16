---
type: "Contracts"
title: "Unscreen Minimalist Launcher System Contracts"
status: "draft"
generated:
  by: "thinker"
  at: "2026-11-16T01:22:00+08:00"
---

# System Operation Contracts — Minimalist Launcher

Governing ADR: [ADR-004](../decisions/adr-004-minimalist-launcher-architecture.md) (extending [ADR-001](../decisions/adr-001-cross-platform-architecture.md) and [ADR-002](../decisions/adr-002-canonical-dioxus-mobile-architecture.md))  
Governing Requirements: [Launcher BDD Requirements](../requirements/launcher.md)

---

## Core Types, Storage & Mock Signatures

```rust
// crates/unscreen-core/src/models.rs
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    pub package_name: String,
    pub activity_name: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AppPolicy {
    Pinned,
    #[default]
    Normal,
    Distracting,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub policies: BTreeMap<String, AppPolicy>,
}

impl LauncherConfig {
    pub fn policy_for(&self, package_name: &str) -> AppPolicy;
    pub fn set_policy(&mut self, package_name: &str, policy: AppPolicy); // removes key if Normal
}

pub fn sort_installed_apps(apps: Vec<InstalledApp>) -> Vec<InstalledApp>;

// crates/unscreen-core/src/storage.rs
impl JsonStore {
    pub const LAUNCHER_CONFIG_FILE: &'static str = "launcher_config.json";
    pub fn save_launcher_config(&self, config: &LauncherConfig) -> Result<(), StorageError>;
    pub fn load_launcher_config(&self) -> Result<LauncherConfig, StorageError>; // Ok(default) if missing/whitespace
}

// crates/unscreen-core/src/ports.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherNavEvent { Home, Back, Resume, Pause }

// Added to PlatformError: Launcher(String)
// Added to MockPlatformServices:
//   installed_apps: Mutex<Vec<InstalledApp>>,
//   launched_apps: Mutex<Vec<(String, String)>>,
//   nav_events: Mutex<VecDeque<LauncherNavEvent>>,
//   fail_launcher: Mutex<bool>,
//   set_installed_apps(&self, apps: Vec<InstalledApp>),
//   push_nav_event(&self, event: LauncherNavEvent),
//   set_fail_launcher(&self, fail: bool),

// crates/unscreen-app/src/coordinator.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewRoute {
    #[default]
    Home,
    AllApps,
    ManageApps,
    DeliberatePause,
    History,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDeliberatePause {
    pub app: InstalledApp,
    pub started_at: std::time::Instant,
    pub foreground_epoch: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchOutcome {
    Launched,
    PendingPause,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortedInstalledApps(Vec<InstalledApp>);

pub trait NavCoordinatorHost {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R;
    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R;
}

// Added to CoordinatorError:
//   BlockedDuringFocus, PauseNotElapsed, NoPendingPause, InvalidPackageName
```

---

## Lifecycle & State Reconciliation

1. **`SessionCoordinator::new(store, platform)`**: Loads `self.launcher_config = self.store.load_launcher_config().unwrap_or_default()` and initializes `current_route = ViewRoute::Home`, `pending_pause = None`, `friction_dialog_open = false`, `installed_apps = Vec::new()`.
2. **`SessionCoordinator::restore_on_launch(&mut self, now_secs: u64)`**: Loads `self.launcher_config = self.store.load_launcher_config().unwrap_or_default()` **before** `self.store.load_active()?` (avoiding the early-return on `Idle`). On `Resumed` or `CompletedJustNow`, resets `current_route = ViewRoute::Home`, `pending_pause = None`, and `friction_dialog_open = false`.
3. **Session Transitions (`start_session`, `tick` -> `Completed`, `abandon`, `dismiss_completion`)**: Reset `self.current_route = ViewRoute::Home`, `self.pending_pause = None`, and `self.friction_dialog_open = false`.
4. **Top-Level Render Priority (`App()` in `lib.rs`)**:
   - If `completed_session().is_some()` -> render `CompletionView`.
   - Else match `current_route()`:
     - `ViewRoute::Home` -> `ActiveSessionView` if `active_session().is_some()` else `PresetPickerView`.
     - `ViewRoute::AllApps` -> `AllAppsView`.
     - `ViewRoute::ManageApps` -> `ManageAppsView`.
     - `ViewRoute::DeliberatePause` -> `DeliberatePauseView`.
     - `ViewRoute::History` -> `HistoryView`.

---

## Accessor & Navigation Contracts

- `pub fn current_route(&self) -> ViewRoute`
- `pub fn pending_pause(&self) -> Option<&PendingDeliberatePause>`
- `pub fn pause_remaining_secs(&self, now: std::time::Instant) -> Option<u32>` (returns `None` if `!self.platform.is_foreground()` or `pending.foreground_epoch != self.platform.foreground_epoch()`, otherwise `Some(5u64.saturating_sub(now.saturating_duration_since(started_at).as_secs()) as u32)`)
- `pub fn installed_apps(&self) -> &[InstalledApp]`
- `pub fn app_policy(&self, package_name: &str) -> AppPolicy`
- `pub fn launcher_config(&self) -> &LauncherConfig`
- `pub fn friction_dialog_open(&self) -> bool`
- `pub fn set_friction_dialog_open(&mut self, open: bool)`
- `pub fn poll_nav_event(&self) -> Option<LauncherNavEvent>`: delegates to `PlatformServices::poll_nav_event()`, which atomically returns `None` when `!is_foreground()` and pops FIFO otherwise.
- `pub fn requeue_nav_event(&self, event: LauncherNavEvent)`: delegates to `PlatformServices::requeue_nav_event(event)` (`push_front`).
- `pub fn should_apply_nav_event(&self, event: LauncherNavEvent) -> bool`
- `pub fn should_tick(&self, now_secs: u64) -> bool`
- `pub fn navigate_to(&mut self, route: ViewRoute) -> Result<(), CoordinatorError>`:
  - Returns `Err(CoordinatorError::BlockedDuringFocus)` if `route == ViewRoute::ManageApps && self.active_session.is_some()`.
  - Clears `self.pending_pause = None` when navigating away from `ViewRoute::DeliberatePause`.

---

## Operation Contracts (`OC-L1`–`OC-L9`)

### OC-L1: `SessionCoordinator::query_sorted_installed_apps(&self) -> Result<SortedInstalledApps, CoordinatorError>` & `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)`
- `query_sorted_installed_apps(&self)` calls `self.platform.list_installed_apps()` without mutating `self`, returning `Ok(SortedInstalledApps(unscreen_core::sort_installed_apps(raw_apps)))` (or `Err(CoordinatorError::Platform(e))`, preserving previous `self.installed_apps`).
- `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)` updates `self.installed_apps` from the validated `SortedInstalledApps` newtype.

### OC-L2: `SessionCoordinator::visible_apps(&self) -> (Vec<InstalledApp>, Vec<InstalledApp>)`
- Returns `(pinned_apps, all_apps)` from `self.installed_apps` and `self.launcher_config`, preserving `self.installed_apps` order.
- `pinned_apps` includes apps where `self.launcher_config.policy_for(&app.package_name) == AppPolicy::Pinned`.
- `all_apps` includes all `self.installed_apps` when `self.active_session.is_none()`, and all non-`AppPolicy::Distracting` apps when `self.active_session.is_some()`.
- If `self.active_session.is_some()`, all `AppPolicy::Distracting` apps are excluded from both `pinned_apps` and `all_apps`.

### OC-L3: `SessionCoordinator::set_app_policy(&mut self, package_name: &str, policy: AppPolicy) -> Result<(), CoordinatorError>`
- If `package_name.trim().is_empty()`: Returns `Err(CoordinatorError::InvalidPackageName)`.
- If `self.active_session.is_some()`: Returns `Err(CoordinatorError::BlockedDuringFocus)` without modifying `self.launcher_config`.
- Otherwise updates `self.launcher_config.set_policy(package_name, policy)` and persists atomically via `self.store.save_launcher_config(&self.launcher_config)?` (`INV-02` in [ADR-001](../decisions/adr-001-cross-platform-architecture.md)).

### OC-L4: `SessionCoordinator::request_app_launch(&mut self, app: InstalledApp, now: std::time::Instant) -> Result<LaunchOutcome, CoordinatorError>`
- Look up `policy = self.launcher_config.policy_for(&app.package_name)`.
- **Case `Distracting` & `self.active_session.is_some()`**: Returns `Err(CoordinatorError::BlockedDuringFocus)`.
- **Case `Distracting` & `self.active_session.is_none()`**: Sets `self.pending_pause = Some(PendingDeliberatePause { app, started_at: now, foreground_epoch: self.platform.foreground_epoch() })`, sets `self.current_route = ViewRoute::DeliberatePause`, returns `Ok(LaunchOutcome::PendingPause)`.
- **Case `Pinned` or `Normal`**: Calls `self.platform.launch_app(&app.package_name, &app.activity_name)?`, resets `self.current_route = ViewRoute::Home`, returns `Ok(LaunchOutcome::Launched)`.

### OC-L5: `SessionCoordinator::confirm_deliberate_pause(&mut self, now: std::time::Instant) -> Result<(), CoordinatorError>`
- If `self.active_session.is_some()`: Clears `self.pending_pause = None`, resets `self.current_route = ViewRoute::Home`, returns `Err(CoordinatorError::BlockedDuringFocus)`.
- If `!self.platform.is_foreground()`: Calls `self.on_pause_lifecycle()` and returns `Err(CoordinatorError::NoPendingPause)`.
- If `self.pending_pause` is `None`: Returns `Err(CoordinatorError::NoPendingPause)`.
- If `pending.foreground_epoch != self.platform.foreground_epoch()`: Calls `self.on_pause_lifecycle()` and returns `Err(CoordinatorError::NoPendingPause)`.
- If `now.saturating_duration_since(started_at) < Duration::from_secs(5)`: Returns `Err(CoordinatorError::PauseNotElapsed)`.
- Otherwise calls `self.platform.launch_app(&app.package_name, &app.activity_name)?`, clears `self.pending_pause = None`, resets `self.current_route = ViewRoute::Home`, returns `Ok(())`.

### OC-L5b: `SessionCoordinator::cancel_deliberate_pause(&mut self)`
- Clears `self.pending_pause = None`.
- If `self.current_route == ViewRoute::DeliberatePause`, sets `self.current_route = ViewRoute::AllApps`.

### OC-L6: `SessionCoordinator::on_home_pressed(&mut self)`
- Clears `self.pending_pause = None` and sets `self.friction_dialog_open = false`.
- Sets `self.current_route = ViewRoute::Home` (`App()` preserves `CompletionView` if `completed_session().is_some()`, and renders `ActiveSessionView` if `active_session().is_some()`).

### OC-L7: `SessionCoordinator::on_back_pressed(&mut self)`
- If `self.friction_dialog_open`: Sets `self.friction_dialog_open = false` and returns.
- If `self.completed_session.is_some()`: Calls `dismiss_completion()` and resets `self.current_route = ViewRoute::Home`.
- If `self.current_route == ViewRoute::DeliberatePause`: Calls `cancel_deliberate_pause()` (returns to `ViewRoute::AllApps`).
- If `self.current_route` is `AllApps`, `ManageApps`, or `History`: Sets `self.current_route = ViewRoute::Home`.
- If `self.current_route == ViewRoute::Home`: No-op.

### OC-L8: `SessionCoordinator::on_pause_lifecycle(&mut self)`
- Calls `cancel_deliberate_pause()` so a 5-second pause cannot expire passively while locked or backgrounded.

### OC-L9: `LauncherNavEvent::Resume` Dispatch
- On draining one or more `LauncherNavEvent::Resume` events while foregrounded, `unscreen-app` performs a coalesced app-list refresh (`OC-L1`) only if the sorted list changed, and executes a single post-drain `tick(now_secs)` (when `should_tick(now_secs)` is `true`) after all queued navigation events are processed so any background-expired session transitions cleanly to `CompletionView`.
