---
type: "Architecture"
title: "Unscreen Minimalist Launcher Architecture"
description: "Living subsystem architecture, Larman logical/process/data views, native architecture rules (A1-A6), and coordinator operation contracts (OC-L1..OC-L4, OC-L6..OC-L12) for the session-gated text-only Android Home launcher with 60s foreground unlock wait and 1-session auto-relock."
status: "accepted"
date: "2026-12-22"
tags: [architecture, rust, dioxus, android, launcher, hexagonal]
generated: { by: "agent/thinker", at: "2026-12-22T04:00:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-22T04:11:00+08:00" }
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
| **Asymmetric Distracting Unlock & Auto-Relock** | Leaving `Distracting` requires a 60s foreground-only wait with normal screen timeout; 1-session unlocks persist while idle and auto-relock fail-closed on session termination (`L4`, `L6`, `L7`, `L8`, `L10`, `L12`, `L13`). | Pure core `UnlockWait` value object reuses `math::calculate_remaining_secs` (zero `FLAG_KEEP_SCREEN_ON` JNI flags); `LauncherConfig::temporary_unlocks` defaults empty and prunes orphans on load; `SessionCoordinator` blocks direct `Distracting` exit and persists cleared unlocks before termination side effects. |

---

## 2. Logical View & Dependency Boundaries

```mermaid
flowchart LR
    Shell["Android Shell (android/: MainActivity.kt, AndroidManifest.xml)"]
    App["Application and UI (unscreen-app: App(), views, SessionCoordinator)"]
    Adapters["Platform Adapters (AndroidPlatformServices, DesktopPlatformServices)"]
    Core["Domain Core and Ports (unscreen-core: models, JsonStore, PlatformServices, MockPlatformServices)"]

    Shell -->|JNI lifecycle & Home/Back hooks| Adapters
    App -->|orchestrates & queries| Adapters
    App -->|depends on domain & storage| Core
    Adapters -->|implements PlatformServices| Core
```

- **Allowed Dependency Direction:** `android/` and `crates/unscreen-app` depend downward on `crates/unscreen-core`. `crates/unscreen-core` has zero upward or sibling dependencies on `unscreen-app`, Dioxus, Tokio, or Android JNI.
- **Canonical Domain Authority:** `unscreen-core` owns `InstalledApp`, `AppPolicy`, `LauncherConfig` (including `temporary_unlocks` and `normalize()`), `UNLOCK_WAIT_SECS`, `UnlockResolution`, `UnlockWait`, `sort_installed_apps`, `JsonStore`, `LauncherNavEvent`, and `PlatformServices`. Adapters translate OS data without duplicating filtering, sorting, or policy rules.
- **Subsystem Coordinator Authority:** `SessionCoordinator` (`crates/unscreen-app/src/coordinator.rs`) owns `ViewRoute`, `installed_apps`, `launcher_config`, `friction_dialog_open`, `occasional_drawer_open`, and `active_unlock_wait: Option<UnlockWait>`, enforcing `UnlockWaitRequired`, `UnlockWaitNotAllowed`, and `UnlockWaitNotReady`. `UnlockWaitDialog` (`crates/unscreen-app/src/components/unlock_wait_dialog.rs`) and `ManageAppsView` remain purely presentational.

### Abstraction-to-Evidence Mapping

| Abstraction | Governing Requirement / Standard | Existing Types (code citation) | Decision | Brief Reason |
| :--- | :--- | :--- | :--- | :--- |
| `LauncherConfig` | `L4`, `L8`, `L13` ([launcher.md](../requirements/launcher.md), verified) | `crates/unscreen-core/src/models.rs:245` (`LauncherConfig`) | `extend` | Add backward-compatible `temporary_unlocks: BTreeSet<String>` and `normalize()` without altering existing `policies` JSON shape. |
| `UnlockWait` & `UnlockResolution` | `L12` ([launcher.md](../requirements/launcher.md), verified); monotonic clamping (`crates/unscreen-core/src/math.rs:13`, verified) | `none found` (checked `crates/unscreen-core/src/models.rs` and `crates/unscreen-app/src/coordinator.rs`) | `introduce` | Pure synchronous countdown value object reusing `math::calculate_remaining_secs` for deterministic host unit tests. |
| `SessionCoordinator` | `L4`, `L6`, `L7`, `L9`, `L10`, `L12`, `L13` ([launcher.md](../requirements/launcher.md), verified) | `crates/unscreen-app/src/coordinator.rs:59` (`SessionCoordinator`) | `extend` | Centralize `Distracting`-exit guard, `UnlockWait` lifecycle/cancellation, and fail-closed auto-relock ordering at one boundary. |
| `UnlockWaitDialog` | `L2`, `L12` ([launcher.md](../requirements/launcher.md), verified) | `none found` (checked `crates/unscreen-app/src/components/`; mirrors `FrictionDialog` at `crates/unscreen-app/src/components/friction_dialog.rs:7`) | `introduce` | Pure presentational OLED modal matching `FrictionDialog` styling with zero JNI or `FLAG_KEEP_SCREEN_ON` coupling. |

