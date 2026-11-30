---
type: "Architecture"
title: "Unscreen Minimalist Launcher Architecture"
description: "Living subsystem architecture, Larman logical/process/data views, native architecture rules (A1-A5), and coordinator operation contracts (OC-L1..OC-L4, OC-L6..OC-L9) for the session-gated text-only Android Home launcher."
status: "accepted"
date: "2026-12-01"
tags: [architecture, rust, dioxus, android, launcher, hexagonal]
generated: { by: "agent/thinker", at: "2026-12-01T02:47:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-01T02:47:00+08:00" }
---

# Unscreen Minimalist Launcher Architecture

Requirements: [Launcher Requirements](../requirements/launcher.md)  
Conformance Record: [Launcher Conformance Record](../verification/conformance-launcher.md)

---

## 1. Architectural Factors

| Factor | Requirement / Constraint | Design Choice & Verification Basis |
| :--- | :--- | :--- |
| **Session-Gated Focus UX** | Idle unlock must present only focus presets, `Manage Apps`, and `View History`; app launching requires an active `FocusSession` (`L1`, `L6`, `L9`, `L11`). | `PresetPickerView` omits app lists and `All Apps`; `ActiveSessionView` expands `Work` apps and tucks `Occasional` apps behind a self-collapsing drawer; `SessionCoordinator` enforces `NoActiveSession` / `BlockedDuringFocus`. |
| **Air-Gapped Privacy** | Zero network permissions (`L8`), zero telemetry, and no Play-Store `QUERY_ALL_PACKAGES` broad permission. | `AndroidManifest.xml` omits `INTERNET`/`ACCESS_NETWORK_STATE`/`ACCESS_WIFI_STATE` and uses `<queries>` scoped to `ACTION_MAIN` + `CATEGORY_LAUNCHER`. |
| **Resident Launcher Lifecycle** | Pressing Android Home or Back must never destroy `WryActivity` or freeze the WebView event loop (`L7`). | `MainActivity.kt` stays resident (`singleTask`), routes `onNewIntent`/`onBackPressed`/`onPause`/`onResume` through JNI, and forwards `WebView.onPause`/`onResume`. |
| **Host Testability & Pure Core** | Domain sorting, policy persistence, and coordinator state machines must run deterministically in host unit tests without Android or Dioxus runtime. | `unscreen-core` depends only on `serde`, `serde_json`, and `thiserror`; `PlatformServices` abstracts hardware/JNI operations behind synchronous trait methods with `MockPlatformServices` and `DesktopPlatformServices`. |
| **Atomic Local Policy Persistence** | Policy changes (`Work`, `Occasional`, `Distracting`) must survive crashes and migrate legacy `"Pinned"` configs (`L4`, `L8`). | `JsonStore` writes `launcher_config.json` via temporary file, `sync_all()`, and atomic `rename()`; `AppPolicy::Work` accepts `#[serde(alias = "Pinned")]`. |

---

## 2. Logical View & Dependency Boundaries

```mermaid
flowchart LR
    Shell["Android Shell (android/: MainActivity.kt, AndroidManifest.xml)"]
    App["Application & UI (unscreen-app: App(), views, SessionCoordinator)"]
    Adapters["Platform Adapters (AndroidPlatformServices, DesktopPlatformServices)"]
    Core["Domain Core & Ports (unscreen-core: models, JsonStore, PlatformServices, MockPlatformServices)"]

    Shell -->|JNI lifecycle & Home/Back hooks| Adapters
    App -->|orchestrates & queries| Adapters
    App -->|depends on domain & storage| Core
    Adapters -->|implements PlatformServices| Core
```

- **Allowed Dependency Direction:** `android/` and `crates/unscreen-app` depend downward on `crates/unscreen-core`. `crates/unscreen-core` has zero upward or sibling dependencies on `unscreen-app`, Dioxus, Tokio, or Android JNI.
- **Canonical Domain Authority:** `unscreen-core` owns `InstalledApp`, `AppPolicy`, `LauncherConfig`, `sort_installed_apps`, `JsonStore`, `LauncherNavEvent`, and `PlatformServices`. Adapters translate OS data without duplicating filtering, sorting, or policy rules.
- **Subsystem Coordinator Authority:** `SessionCoordinator` (`crates/unscreen-app/src/coordinator.rs`) owns `ViewRoute`, `installed_apps`, `launcher_config`, `friction_dialog_open`, and `occasional_drawer_open`, keeping UI components purely presentational.

