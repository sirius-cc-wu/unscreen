---
type: "Contracts"
title: "Unscreen Minimalist Launcher System Contracts"
status: "accepted"
generated:
  by: "thinker"
  at: "2026-12-01T01:45:00+08:00"
---

# System Operation Contracts — Minimalist Launcher

Governing ADRs: [ADR-004](../decisions/adr-004-minimalist-launcher-architecture.md), [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) (extending [ADR-001](../decisions/adr-001-cross-platform-architecture.md), [ADR-002](../decisions/adr-002-canonical-dioxus-mobile-architecture.md), and [ADR-005](../decisions/adr-005-vendored-dioxus-lifecycle-recovery.md))  
Governing Requirements: [Launcher BDD Requirements](../requirements/launcher.md)  
Conformance Record: [Launcher Conformance Record](../verification/conformance-launcher.md)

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
    #[serde(alias = "Pinned")]
    Work,
    Occasional,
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
    History,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortedInstalledApps(Vec<InstalledApp>);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VisibleApps {
    pub work_apps: Vec<InstalledApp>,
    pub occasional_apps: Vec<InstalledApp>,
    pub all_apps: Vec<InstalledApp>,
}

pub trait NavCoordinatorHost {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R;
    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R;
}

// Added to CoordinatorError:
//   BlockedDuringFocus, InvalidPackageName, NoActiveSession
```

---

## Lifecycle & State Reconciliation

1. **`SessionCoordinator::new(store, platform)`**: Must load `self.launcher_config = self.store.load_launcher_config().unwrap_or_default()` and initialize `current_route = ViewRoute::Home`, `friction_dialog_open = false`, `occasional_drawer_open = false`, and `installed_apps = Vec::new()`.
2. **`SessionCoordinator::restore_on_launch(&mut self, now_secs: u64)`**: Must reload `self.launcher_config = self.store.load_launcher_config().unwrap_or_default()` **before** `self.store.load_active()?` (avoiding the early-return on `Idle`). On `Resumed` or `CompletedJustNow`, must reset `current_route = ViewRoute::Home`, `friction_dialog_open = false`, and `occasional_drawer_open = false`.
3. **Session Transitions (`start_session`, `tick` -> `Completed`, `abandon`, `dismiss_completion`)**: Must reset `self.current_route = ViewRoute::Home`, `self.friction_dialog_open = false`, and `self.occasional_drawer_open = false`.
4. **Top-Level Render Priority (`App()` in `lib.rs`)**:
   - If `completed_session().is_some()` -> must render `CompletionView`.
   - Else match `current_route()`:
     - `ViewRoute::Home` -> must render `ActiveSessionView` (receiving `work_apps`, `occasional_apps`, `show_occasional`, and `show_friction_dialog`) when `active_session().is_some()`, else `PresetPickerView` (displaying only focus presets, `Manage Apps`, and `View History`).
     - `ViewRoute::AllApps` -> must render `AllAppsView` only when `active_session().is_some()`; when `active_session().is_none()`, must render `PresetPickerView`.
     - `ViewRoute::ManageApps` -> must render `ManageAppsView` (cycling `Normal -> Work -> Occasional -> Distracting -> Normal`).
     - `ViewRoute::History` -> must render `HistoryView`.

---

## Accessor & Navigation Contracts

- `pub fn current_route(&self) -> ViewRoute`
- `pub fn installed_apps(&self) -> &[InstalledApp]`
- `pub fn app_policy(&self, package_name: &str) -> AppPolicy`
- `pub fn launcher_config(&self) -> &LauncherConfig`
- `pub fn friction_dialog_open(&self) -> bool`
- `pub fn set_friction_dialog_open(&mut self, open: bool)`
- `pub fn occasional_drawer_open(&self) -> bool`
- `pub fn set_occasional_drawer_open(&mut self, open: bool)`
- `pub fn poll_nav_event(&self) -> Option<LauncherNavEvent>`: must delegate to `PlatformServices::poll_nav_event()`, which atomically returns `None` when `!is_foreground()` and pops FIFO otherwise.
- `pub fn requeue_nav_event(&self, event: LauncherNavEvent)`: must delegate to `PlatformServices::requeue_nav_event(event)` (`push_front`).
- `pub fn should_apply_nav_event(&self, event: LauncherNavEvent) -> bool`:
  - `Home`: must return `true` when `current_route != ViewRoute::Home || friction_dialog_open || occasional_drawer_open`.
  - `Back`: must return `true` when `friction_dialog_open || completed_session.is_some() || current_route != ViewRoute::Home || occasional_drawer_open`.
  - `Pause`: must return `true` when `occasional_drawer_open` is `true`.
  - `Resume`: must return `false` (handled via coalesced post-drain wakeup in `OC-L9`).
- `pub fn should_tick(&self, now_secs: u64) -> bool`
- `pub fn navigate_to(&mut self, route: ViewRoute) -> Result<(), CoordinatorError>`:
  - Must return `Err(CoordinatorError::BlockedDuringFocus)` if `route == ViewRoute::ManageApps && self.active_session.is_some()`.
  - Must return `Err(CoordinatorError::NoActiveSession)` if `route == ViewRoute::AllApps && self.active_session.is_none()`.
  - Must set `self.occasional_drawer_open = false` whenever `route != ViewRoute::Home`.

---

## Operation Contracts (`OC-L1`–`OC-L4`, `OC-L6`–`OC-L9`)

### OC-L1: `SessionCoordinator::query_sorted_installed_apps(&self) -> Result<SortedInstalledApps, CoordinatorError>` & `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)`
- `query_sorted_installed_apps(&self)` must call `self.platform.list_installed_apps()` without mutating `self`, returning `Ok(SortedInstalledApps(unscreen_core::sort_installed_apps(raw_apps)))` (or `Err(CoordinatorError::Platform(e))`, preserving previous `self.installed_apps`).
- `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)` must update `self.installed_apps` from the validated `SortedInstalledApps` newtype.
- Example: Given unsorted platform apps including `"com.unscreen"`, calling `query_sorted_installed_apps()` followed by `apply_sorted_installed_apps()` stores an alphabetically sorted slice with `"com.unscreen"` omitted; a platform failure leaves `installed_apps()` unchanged.

### OC-L2: `SessionCoordinator::visible_apps(&self) -> VisibleApps`
- When `self.active_session.is_none()`, must return `VisibleApps::default()` (empty `work_apps`, `occasional_apps`, and `all_apps`), enforcing [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) `D1`.
- When `self.active_session.is_some()`, must partition `self.installed_apps` into `VisibleApps { work_apps, occasional_apps, all_apps }`, preserving `self.installed_apps` alphabetical order, and must exclude every app whose policy is `AppPolicy::Distracting` from `work_apps`, `occasional_apps`, and `all_apps`.
- During an active focus session, must place `AppPolicy::Work` apps into `work_apps` and `all_apps`, `AppPolicy::Occasional` apps into `occasional_apps` and `all_apps`, and `AppPolicy::Normal` apps into `all_apps`.
- Example: Given installed apps `Camera (Work)`, `Maps (Occasional)`, `Notes (Normal)`, and `YouTube (Distracting)`: calling `visible_apps()` while idle returns empty `work_apps`, `occasional_apps`, and `all_apps`; calling `visible_apps()` during an active focus session returns `work_apps = [Camera]`, `occasional_apps = [Maps]`, and `all_apps = [Camera, Maps, Notes]`.

### OC-L3: `SessionCoordinator::set_app_policy(&mut self, package_name: &str, policy: AppPolicy) -> Result<(), CoordinatorError>`
- Must return `Err(CoordinatorError::InvalidPackageName)` when `package_name.trim().is_empty()`.
- Must return `Err(CoordinatorError::BlockedDuringFocus)` without modifying `self.launcher_config` when `self.active_session.is_some()`.
- Otherwise must update `self.launcher_config.set_policy(package_name, policy)` (removing the key if `policy == AppPolicy::Normal`) and persist atomically via `self.store.save_launcher_config(&self.launcher_config)?` (`INV-02` in [ADR-001](../decisions/adr-001-cross-platform-architecture.md)).
- Example: Calling `set_app_policy("com.example.maps", AppPolicy::Occasional)` while idle persists `"Occasional"` to `launcher_config.json`; calling it while a session is active returns `Err(CoordinatorError::BlockedDuringFocus)` and leaves the stored file untouched.

### OC-L4: `SessionCoordinator::request_app_launch(&mut self, app: InstalledApp) -> Result<(), CoordinatorError>`
- Must evaluate preconditions in strict precedence order:
  1. If `self.active_session.is_none()`: must return `Err(CoordinatorError::NoActiveSession)` without invoking `self.platform.launch_app`, regardless of `app`'s policy (session-gated launching per [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) `D1`).
  2. Look up `policy = self.launcher_config.policy_for(&app.package_name)`. If `policy == AppPolicy::Distracting`: must return `Err(CoordinatorError::BlockedDuringFocus)` without invoking `self.platform.launch_app` ([ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) `D4`).
  3. Otherwise (`Work`, `Occasional`, or `Normal` during an active focus session): must call `self.platform.launch_app(&app.package_name, &app.activity_name)?`, set `self.current_route = ViewRoute::Home`, set `self.occasional_drawer_open = false`, and return `Ok(())`.
- Example: Calling `request_app_launch` for `Camera (Work)` or `YouTube (Distracting)` while idle returns `Err(CoordinatorError::NoActiveSession)`; calling it during an active session for `YouTube (Distracting)` returns `Err(CoordinatorError::BlockedDuringFocus)`; calling it during an active session for `Maps (Occasional)` while `occasional_drawer_open() == true` launches `Maps`, sets `current_route()` to `ViewRoute::Home`, and sets `occasional_drawer_open()` to `false`.

### OC-L6: `SessionCoordinator::on_home_pressed(&mut self)`
- Must set `self.friction_dialog_open = false`, `self.occasional_drawer_open = false`, and `self.current_route = ViewRoute::Home` (`App()` preserves `CompletionView` if `completed_session().is_some()`, and renders `ActiveSessionView` if `active_session().is_some()`).
- Example: Given `current_route() == ViewRoute::AllApps` and `occasional_drawer_open() == true`, invoking `on_home_pressed()` sets `current_route()` to `ViewRoute::Home` and `occasional_drawer_open()` to `false`.

### OC-L7: `SessionCoordinator::on_back_pressed(&mut self)`
- Must evaluate in strict priority order:
  1. If `self.friction_dialog_open`: set `self.friction_dialog_open = false` and return.
  2. Else if `self.completed_session.is_some()`: call `dismiss_completion()` and return.
  3. Else if `self.current_route` is `AllApps`, `ManageApps`, or `History`: set `self.current_route = ViewRoute::Home` and return.
  4. Else (`self.current_route == ViewRoute::Home`): set `self.occasional_drawer_open = false` (no-op if already `false`).
- Example: Given `current_route() == ViewRoute::Home`, `friction_dialog_open() == false`, and `occasional_drawer_open() == true`, invoking `on_back_pressed()` sets `occasional_drawer_open()` to `false` while keeping `current_route() == ViewRoute::Home`.

### OC-L8: `SessionCoordinator::on_pause_lifecycle(&mut self)`
- Must set `self.occasional_drawer_open = false` so an expanded `Occasional` drawer never remains open across `onPause` / task switches.
- Example: Given `occasional_drawer_open() == true`, invoking `on_pause_lifecycle()` sets `occasional_drawer_open()` to `false`.

### OC-L9: `LauncherNavEvent::Resume` Dispatch (`reconcile_nav_wakeup`)
- On draining one or more `LauncherNavEvent::Resume` events while foregrounded, `reconcile_nav_wakeup` must first execute a single post-drain `tick(now_secs)` (when `is_foreground() && should_tick(now_secs)` is `true`) so any background-expired session transitions cleanly to `CompletionView`, and then perform a coalesced app-list refresh (`OC-L1`) updating `installed_apps` only if the sorted list changed (preserving [ADR-005](../decisions/adr-005-vendored-dioxus-lifecycle-recovery.md) post-tick ordering).
- Example: Given an active session whose target end time elapsed in the background and two queued `LauncherNavEvent::Resume` events, `reconcile_nav_wakeup` drains both events, transitions the session to `completed_session().is_some()` via one `tick(now_secs)`, and queries installed apps once.