---

## 3. Process & Lifecycle View

- **Single Resident Launcher Activity:** `com.unscreen.MainActivity` extends `WryActivity` with `android:launchMode="singleTask"` and `CATEGORY_HOME` + `CATEGORY_DEFAULT` intent filters. Pressing Android Home invokes `onNewIntent()`, updating the intent and calling `nativeOnHomePressed()` without recreating the Activity or WebView. `processCreated` in `onCreate()` remains solely as a defensive restart fallback if Android destroys and recreates `MainActivity` inside a live process.
- **In-App Back Interception:** `MainActivity.onBackPressed()` does not call `moveTaskToBack(true)`; it forwards directly to `nativeOnBackPressed()` so `SessionCoordinator::on_back_pressed()` pops dialogs, completion views, sub-routes, or the `Occasional` drawer while treating root `Home` as a no-op.
- **Synchronized Foreground & Event Queue:** `Java_com_unscreen_MainActivity_nativeSetForeground` and `push_nav_event` synchronize `IS_FOREGROUND` with `NAV_EVENTS` under `NAV_EVENTS.lock()`, recovering poisoned mutexes via `.unwrap_or_else(|e| e.into_inner())`, capping `VecDeque<LauncherNavEvent>` at 64 entries (dropping oldest on `push_back` overflow; `requeue_nav_event` drops the incoming stale front `event` as a no-op if `NAV_EVENTS.len() >= 64` so newer lifecycle edges at the back are preserved), releasing the mutex guard before signaling `tokio::sync::Notify` (`nav_notify()`), and waking `nav_notify()` only while `IS_FOREGROUND` is `true`. `nativeSetForeground` enqueues `Resume` or `Pause` only when `prev != is_fg`.
- **Per-Entry JNI Fault Isolation:** `AndroidPlatformServices::list_installed_apps` queries `PackageManager.queryIntentActivities` (`ACTION_MAIN` + `CATEGORY_LAUNCHER`), wraps each `ResolveInfo` entry in `local_env.with_local_frame(16, ...)`, skips malformed or null entries individually, converts `CharSequence.toString()` (falling back to `package_name` when null or empty), and passes the unsorted vector to `unscreen-core::sort_installed_apps`.
- **Foreground Wakeup Loop (`App()`):** A background `use_future` task sleeps 500ms or awaits `nav_notify().notified()` while foregrounded, then calls `reconcile_nav_wakeup(&mut coordinator, now_secs)`, driving both active-session ticks and idle `UnlockWait` countdown ticks (mutating state only when remaining seconds change).
- **Defense-in-Depth Foreground-Only `UnlockWait` Cancellation:** During `drain_nav_events` (before `tick(now_secs)` runs), both `LauncherNavEvent::Pause` and `LauncherNavEvent::Resume` clear `active_unlock_wait = None` when one is active, ensuring an `UnlockWait` cannot survive a background roundtrip even under a 64-entry `NAV_EVENTS` overflow. `MainActivity.kt` must not set `FLAG_KEEP_SCREEN_ON` for `UnlockWait`, preserving normal Android screen timeout.

---

## 4. Data & Persistence View

- **Policy & Temporary-Unlock Storage (`launcher_config.json`):** `JsonStore` persists `LauncherConfig { policies: BTreeMap<String, AppPolicy>, temporary_unlocks: BTreeSet<String> }` (`#[serde(default, skip_serializing_if = "BTreeSet::is_empty")]`) via temporary file creation, `file.sync_all()`, and `fs::rename()` inside the app-private data directory. Legacy files omitting `temporary_unlocks` deserialize cleanly with an empty set.
- **Sparse Representation, Normalization & Legacy Migration:** `LauncherConfig::set_policy` removes a package entry when set to `AppPolicy::Normal` and removes any `temporary_unlocks` entry whenever the policy is not `AppPolicy::Distracting`, preserving the invariant `temporary_unlocks ⊆ { pkg | policies.get(pkg) == Some(&AppPolicy::Distracting) }` across `set_policy`, `grant_temporary_unlock`, and `normalize`. Deserialization maps legacy `"Pinned"` strings to `AppPolicy::Work` via `#[serde(alias = "Pinned")]`. `JsonStore::load_launcher_config()` calls `config.normalize()` so orphaned `temporary_unlocks` entries for non-`Distracting` packages are pruned on load.
- **Safe Boot Fallback & Zero-Write Guard:** `load_launcher_config()` returns `Ok(LauncherConfig::default())` when `launcher_config.json` is absent or whitespace-only; `SessionCoordinator::new` and `restore_on_launch` fall back to `LauncherConfig::default()` if reading fails. On session termination, `SessionCoordinator` skips writing `launcher_config.json` when `temporary_unlocks` is empty, avoiding unnecessary disk writes and preventing an unreadable config file from being overwritten with defaults.