---

## 3. Process & Lifecycle View

- **Single Resident Launcher Activity:** `com.unscreen.MainActivity` extends `WryActivity` with `android:launchMode="singleTask"` and `CATEGORY_HOME` + `CATEGORY_DEFAULT` intent filters. Pressing Android Home invokes `onNewIntent()`, updating the intent and calling `nativeOnHomePressed()` without recreating the Activity or WebView. `processCreated` in `onCreate()` remains solely as a defensive restart fallback if Android destroys and recreates `MainActivity` inside a live process.
- **In-App Back Interception:** `MainActivity.onBackPressed()` does not call `moveTaskToBack(true)`; it forwards directly to `nativeOnBackPressed()` so `SessionCoordinator::on_back_pressed()` pops dialogs, completion views, sub-routes, or the `Occasional` drawer while treating root `Home` as a no-op.
- **Synchronized Foreground & Event Queue:** `Java_com_unscreen_MainActivity_nativeSetForeground` and `push_nav_event` synchronize `IS_FOREGROUND` with `NAV_EVENTS` under `NAV_EVENTS.lock()`, recovering poisoned mutexes via `.unwrap_or_else(|e| e.into_inner())`, capping `VecDeque<LauncherNavEvent>` at 64 entries (dropping oldest on `push_back` overflow; `requeue_nav_event` drops the incoming stale front `event` as a no-op if `NAV_EVENTS.len() >= 64` so newer lifecycle edges at the back are preserved), releasing the mutex guard before signaling `tokio::sync::Notify` (`nav_notify()`), and waking `nav_notify()` only while `IS_FOREGROUND` is `true`. `nativeSetForeground` enqueues `Resume` or `Pause` only when `prev != is_fg`.
- **Per-Entry JNI Fault Isolation:** `AndroidPlatformServices::list_installed_apps` queries `PackageManager.queryIntentActivities` (`ACTION_MAIN` + `CATEGORY_LAUNCHER`), wraps each `ResolveInfo` entry in `local_env.with_local_frame(16, ...)`, skips malformed or null entries individually, converts `CharSequence.toString()` (falling back to `package_name` when null or empty), and passes the unsorted vector to `unscreen-core::sort_installed_apps`.
- **Foreground Wakeup Loop (`App()`):** A background `use_future` task sleeps 500ms or awaits `nav_notify().notified()` while foregrounded, then calls `reconcile_nav_wakeup(&mut coordinator, now_secs)`.

---

## 4. Data & Persistence View

- **Policy Storage (`launcher_config.json`):** `JsonStore` persists `LauncherConfig { policies: BTreeMap<String, AppPolicy> }` via temporary file creation, `file.sync_all()`, and `fs::rename()` inside the app-private data directory.
- **Sparse Representation & Legacy Migration:** `LauncherConfig::set_policy` removes a package entry when set to `AppPolicy::Normal`, keeping the JSON map limited to `Work`, `Occasional`, and `Distracting`. Deserialization maps legacy `"Pinned"` strings to `AppPolicy::Work` via `#[serde(alias = "Pinned")]`.
- **Safe Boot Fallback:** `load_launcher_config()` returns `Ok(LauncherConfig::default())` when `launcher_config.json` is absent or whitespace-only; `SessionCoordinator::new` and `restore_on_launch` fall back to `LauncherConfig::default()` if reading fails.

---

## 5. Native Architecture Rules (`A1`–`A5`)

### A1. Pure Synchronous Domain Core & Port Seam

`crates/unscreen-core` must remain pure synchronous Rust with zero Android/JNI, Dioxus, or async-runtime dependencies. All installed-app enumeration, app launching, and navigation event polling must pass through `PlatformServices`.

- Example: Inspecting `crates/unscreen-core/Cargo.toml` shows only `serde`, `serde_json`, and `thiserror` in `[dependencies]`, and `unscreen-app` queries/launches apps solely through `PlatformServices::list_installed_apps`, `launch_app`, `poll_nav_event`, and `requeue_nav_event`.

### A2. Single Source of App Filtering & Sorting

Platform adapters (`AndroidPlatformServices`, `DesktopPlatformServices`) must not filter out `com.unscreen` or sort `InstalledApp` vectors. `unscreen_core::sort_installed_apps` must be the sole filter and canonical sorter.