---

## 5. Native Architecture Rules (`A1`–`A6`)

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

`reconcile_nav_wakeup` must drain queued `LauncherNavEvent` items (`Pause`, `Resume`, `Home`, `Back` — cancelling any active `UnlockWait`) while foregrounded, execute at most one coalesced `tick(now_secs)` (when `is_foreground() && should_tick(now_secs)`), and only then call `refresh_installed_apps_if_changed` when one or more `LauncherNavEvent::Resume` events were drained.

- Example: Given an expired active session and two queued `LauncherNavEvent::Resume` events, `reconcile_nav_wakeup` drains both events, transitions to `completed_session().is_some()` via `tick(now_secs)` before invoking `list_installed_apps()` once.

### A6. Pure Core Unlock Wait, Guarded Distracting Exit & Fail-Closed Auto-Relock

`UnlockWait` countdown logic must live in `unscreen-core` reusing `math::calculate_remaining_secs`, and `MainActivity.kt` must not set `FLAG_KEEP_SCREEN_ON` for `UnlockWait`. `JsonStore::load_launcher_config` must call `LauncherConfig::normalize()` to prune orphaned `temporary_unlocks` whose policy is not `Distracting`. `SessionCoordinator::set_app_policy` must reject any transition away from `AppPolicy::Distracting` with `Err(CoordinatorError::UnlockWaitRequired)` so `UnlockWait` cannot be bypassed outside `confirm_unlock_wait`. On session termination (`tick` completion, `restore_on_launch` `CompletedJustNow`, and `abandon`), when `launcher_config.has_temporary_unlocks()` is `true`, `SessionCoordinator` must atomically persist cleared `temporary_unlocks` **before** mutating `active_session`, cancelling completion/wake-up alarms, firing completion sensory cues, appending `SessionLog` to history, or clearing `active_session.json`; when `false`, it must skip writing `launcher_config.json`.

- Example: Calling `set_app_policy("com.example.youtube", AppPolicy::Normal)` while `"YouTube"` is `Distracting` returns `Err(CoordinatorError::UnlockWaitRequired)` without touching `launcher_config.json`; if saving cleared `temporary_unlocks` fails during session completion or abandonment, the coordinator returns `Err(CoordinatorError::Storage(_))` and leaves `active_session`, `active_session.json`, `session_history.json`, alarm state, and `temporary_unlocks` unchanged.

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