- Example: Given unsorted platform results including `"com.unscreen"`, `"YouTube"`, and `"alpha"`, `AndroidPlatformServices::list_installed_apps` returns raw entries while `SessionCoordinator::query_sorted_installed_apps` applies `sort_installed_apps`, yielding `["alpha", "YouTube"]`.

### A3. Resident Launcher Lifecycle & Mutex-Safe JNI Dispatch

`MainActivity` must handle Home (`onNewIntent`) and Back (`onBackPressed`) via JNI without calling `moveTaskToBack(true)`, and must forward `onResume`/`onPause` to both `nativeSetForeground` and `WebView`. All JNI navigation callbacks, `poll_nav_event`, and `requeue_nav_event` must recover poisoned mutexes without panicking, enforce the 64-entry `NAV_EVENTS` cap with drop-oldest overflow semantics (dropping the oldest front entry on `push_back` overflow and dropping the incoming stale front `event` as a no-op when `NAV_EVENTS.len() >= 64` in `requeue_nav_event`), drop the mutex lock before notifying, and wake `nav_notify()` only when `IS_FOREGROUND` is `true`.

- Example: When Android delivers `onPause` followed by `onNewIntent`, `nativeSetForeground(false)` clears `IS_FOREGROUND` without waking `nav_notify()`, and `NAV_EVENTS` never exceeds 64 entries under bursty input or mid-drain `requeue_nav_event` while preserving the newest `Pause` / `Resume` events at the back.

### A4. Air-Gapped Package Visibility

`AndroidManifest.xml` must declare `<queries>` matching `android.intent.action.MAIN` and `android.intent.category.LAUNCHER` as a direct child of `<manifest>`, must declare `android.intent.action.MAIN`, `android.intent.category.LAUNCHER`, `android.intent.category.HOME`, and `android.intent.category.DEFAULT` inside `MainActivity`'s `<intent-filter>`, and must not declare `INTERNET`, `ACCESS_NETWORK_STATE`, `ACCESS_WIFI_STATE`, or `QUERY_ALL_PACKAGES`.

- Example: Inspecting `android/app/src/main/AndroidManifest.xml` fails if any network permission or `QUERY_ALL_PACKAGES` is present, if `<queries>` is missing from `<manifest>`, or if `CATEGORY_HOME` / `CATEGORY_DEFAULT` is missing from `MainActivity`'s `<intent-filter>`.

### A5. Post-Tick Wakeup Ordering

`reconcile_nav_wakeup` must drain queued `LauncherNavEvent` items while foregrounded, execute at most one coalesced `tick(now_secs)` (when `is_foreground() && should_tick(now_secs)`), and only then call `refresh_installed_apps_if_changed` when one or more `LauncherNavEvent::Resume` events were drained.

- Example: Given an expired active session and two queued `LauncherNavEvent::Resume` events, `reconcile_nav_wakeup` transitions to `completed_session().is_some()` via `tick(now_secs)` before invoking `list_installed_apps()` once.

---

## 6. Boundary Types, Lifecycle Reconciliation & Operation Contracts

### Core Types, Storage & Mock Signatures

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

### Lifecycle & State Reconciliation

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

### Accessor & Navigation Contracts

- `pub fn current_route(&self) -> ViewRoute`
- `pub fn installed_apps(&self) -> &[InstalledApp]`
- `pub fn app_policy(&self, package_name: &str) -> AppPolicy`
- `pub fn launcher_config(&self) -> &LauncherConfig`
- `pub fn friction_dialog_open(&self) -> bool`
- `pub fn set_friction_dialog_open(&mut self, open: bool)`
- `pub fn occasional_drawer_open(&self) -> bool`
- `pub fn set_occasional_drawer_open(&mut self, open: bool)`
- `pub fn poll_nav_event(&self) -> Option<LauncherNavEvent>`: must delegate to `PlatformServices::poll_nav_event()`, which atomically returns `None` when `!is_foreground()` and pops FIFO otherwise.
- `pub fn requeue_nav_event(&self, event: LauncherNavEvent)`: must delegate to `PlatformServices::requeue_nav_event(event)` (`push_front` when `NAV_EVENTS.len() < 64`, or drop the stale incoming `event` as a no-op when `NAV_EVENTS.len() >= 64` so queue length never exceeds 64 and newer back entries are preserved).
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

### Operation Contracts (`OC-L1`–`OC-L4`, `OC-L6`–`OC-L9`)