pub const UNLOCK_WAIT_SECS: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockResolution {
    TemporaryOneSession,
    PermanentNormal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockWait {
    pub app: InstalledApp,
    pub started_at_epoch_secs: u64,
    pub target_end_epoch_secs: u64,
    pub last_known_remaining_secs: u32,
}

impl UnlockWait {
    pub fn start(app: InstalledApp, now_secs: u64) -> Self;
    pub fn evaluate_tick(&mut self, current_epoch_secs: u64) -> u32; // uses math::calculate_remaining_secs
    pub fn remaining_secs(&self) -> u32;
    pub fn is_ready(&self) -> bool; // last_known_remaining_secs == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub policies: BTreeMap<String, AppPolicy>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub temporary_unlocks: BTreeSet<String>,
}

impl LauncherConfig {
    pub fn policy_for(&self, package_name: &str) -> AppPolicy;
    pub fn is_temporarily_unlocked(&self, package_name: &str) -> bool;
    pub fn has_temporary_unlocks(&self) -> bool;
    pub fn set_policy(&mut self, package_name: &str, policy: AppPolicy); // removes policy if Normal; clears unlock if != Distracting
    pub fn grant_temporary_unlock(&mut self, package_name: &str) -> bool; // inserts only if policy == Distracting
    pub fn revoke_temporary_unlock(&mut self, package_name: &str) -> bool;
    pub fn clear_temporary_unlocks(&mut self);
    pub fn normalize(&mut self); // prunes temporary_unlocks where policy != Distracting
}

pub fn sort_installed_apps(apps: Vec<InstalledApp>) -> Vec<InstalledApp>;

// crates/unscreen-core/src/storage.rs
impl JsonStore {
    pub const LAUNCHER_CONFIG_FILE: &'static str = "launcher_config.json";
    pub fn save_launcher_config(&self, config: &LauncherConfig) -> Result<(), StorageError>;
    pub fn load_launcher_config(&self) -> Result<LauncherConfig, StorageError>; // Ok(default) if missing/whitespace; calls normalize()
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
//   BlockedDuringFocus, InvalidPackageName, NoActiveSession,
//   UnlockWaitRequired, UnlockWaitNotAllowed, UnlockWaitNotReady

// crates/unscreen-app/src/components/unlock_wait_dialog.rs
// UnlockWaitDialog props:
//   app_label: String, remaining_secs: u32, error_message: Option<String>,
//   on_cancel: EventHandler<()>, on_unlock_one_session: EventHandler<()>, on_mark_normal: EventHandler<()>
```

### Lifecycle & State Reconciliation

1. **`SessionCoordinator::new(store, platform)`**: Must load `self.launcher_config = self.store.load_launcher_config().unwrap_or_default()` and initialize `current_route = ViewRoute::Home`, `friction_dialog_open = false`, `occasional_drawer_open = false`, `active_unlock_wait = None`, and `installed_apps = Vec::new()`.
2. **`SessionCoordinator::restore_on_launch(&mut self, now_secs: u64)`**: Must reload `self.launcher_config = self.store.load_launcher_config().unwrap_or_default()` **before** `self.store.load_active()?` (avoiding the early-return on `Idle`). On `Resumed` or `CompletedJustNow`, must reset `current_route = ViewRoute::Home`, `friction_dialog_open = false`, `occasional_drawer_open = false`, and `active_unlock_wait = None` (running `OC-L12` before mutating state on `CompletedJustNow`).
3. **Session Transitions (`start_session`, `tick` -> `Completed`, `abandon`, `dismiss_completion`)**: Must reset `self.current_route = ViewRoute::Home`, `self.friction_dialog_open = false`, `self.occasional_drawer_open = false`, and `self.active_unlock_wait = None`.
4. **Top-Level Render Priority (`App()` in `lib.rs`)**:
   - If `completed_session().is_some()` -> must render `CompletionView`.
   - Else match `current_route()`:
     - `ViewRoute::Home` -> must render `ActiveSessionView` (receiving `work_apps`, `occasional_apps`, `show_occasional`, and `show_friction_dialog`) when `active_session().is_some()`, else `PresetPickerView` (displaying only focus presets, `Manage Apps`, and `View History`).
     - `ViewRoute::AllApps` -> must render `AllAppsView` only when `active_session().is_some()`; when `active_session().is_none()`, must render `PresetPickerView`.
     - `ViewRoute::ManageApps` -> must render `ManageAppsView` passing `(InstalledApp, AppPolicy, bool)` entries (where `bool` is `is_temporarily_unlocked`) plus `active_unlock_wait: Option<UnlockWait>`, rendering `UnlockWaitDialog` when `Some`. Row taps dispatch `set_app_policy(..., next_app_policy)` for non-`Distracting`, `revoke_temporary_unlock` for temporarily unlocked `Distracting`, and `begin_unlock_wait` for locked `Distracting`.
     - `ViewRoute::History` -> must render `HistoryView`.

### Accessor & Navigation Contracts

- `pub fn current_route(&self) -> ViewRoute`
- `pub fn installed_apps(&self) -> &[InstalledApp]`
- `pub fn app_policy(&self, package_name: &str) -> AppPolicy`
- `pub fn is_temporarily_unlocked(&self, package_name: &str) -> bool`
- `pub fn active_unlock_wait(&self) -> Option<&UnlockWait>`
- `pub fn launcher_config(&self) -> &LauncherConfig`
- `pub fn friction_dialog_open(&self) -> bool`
- `pub fn set_friction_dialog_open(&mut self, open: bool)`
- `pub fn occasional_drawer_open(&self) -> bool`
- `pub fn set_occasional_drawer_open(&mut self, open: bool)`
- `pub fn poll_nav_event(&self) -> Option<LauncherNavEvent>`: must delegate to `PlatformServices::poll_nav_event()`, which atomically returns `None` when `!is_foreground()` and pops FIFO otherwise.
- `pub fn requeue_nav_event(&self, event: LauncherNavEvent)`: must delegate to `PlatformServices::requeue_nav_event(event)` (`push_front` when `NAV_EVENTS.len() < 64`, or drop the stale incoming `event` as a no-op when `NAV_EVENTS.len() >= 64` so queue length never exceeds 64 and newer back entries are preserved).
- `pub fn should_apply_nav_event(&self, event: LauncherNavEvent) -> bool`:
  - `Home`: must return `true` when `current_route != ViewRoute::Home || friction_dialog_open || occasional_drawer_open || active_unlock_wait.is_some()`.
  - `Back`: must return `true` when `active_unlock_wait.is_some() || friction_dialog_open || completed_session.is_some() || current_route != ViewRoute::Home || occasional_drawer_open`.
  - `Pause`: must return `true` when `occasional_drawer_open || active_unlock_wait.is_some()`.
  - `Resume`: must return `true` when `active_unlock_wait.is_some()` (clearing `active_unlock_wait = None` before `tick(now_secs)` runs); otherwise `false` (preserving zero-write behavior).
- `pub fn should_tick(&self, now_secs: u64) -> bool`: must return `true` when `is_foreground()` and either an active session would change/complete or an active `UnlockWait` would decrement `last_known_remaining_secs`.
- `pub fn navigate_to(&mut self, route: ViewRoute) -> Result<(), CoordinatorError>`:
  - Must return `Err(CoordinatorError::BlockedDuringFocus)` if `route == ViewRoute::ManageApps && self.active_session.is_some()`.
  - Must return `Err(CoordinatorError::NoActiveSession)` if `route == ViewRoute::AllApps && self.active_session.is_none()`.
  - Must set `self.occasional_drawer_open = false` whenever `route != ViewRoute::Home`.
  - Must set `self.active_unlock_wait = None` whenever `route != ViewRoute::ManageApps`.

### Operation Contracts (`OC-L1`–`OC-L4`, `OC-L6`–`OC-L12`)

#### OC-L1: `SessionCoordinator::query_sorted_installed_apps(&self) -> Result<SortedInstalledApps, CoordinatorError>` & `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)`
- `query_sorted_installed_apps(&self)` must call `self.platform.list_installed_apps()` without mutating `self`, returning `Ok(SortedInstalledApps(unscreen_core::sort_installed_apps(raw_apps)))` (or `Err(CoordinatorError::Platform(e))`, preserving previous `self.installed_apps`).
- `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)` must update `self.installed_apps` from the validated `SortedInstalledApps` newtype.
- Example: Given unsorted platform apps including `"com.unscreen"`, calling `query_sorted_installed_apps()` followed by `apply_sorted_installed_apps()` stores an alphabetically sorted slice with `"com.unscreen"` omitted; a platform failure leaves `installed_apps()` unchanged.

#### OC-L2: `SessionCoordinator::visible_apps(&self) -> VisibleApps`
- When `self.active_session.is_none()`, must return `VisibleApps::default()` (empty `work_apps`, `occasional_apps`, and `all_apps`).
- When `self.active_session.is_some()`, must partition `self.installed_apps` into `VisibleApps { work_apps, occasional_apps, all_apps }`, preserving alphabetical order, placing `Work` into `work_apps` and `all_apps`, `Occasional` into `occasional_apps` and `all_apps`, `Normal` into `all_apps`, and `Distracting` into `all_apps` **only** when `self.launcher_config.is_temporarily_unlocked(&app.package_name)` is `true` (never into `work_apps` or `occasional_apps`). Locked `Distracting` apps must be excluded from all three lists.
- Example: Given `Camera (Work)`, `Maps (Occasional)`, `Notes (Normal)`, `Reddit (Distracting + Temporary Unlock)`, and `YouTube (Distracting locked)`: while idle `visible_apps()` is empty; during active focus `work_apps = [Camera]`, `occasional_apps = [Maps]`, and `all_apps = [Camera, Maps, Notes, Reddit]`.

#### OC-L3: `SessionCoordinator::set_app_policy(&mut self, package_name: &str, policy: AppPolicy) -> Result<(), CoordinatorError>`
- Must evaluate preconditions in strict precedence order:
  1. `package_name.trim().is_empty()` -> must return `Err(CoordinatorError::InvalidPackageName)`.
  2. `self.active_session.is_some()` -> must return `Err(CoordinatorError::BlockedDuringFocus)` without modifying `self.launcher_config`.
  3. Let `current = self.launcher_config.policy_for(package_name)`. If `current == AppPolicy::Distracting && policy != AppPolicy::Distracting` -> must return `Err(CoordinatorError::UnlockWaitRequired)` without modifying `self.launcher_config` or writing to disk.
  4. If `current == policy` -> must return `Ok(())` no-op.
  5. Otherwise must stage a cloned `LauncherConfig`, call `set_policy(package_name, policy)`, persist atomically via `self.store.save_launcher_config(&updated)?`, and commit `self.launcher_config = updated` only after persistence succeeds.
- Example: Calling `set_app_policy(" ", AppPolicy::Work)` during active focus returns `Err(CoordinatorError::InvalidPackageName)` (`1 > 2` precedence); calling `set_app_policy("com.example.youtube", AppPolicy::Normal)` during active focus returns `Err(CoordinatorError::BlockedDuringFocus)` and while idle returns `Err(CoordinatorError::UnlockWaitRequired)` without writing to `launcher_config.json`; if `save_launcher_config` fails while idle setting `"com.example.maps"` to `Occasional`, it returns `Err(CoordinatorError::Storage(_))` and leaves `launcher_config()` unchanged.

#### OC-L4: `SessionCoordinator::request_app_launch(&mut self, app: InstalledApp) -> Result<(), CoordinatorError>`
- Must evaluate preconditions in strict precedence order:
  1. If `self.active_session.is_none()`: must return `Err(CoordinatorError::NoActiveSession)` without invoking `self.platform.launch_app`, regardless of policy or `Temporary Unlock`.
  2. If `self.launcher_config.policy_for(&app.package_name) == AppPolicy::Distracting && !self.launcher_config.is_temporarily_unlocked(&app.package_name)`: must return `Err(CoordinatorError::BlockedDuringFocus)` without invoking `self.platform.launch_app`.
  3. Otherwise: must call `self.platform.launch_app(&app.package_name, &app.activity_name)?`, set `self.current_route = ViewRoute::Home`, set `self.occasional_drawer_open = false`, and return `Ok(())`.
- Example: Calling `request_app_launch` while idle returns `Err(CoordinatorError::NoActiveSession)` for both locked `YouTube` (`1 > 2` precedence) and temporarily unlocked `Reddit`; calling it during active focus succeeds for `Reddit` and returns `Err(CoordinatorError::BlockedDuringFocus)` for locked `YouTube`.

#### OC-L6: `SessionCoordinator::on_home_pressed(&mut self)`
- Must clear `self.active_unlock_wait = None`, `self.friction_dialog_open = false`, `self.occasional_drawer_open = false`, and set `self.current_route = ViewRoute::Home`.
- Example: Given `current_route() == ViewRoute::ManageApps` with `active_unlock_wait().is_some()`, `on_home_pressed()` clears `active_unlock_wait()` and returns to `ViewRoute::Home`.

#### OC-L7: `SessionCoordinator::on_back_pressed(&mut self)`
- Must evaluate in strict priority order:
  1. If `self.active_unlock_wait.is_some()`: set `self.active_unlock_wait = None` (staying on `ViewRoute::ManageApps`) and return.
  2. Else if `self.friction_dialog_open`: set `self.friction_dialog_open = false` and return.
  3. Else if `self.completed_session.is_some()`: call `dismiss_completion()` and return.
  4. Else if `self.current_route` is `AllApps`, `ManageApps`, or `History`: set `self.current_route = ViewRoute::Home` and return.
  5. Else (`self.current_route == ViewRoute::Home`): set `self.occasional_drawer_open = false` (no-op if already `false`).
- Example: Given `current_route() == ViewRoute::ManageApps` and `active_unlock_wait().is_some()`, first `on_back_pressed()` clears `active_unlock_wait()` while keeping `ViewRoute::ManageApps`; second press returns to `ViewRoute::Home`.

#### OC-L8: `SessionCoordinator::on_pause_lifecycle(&mut self)`
- Must set `self.occasional_drawer_open = false` and `self.active_unlock_wait = None` so neither an expanded drawer nor an `UnlockWait` survives `onPause` / task switches.
- Example: Given `active_unlock_wait().is_some()`, invoking `on_pause_lifecycle()` sets `active_unlock_wait()` to `None`.

#### OC-L9: `reconcile_nav_wakeup` (`LauncherNavEvent::Resume` & Idle `UnlockWait` Ticks)
- `drain_nav_events` must dispatch `Pause` (`on_pause_lifecycle`), `Resume` (`cancel_unlock_wait` when `active_unlock_wait.is_some()`), `Home`, and `Back` before calling `tick(now_secs)`.
- When `is_foreground() && should_tick(now_secs)` is `true`, `reconcile_nav_wakeup` must execute one coalesced `tick(now_secs)` (completing expired sessions or advancing an active idle `UnlockWait` countdown monotonically), and only then run a coalesced `refresh_installed_apps_if_changed` if any `Resume` event was drained.
- Example: Given an `UnlockWait` open at 15s remaining and a queued `Resume` event (even if `Pause` was dropped under queue overflow), `reconcile_nav_wakeup` clears `active_unlock_wait` during `drain_nav_events` before `tick(now_secs)` runs.

#### OC-L10: `begin_unlock_wait`, `cancel_unlock_wait`, `confirm_unlock_wait`
- `pub fn begin_unlock_wait(&mut self, app: InstalledApp, now_secs: u64) -> Result<(), CoordinatorError>`: must evaluate preconditions in strict precedence order (matching `OC-L3` and `OC-L11`):
  1. `app.package_name.trim().is_empty()` -> must return `Err(CoordinatorError::InvalidPackageName)`.
  2. `self.active_session.is_some()` -> must return `Err(CoordinatorError::BlockedDuringFocus)`.
  3. `self.active_unlock_wait.is_some()`, `policy != AppPolicy::Distracting`, or `is_temporarily_unlocked(&app.package_name)` -> must return `Err(CoordinatorError::UnlockWaitNotAllowed)` without replacing any active modal.
  4. Otherwise must set `self.active_unlock_wait = Some(UnlockWait::start(app, now_secs))` and return `Ok(())`.
- `pub fn cancel_unlock_wait(&mut self)`: must set `self.active_unlock_wait = None`.
- `pub fn confirm_unlock_wait(&mut self, resolution: UnlockResolution) -> Result<(), CoordinatorError>`: must evaluate preconditions in strict precedence order:
  1. `self.active_session.is_some()` -> must return `Err(CoordinatorError::BlockedDuringFocus)`.
  2. No active wait or `!wait.is_ready()` -> must return `Err(CoordinatorError::UnlockWaitNotReady)`.
  3. Otherwise must stage a cloned `LauncherConfig` (`TemporaryOneSession` -> `grant_temporary_unlock`; `PermanentNormal` -> `set_policy(..., AppPolicy::Normal)`), persist via `self.store.save_launcher_config(&updated)?` (on `Err`, must keep `self.launcher_config` unchanged and keep `self.active_unlock_wait` open at `0`s for retry or cancel), then commit `self.launcher_config = updated` and clear `self.active_unlock_wait = None`.
- Example: Calling `begin_unlock_wait` with `" "` during active focus returns `Err(CoordinatorError::InvalidPackageName)` (`1 > 2` precedence); calling it for a `Normal` app during active focus returns `Err(CoordinatorError::BlockedDuringFocus)` (`2 > 3` precedence); calling it while idle for a `Normal` app or while a wait is open returns `Err(CoordinatorError::UnlockWaitNotAllowed)`; calling `confirm_unlock_wait` during active focus with no wait open returns `Err(CoordinatorError::BlockedDuringFocus)` (`1 > 2` precedence); calling `confirm_unlock_wait` while idle at 25s remaining returns `Err(CoordinatorError::UnlockWaitNotReady)`; storage failure at 0s returns `Err(CoordinatorError::Storage(_))` and leaves policy unchanged with the modal open at 0s.

#### OC-L11: `SessionCoordinator::revoke_temporary_unlock(&mut self, package_name: &str) -> Result<(), CoordinatorError>`
- Must evaluate preconditions in strict precedence order:
  1. `package_name.trim().is_empty()` -> must return `Err(CoordinatorError::InvalidPackageName)`.
  2. `self.active_session.is_some()` -> must return `Err(CoordinatorError::BlockedDuringFocus)`.
  3. If `!self.launcher_config.is_temporarily_unlocked(package_name)` -> must return `Ok(())` no-op.
  4. Otherwise must stage a cloned `LauncherConfig`, call `revoke_temporary_unlock(package_name)`, persist via `self.store.save_launcher_config(&updated)?`, and commit `self.launcher_config = updated` only on `Ok(())`.
- Example: Calling `revoke_temporary_unlock(" ")` during active focus returns `Err(CoordinatorError::InvalidPackageName)` (`1 > 2` precedence); revoking a temporarily unlocked app while idle persists locked `Distracting` immediately; revoking during active focus returns `Err(CoordinatorError::BlockedDuringFocus)`; storage failure leaves the unlock active in memory.

#### OC-L12: Fail-Closed Auto-Relock on Session Termination (`tick`, `restore_on_launch`, `abandon`)
- All three termination paths must evaluate completion without destructively taking `self.active_session` first.
- If `self.launcher_config.has_temporary_unlocks()` is `true`, each path must stage a cloned config with `clear_temporary_unlocks()`, call `self.store.save_launcher_config(&updated)?`, and commit `self.launcher_config = updated` **before** cancelling alarms, firing completion sensory cues, appending `SessionLog` to history, clearing `active_session.json`, or clearing `self.active_session`. If `has_temporary_unlocks()` is `false`, skip writing `launcher_config.json`.
- If persisting the cleared config fails, return `Err(CoordinatorError::Storage(_))` while leaving `self.active_session`, `active_session.json`, `session_history.json`, alarm state, and `temporary_unlocks` unchanged.
- Example: During `tick` completion or `abandon` with `"YouTube"` temporarily unlocked, if `save_launcher_config` fails, the coordinator returns `Err(CoordinatorError::Storage(_))`, keeps `active_session().is_some()`, writes no `SessionLog`, preserves the alarm, and retains `"YouTube"` in `temporary_unlocks`.

---

## 7. Use-Case (+1) Cross-View Trace

**Scenario:** Start a 30-minute focus session, open `Occasional` drawer, launch `Maps`, and press Android Home.

1. **Session Start (`PresetPickerView` -> `SessionCoordinator` -> `JsonStore`):** User taps `30m`. `SessionCoordinator::start_session` schedules the completion alarm via `PlatformServices`, saves `active_session.json` atomically via `JsonStore`, resets navigation state (`occasional_drawer_open = false`), and `App()` renders `ActiveSessionView` with `visible_apps()` (`Work` expanded, `Occasional (1)` collapsed).
2. **Drawer Expansion & App Launch (`ActiveSessionView` -> `SessionCoordinator` -> `AndroidPlatformServices`):** User taps `Occasional (1)` (`set_occasional_drawer_open(true)`), then taps `Maps`. `request_app_launch` checks `active_session().is_some()` and `policy == AppPolicy::Occasional`, calls `AndroidPlatformServices::launch_app("com.example.maps", ...)`, resets `current_route = ViewRoute::Home`, and sets `occasional_drawer_open = false`.
3. **Return via Home (`MainActivity.kt` -> JNI -> `reconcile_nav_wakeup`):** Android invokes `MainActivity.onPause()` (`nativeSetForeground(false)`), then user presses Home: `MainActivity.onResume()` (`nativeSetForeground(true)` -> `LauncherNavEvent::Resume`) and `MainActivity.onNewIntent()` (`nativeOnHomePressed()` -> `LauncherNavEvent::Home`). `reconcile_nav_wakeup` drains `Resume` and `Home`, executes `tick(now_secs)` before refreshing installed apps, and `App()` renders `ActiveSessionView` with the live countdown and collapsed `Occasional` drawer.

### Trace 2: 60s Unlock Wait -> 1-Session Unlock -> Launch -> Auto-Relock

1. **Wait Initiation & Tick (`ManageAppsView` -> `SessionCoordinator` -> `UnlockWaitDialog`):** While idle, user taps locked `YouTube`. `begin_unlock_wait` validates preconditions (`OC-L10`) and sets `active_unlock_wait = Some(UnlockWait::start(app, now_secs))`. The 500ms foreground loop in `App()` calls `reconcile_nav_wakeup` -> `should_tick(now_secs)` -> `tick(now_secs)` to decrement `last_known_remaining_secs` monotonically without `FLAG_KEEP_SCREEN_ON`. Any `Pause`/`Resume`/`Home`/`Back` event drained beforehand clears `active_unlock_wait`.
2. **Confirmation (`UnlockWaitDialog` -> `SessionCoordinator` -> `JsonStore`):** At `0`s, user taps `Unlock for 1 Session`. `confirm_unlock_wait(TemporaryOneSession)` stages `temporary_unlocks.insert("com.example.youtube")`, persists atomically via `JsonStore::save_launcher_config`, commits state, and clears `active_unlock_wait`. `ManageAppsView` renders `"Unlocked (1 session)"`.
3. **Launch & Auto-Relock (`ActiveSessionView` / `AllAppsView` -> `OC-L12`):** User starts a 30-minute session (`visible_apps().all_apps` includes `YouTube`; `work_apps`/`occasional_apps` exclude it) and launches it via `request_app_launch`. When the session completes (foreground `tick` or `restore_on_launch`) or is abandoned (`abandon`), `SessionCoordinator` persists cleared `temporary_unlocks` atomically before cancelling alarms, recording history, clearing `active_session.json`, or clearing `self.active_session`.

---

## Pending ADR Supersessions

*(Temporary section for HIL #2 review — remove in Stage 5 once the post-implementation `accepted` ADR amends `ADR-006` after Gate 2 verification.)*

This living architecture intentionally amends the following clauses of accepted [`ADR-006`](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md):

- **D2** (`ManageAppsView` direct `Distracting -> Normal` cycle): replaced by asymmetric 60-second foreground-only `UnlockWait` plus 1-tap `Temporary Unlock` revocation (`L4`, `L12`, `OC-L3`, `OC-L10`, `OC-L11`).
- **D4** and **I2** (`Distracting` apps never launchable in any coordinator state): amended to permit launching a `Distracting` app solely during the next active focus session while it holds an active `Temporary Unlock` earned via a completed 60-second `UnlockWait`, with fail-closed auto-relock on session termination (`L6`, `L13`, `OC-L2`, `OC-L4`, `OC-L12`).