#### OC-L1: `SessionCoordinator::query_sorted_installed_apps(&self) -> Result<SortedInstalledApps, CoordinatorError>` & `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)`
- `query_sorted_installed_apps(&self)` must call `self.platform.list_installed_apps()` without mutating `self`, returning `Ok(SortedInstalledApps(unscreen_core::sort_installed_apps(raw_apps)))` (or `Err(CoordinatorError::Platform(e))`, preserving previous `self.installed_apps`).
- `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)` must update `self.installed_apps` from the validated `SortedInstalledApps` newtype.
- Example: Given unsorted platform apps including `"com.unscreen"`, calling `query_sorted_installed_apps()` followed by `apply_sorted_installed_apps()` stores an alphabetically sorted slice with `"com.unscreen"` omitted; a platform failure leaves `installed_apps()` unchanged.

#### OC-L2: `SessionCoordinator::visible_apps(&self) -> VisibleApps`
- When `self.active_session.is_none()`, must return `VisibleApps::default()` (empty `work_apps`, `occasional_apps`, and `all_apps`).
- When `self.active_session.is_some()`, must partition `self.installed_apps` into `VisibleApps { work_apps, occasional_apps, all_apps }`, preserving `self.installed_apps` alphabetical order, and must exclude every app whose policy is `AppPolicy::Distracting` from `work_apps`, `occasional_apps`, and `all_apps`.
- During an active focus session, must place `AppPolicy::Work` apps into `work_apps` and `all_apps`, `AppPolicy::Occasional` apps into `occasional_apps` and `all_apps`, and `AppPolicy::Normal` apps into `all_apps`.
- Example: Given installed apps `Camera (Work)`, `Maps (Occasional)`, `Notes (Normal)`, and `YouTube (Distracting)`: calling `visible_apps()` while idle returns empty `work_apps`, `occasional_apps`, and `all_apps`; calling `visible_apps()` during an active focus session returns `work_apps = [Camera]`, `occasional_apps = [Maps]`, and `all_apps = [Camera, Maps, Notes]`.

#### OC-L3: `SessionCoordinator::set_app_policy(&mut self, package_name: &str, policy: AppPolicy) -> Result<(), CoordinatorError>`
- Must return `Err(CoordinatorError::InvalidPackageName)` when `package_name.trim().is_empty()`.
- Must return `Err(CoordinatorError::BlockedDuringFocus)` without modifying `self.launcher_config` when `self.active_session.is_some()`.
- Otherwise must stage a cloned `LauncherConfig` updated via `set_policy(package_name, policy)` (removing the key if `policy == AppPolicy::Normal`), persist it atomically via `self.store.save_launcher_config(&updated)?`, and commit `self.launcher_config = updated` only after persistence succeeds (leaving `self.launcher_config` unchanged if `save_launcher_config` returns `Err(StorageError)`).
- Example: Calling `set_app_policy("com.example.maps", AppPolicy::Occasional)` while idle persists `"Occasional"` to `launcher_config.json` and updates `launcher_config()`; if `save_launcher_config` fails with `StorageError`, `set_app_policy` returns `Err(CoordinatorError::Storage(_))` and `launcher_config()` remains unchanged; calling it while a session is active returns `Err(CoordinatorError::BlockedDuringFocus)` and leaves the stored file untouched.

#### OC-L4: `SessionCoordinator::request_app_launch(&mut self, app: InstalledApp) -> Result<(), CoordinatorError>`
- Must evaluate preconditions in strict precedence order:
  1. If `self.active_session.is_none()`: must return `Err(CoordinatorError::NoActiveSession)` without invoking `self.platform.launch_app`, regardless of `app`'s policy.
  2. Look up `policy = self.launcher_config.policy_for(&app.package_name)`. If `policy == AppPolicy::Distracting`: must return `Err(CoordinatorError::BlockedDuringFocus)` without invoking `self.platform.launch_app`.
  3. Otherwise (`Work`, `Occasional`, or `Normal` during an active focus session): must call `self.platform.launch_app(&app.package_name, &app.activity_name)?`, set `self.current_route = ViewRoute::Home`, set `self.occasional_drawer_open = false`, and return `Ok(())`.
- Example: Calling `request_app_launch` for `Camera (Work)` or `YouTube (Distracting)` while idle returns `Err(CoordinatorError::NoActiveSession)`; calling it during an active session for `YouTube (Distracting)` returns `Err(CoordinatorError::BlockedDuringFocus)`; calling it during an active session for `Maps (Occasional)` while `occasional_drawer_open() == true` launches `Maps`, sets `current_route()` to `ViewRoute::Home`, and sets `occasional_drawer_open()` to `false`.

#### OC-L6: `SessionCoordinator::on_home_pressed(&mut self)`
- Must set `self.friction_dialog_open = false`, `self.occasional_drawer_open = false`, and `self.current_route = ViewRoute::Home` (`App()` preserves `CompletionView` if `completed_session().is_some()`, and renders `ActiveSessionView` if `active_session().is_some()`).
- Example: Given `current_route() == ViewRoute::AllApps` and `occasional_drawer_open() == true`, invoking `on_home_pressed()` sets `current_route()` to `ViewRoute::Home` and `occasional_drawer_open()` to `false`.

#### OC-L7: `SessionCoordinator::on_back_pressed(&mut self)`
- Must evaluate in strict priority order:
  1. If `self.friction_dialog_open`: set `self.friction_dialog_open = false` and return.
  2. Else if `self.completed_session.is_some()`: call `dismiss_completion()` and return.
  3. Else if `self.current_route` is `AllApps`, `ManageApps`, or `History`: set `self.current_route = ViewRoute::Home` and return.
  4. Else (`self.current_route == ViewRoute::Home`): set `self.occasional_drawer_open = false` (no-op if already `false`).
- Example: Given `current_route() == ViewRoute::Home`, `friction_dialog_open() == false`, and `occasional_drawer_open() == true`, invoking `on_back_pressed()` sets `occasional_drawer_open()` to `false` while keeping `current_route() == ViewRoute::Home`.

#### OC-L8: `SessionCoordinator::on_pause_lifecycle(&mut self)`
- Must set `self.occasional_drawer_open = false` so an expanded `Occasional` drawer never remains open across `onPause` / task switches.
- Example: Given `occasional_drawer_open() == true`, invoking `on_pause_lifecycle()` sets `occasional_drawer_open()` to `false`.

#### OC-L9: `LauncherNavEvent::Resume` Dispatch (`reconcile_nav_wakeup`)
- On draining one or more `LauncherNavEvent::Resume` events while foregrounded, `reconcile_nav_wakeup` must first execute a single post-drain `tick(now_secs)` (when `is_foreground() && should_tick(now_secs)` is `true`) so any background-expired session transitions cleanly to `CompletionView`, and then perform a coalesced app-list refresh (`OC-L1`) updating `installed_apps` only if the sorted list changed.
- Example: Given an active session whose target end time elapsed in the background and two queued `LauncherNavEvent::Resume` events, `reconcile_nav_wakeup` drains both events, transitions the session to `completed_session().is_some()` via one `tick(now_secs)`, and queries installed apps once.

---

## 7. Use-Case (+1) Cross-View Trace

**Scenario:** Start a 30-minute focus session, open `Occasional` drawer, launch `Maps`, and press Android Home.

1. **Session Start (`PresetPickerView` -> `SessionCoordinator` -> `JsonStore`):** User taps `30m`. `SessionCoordinator::start_session` schedules the completion alarm via `PlatformServices`, saves `active_session.json` atomically via `JsonStore`, resets navigation state (`occasional_drawer_open = false`), and `App()` renders `ActiveSessionView` with `visible_apps()` (`Work` expanded, `Occasional (1)` collapsed).
2. **Drawer Expansion & App Launch (`ActiveSessionView` -> `SessionCoordinator` -> `AndroidPlatformServices`):** User taps `Occasional (1)` (`set_occasional_drawer_open(true)`), then taps `Maps`. `request_app_launch` checks `active_session().is_some()` and `policy == AppPolicy::Occasional`, calls `AndroidPlatformServices::launch_app("com.example.maps", ...)`, resets `current_route = ViewRoute::Home`, and sets `occasional_drawer_open = false`.
3. **Return via Home (`MainActivity.kt` -> JNI -> `reconcile_nav_wakeup`):** Android invokes `MainActivity.onPause()` (`nativeSetForeground(false)`), then user presses Home: `MainActivity.onResume()` (`nativeSetForeground(true)` -> `LauncherNavEvent::Resume`) and `MainActivity.onNewIntent()` (`nativeOnHomePressed()` -> `LauncherNavEvent::Home`). `reconcile_nav_wakeup` drains `Resume` and `Home`, executes `tick(now_secs)` before refreshing installed apps, and `App()` renders `ActiveSessionView` with the live countdown and collapsed `Occasional` drawer.
