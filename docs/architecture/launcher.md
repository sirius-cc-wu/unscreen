---
type: "Architecture"
title: "Unscreen Minimalist Launcher Architecture"
description: "Living subsystem architecture, Larman logical/process/data views, native architecture rules (A1-A6), and coordinator operation contracts (OC-L1..OC-L4, OC-L6..OC-L12) for the session-gated text-only Android Home launcher with ActiveOverlay Policy Picker, staged 30s/60s foreground unlock wait, and 1-session auto-relock."
status: "accepted"
date: "2026-12-29"
tags: [architecture, rust, dioxus, android, launcher, hexagonal]
generated: { by: "agent/thinker", at: "2026-12-29T23:15:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-29T23:37:00+08:00" }
---

# Unscreen Minimalist Launcher Architecture

Requirements: [Launcher Requirements](../requirements/launcher.md)  
Conformance Record: [Launcher Conformance Record](../verification/conformance-launcher.md)

## Pending ADR Supersessions

- **`ADR-008` (D1, D2, I1):** Staged `30s`/`60s` foreground `UnlockWait` replaces the uniform `60s` gate (`UnlockResolution::TemporaryOneSession` unlocks after `30s` elapsed / `<= 30s` remaining; `UnlockResolution::PermanentNormal` still requires `60s` elapsed / `0s` remaining), and `PolicyPickerDialog` backed by `ActiveOverlay` replaces linear `next_app_policy()` cycling for non-`Distracting` apps.
- **`ADR-006` (D2):** Direct selection via `PolicyPickerDialog` supersedes the deterministic `Normal -> Work -> Occasional -> Distracting` tap ring in `ManageAppsView` (preserving the 4-tier `AppPolicy` enum and `#[serde(alias = "Pinned")]` migration).
- **Superseding ADR:** Author `docs/decisions/adr-010-staged-unlock-wait-and-policy-picker.md` superseding `ADR-008` (and referencing `ADR-006` D2, which `ADR-008` previously amended) via pure supersession once the implementation is verified.

---

## 1. Architectural Factors

| Factor | Requirement / Constraint | Design Choice & Verification Basis |
| :--- | :--- | :--- |
| **Session-Gated Focus UX** | Idle unlock must present only focus presets, `Manage Apps`, and `View History`; app launching requires an active `FocusSession` (`L1`, `L6`, `L9`, `L11`). | `PresetPickerView` omits app lists and `All Apps`; `ActiveSessionView` expands `Work` apps and tucks `Occasional` apps behind a self-collapsing drawer; `SessionCoordinator` enforces `NoActiveSession` / `BlockedDuringFocus`. |
| **Air-Gapped Privacy** | Zero network permissions (`L8`), zero telemetry, and no Play-Store `QUERY_ALL_PACKAGES` broad permission. | `AndroidManifest.xml` omits `INTERNET`/`ACCESS_NETWORK_STATE`/`ACCESS_WIFI_STATE` and uses `<queries>` scoped to `ACTION_MAIN` + `CATEGORY_LAUNCHER`. |
| **Resident Launcher Lifecycle** | Pressing Android Home or Back must never destroy `WryActivity` or freeze the WebView event loop (`L7`). | `MainActivity.kt` stays resident (`singleTask`), routes `onNewIntent`/`onBackPressed`/`onPause`/`onResume` through JNI, and forwards `WebView.onPause`/`onResume`. |
| **Host Testability & Pure Core** | Domain sorting, policy persistence, and coordinator state machines must run deterministically in host unit tests without Android or Dioxus runtime. | `unscreen-core` depends only on `serde`, `serde_json`, and `thiserror`; `PlatformServices` abstracts hardware/JNI operations behind synchronous trait methods with `MockPlatformServices` and `DesktopPlatformServices`. |
| **Atomic Local Policy Persistence** | Policy changes (`Work`, `Occasional`, `Distracting`) must survive crashes and migrate legacy `"Pinned"` configs (`L4`, `L8`). | `JsonStore` writes `launcher_config.json` via temporary file, `sync_all()`, and atomic `rename()`; `AppPolicy::Work` accepts `#[serde(alias = "Pinned")]`. |
| **Direct Non-Distracting Policy Picker & Single Overlay** | Non-`Distracting` edits such as `Occasional -> Work` must not cycle through `Distracting`, and modals must be mutually exclusive (`L4`, `L7`, `L10`). | Delete `next_app_policy()` from `ManageAppsView`. Replace separate `friction_dialog_open: bool` and `active_unlock_wait: Option<UnlockWait>` fields with a single `active_overlay: Option<ActiveOverlay>` enum (`FrictionDialog`, `UnlockWait(UnlockWait)`, `PolicyPicker(InstalledApp)`), making overlapping modals unrepresentable at compile time. |
| **Staged Distracting Unlock & Auto-Relock** | Temporary 1-session unlock requires `30s` foreground wait while permanent `Normal` requires `60s`, preserving normal screen timeout; 1-session unlocks persist while idle and auto-relock fail-closed on session termination (`L4`, `L6`, `L7`, `L8`, `L10`, `L12`, `L13`). | Pure core `UnlockWait` + `UnlockResolution` (`TEMPORARY_UNLOCK_WAIT_SECS = 30`, `UNLOCK_WAIT_SECS = 60`) reuse `math::calculate_remaining_secs` (zero `FLAG_KEEP_SCREEN_ON` JNI flags); `LauncherConfig::temporary_unlocks` defaults empty and prunes orphans on load; `SessionCoordinator` blocks direct `Distracting` exit and persists cleared unlocks before termination side effects. |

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
- **Canonical Domain Authority:** `unscreen-core` owns `InstalledApp`, `AppPolicy`, `LauncherConfig` (including `temporary_unlocks` and `normalize()`), `UNLOCK_WAIT_SECS`, `TEMPORARY_UNLOCK_WAIT_SECS`, `UnlockResolution` (with staged readiness helpers), `UnlockWait`, `sort_installed_apps`, `JsonStore`, `LauncherNavEvent`, and `PlatformServices`. Adapters translate OS data without duplicating filtering, sorting, or policy rules.
- **Subsystem Coordinator Authority:** `SessionCoordinator` (`crates/unscreen-app/src/coordinator.rs`) owns `ViewRoute`, `installed_apps`, `launcher_config`, `occasional_drawer_open`, and `active_overlay: Option<ActiveOverlay>`, enforcing `UnlockWaitRequired`, `UnlockWaitNotAllowed`, `UnlockWaitNotReady`, and `PolicyPickerNotAllowed`. `PolicyPickerDialog` (`crates/unscreen-app/src/components/policy_picker_dialog.rs`), `UnlockWaitDialog` (`crates/unscreen-app/src/components/unlock_wait_dialog.rs`), and `ManageAppsView` (`crates/unscreen-app/src/views/manage_apps_view.rs`) remain purely presentational (`next_app_policy()` is deleted).

### Abstraction-to-Evidence Mapping

| Abstraction | Governing Requirement / Standard | Existing Types (code citation) | Decision | Brief Reason |
| :--- | :--- | :--- | :--- | :--- |
| `LauncherConfig` | `L4`, `L8`, `L13` ([launcher.md](../requirements/launcher.md), verified) | `crates/unscreen-core/src/models.rs:298` (`LauncherConfig`) | `reuse` | Already stores sparse `temporary_unlocks: BTreeSet<String>` and enforces `normalize()` invariant without schema changes. |
| `UnlockWait`, `UnlockResolution`, `TEMPORARY_UNLOCK_WAIT_SECS` | `L12` ([launcher.md](../requirements/launcher.md), verified); monotonic clamping (`crates/unscreen-core/src/math.rs:13`, verified) | `crates/unscreen-core/src/models.rs:244-294` (`UNLOCK_WAIT_SECS`, `UnlockResolution`, `UnlockWait`) | `extend` | Add `TEMPORARY_UNLOCK_WAIT_SECS = 30`, `UnlockResolution::{required_wait_secs, ready_at_remaining_secs, is_ready_at_remaining}`, and `UnlockWait::is_ready_for(resolution)` (removing ambiguous `is_ready()`). |
| `ActiveOverlay` | `L4`, `L7`, `L10`, `L12` ([launcher.md](../requirements/launcher.md), verified) | `crates/unscreen-app/src/coordinator.rs:73-75` (`friction_dialog_open`, `active_unlock_wait`) | `introduce` | Collapse separate modal fields into one mutually exclusive enum (`FrictionDialog`, `UnlockWait(UnlockWait)`, `PolicyPicker(InstalledApp)`) to prevent overlapping overlays at compile time and simplify `on_back_pressed` / `should_apply_nav_event`. |
| `SessionCoordinator` | `L4`, `L6`, `L7`, `L9`, `L10`, `L12`, `L13` ([launcher.md](../requirements/launcher.md), verified) | `crates/unscreen-app/src/coordinator.rs:65` (`SessionCoordinator`) | `extend` | Centralize `ActiveOverlay` transitions, `open_policy_picker` / `dismiss_policy_picker` / `select_policy_from_picker`, staged `confirm_unlock_wait`, and fail-closed auto-relock. |
| `PolicyPickerDialog` | `L2`, `L4` ([launcher.md](../requirements/launcher.md), verified) | `none found` (mirrors `FrictionDialog` at `crates/unscreen-app/src/components/friction_dialog.rs:7`) | `introduce` | Pure presentational OLED modal for selecting `Work`, `Occasional`, `Normal`, `Distracting`, or `Cancel` directly, replacing `ManageAppsView::next_app_policy()`. |
| `UnlockWaitDialog` | `L2`, `L12` ([launcher.md](../requirements/launcher.md), verified) | `crates/unscreen-app/src/components/unlock_wait_dialog.rs:7` (`UnlockWaitDialog`) | `extend` | Keep existing `remaining_secs: u32` prop unchanged; derive `one_session_locked` and `permanent_locked` via `UnlockResolution::is_ready_at_remaining(remaining_secs)` and update staged guidance text. |

---

## 3. Process & Lifecycle View

- **Single Resident Launcher Activity:** `com.unscreen.MainActivity` extends `WryActivity` with `android:launchMode="singleTask"` and `CATEGORY_HOME` + `CATEGORY_DEFAULT` intent filters. Pressing Android Home invokes `onNewIntent()`, updating the intent and calling `nativeOnHomePressed()` without recreating the Activity or WebView. `processCreated` in `onCreate()` remains solely as a defensive restart fallback if Android destroys and recreates `MainActivity` inside a live process.
- **In-App Back Interception:** `MainActivity.onBackPressed()` does not call `moveTaskToBack(true)`; it forwards directly to `nativeOnBackPressed()` so `SessionCoordinator::on_back_pressed()` pops `active_overlay`, completion views, sub-routes, or the `Occasional` drawer while treating root `Home` as a no-op.
- **Synchronized Foreground & Event Queue:** `Java_com_unscreen_MainActivity_nativeSetForeground` and `push_nav_event` synchronize `IS_FOREGROUND` with `NAV_EVENTS` under `NAV_EVENTS.lock()`, recovering poisoned mutexes via `.unwrap_or_else(|e| e.into_inner())`, capping `VecDeque<LauncherNavEvent>` at 64 entries (dropping oldest on `push_back` overflow; `requeue_nav_event` drops the incoming stale front `event` as a no-op if `NAV_EVENTS.len() >= 64` so newer lifecycle edges at the back are preserved), releasing the mutex guard before signaling `tokio::sync::Notify` (`nav_notify()`), and waking `nav_notify()` only while `IS_FOREGROUND` is `true`. `nativeSetForeground` enqueues `Resume` or `Pause` only when `prev != is_fg`.
- **Per-Entry JNI Fault Isolation:** `AndroidPlatformServices::list_installed_apps` queries `PackageManager.queryIntentActivities` (`ACTION_MAIN` + `CATEGORY_LAUNCHER`), wraps each `ResolveInfo` entry in `local_env.with_local_frame(16, ...)`, skips malformed or null entries individually, converts `CharSequence.toString()` (falling back to `package_name` when null or empty), and passes the unsorted vector to `unscreen-core::sort_installed_apps`.
- **Foreground Wakeup Loop (`App()`):** A background `use_future` task sleeps 500ms or awaits `nav_notify().notified()` while foregrounded, then calls `reconcile_nav_wakeup(&mut coordinator, now_secs)`, driving both active-session ticks and idle `UnlockWait` countdown ticks (mutating state only when remaining seconds change).
- **Defense-in-Depth Foreground-Only `ManageApps` Overlay Cancellation:** During `drain_nav_events` (before `tick(now_secs)` runs), both `LauncherNavEvent::Pause` and `LauncherNavEvent::Resume` clear `ActiveOverlay::UnlockWait(_)` and `ActiveOverlay::PolicyPicker(_)` (preserving `ActiveOverlay::FrictionDialog`), ensuring neither `UnlockWait` nor `PolicyPicker` survives a background roundtrip even under a 64-entry `NAV_EVENTS` overflow. `MainActivity.kt` must not set `FLAG_KEEP_SCREEN_ON` for `UnlockWait`, preserving normal Android screen timeout.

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

`reconcile_nav_wakeup` must drain queued `LauncherNavEvent` items (`Pause`, `Resume`, `Home`, `Back` — clearing `UnlockWait` / `PolicyPicker` per `OC-L8`/`OC-L9`) while foregrounded, execute at most one coalesced `tick(now_secs)` (when `is_foreground() && should_tick(now_secs)`), and only then call `refresh_installed_apps_if_changed` when one or more `LauncherNavEvent::Resume` events were drained.

- Example: Given an expired active session and two queued `LauncherNavEvent::Resume` events, `reconcile_nav_wakeup` drains both events, transitions to `completed_session().is_some()` via `tick(now_secs)` before invoking `list_installed_apps()` once.

### A6. Pure Core Staged Unlock Wait, `ActiveOverlay` Mutual Exclusion & Fail-Closed Auto-Relock

`UnlockWait` countdown and staged readiness logic (`TEMPORARY_UNLOCK_WAIT_SECS = 30`, `UNLOCK_WAIT_SECS = 60`, `UnlockResolution::is_ready_at_remaining`, `UnlockWait::is_ready_for`) must live in `unscreen-core` reusing `math::calculate_remaining_secs`, and `MainActivity.kt` must not set `FLAG_KEEP_SCREEN_ON` for `UnlockWait`. `SessionCoordinator` must represent `FrictionDialog`, `UnlockWait`, and `PolicyPicker` via a single `active_overlay: Option<ActiveOverlay>` field so overlapping modals are unrepresentable. `JsonStore::load_launcher_config` must call `LauncherConfig::normalize()` to prune orphaned `temporary_unlocks` whose policy is not `Distracting`. `SessionCoordinator::set_app_policy` must reject any transition away from `AppPolicy::Distracting` with `Err(CoordinatorError::UnlockWaitRequired)` so `UnlockWait` cannot be bypassed outside `confirm_unlock_wait`. On session termination (`tick` completion, `restore_on_launch` `CompletedJustNow`, and `abandon`), when `launcher_config.has_temporary_unlocks()` is `true`, `SessionCoordinator` must atomically persist cleared `temporary_unlocks` **before** mutating `active_session`, cancelling completion/wake-up alarms, firing completion sensory cues, appending `SessionLog` to history, or clearing `active_session.json`; when `false`, it must skip writing `launcher_config.json`.

- Example: Calling `set_app_policy("com.example.youtube", AppPolicy::Normal)` while `"YouTube"` is `Distracting` returns `Err(CoordinatorError::UnlockWaitRequired)` without touching `launcher_config.json`; calling `confirm_unlock_wait(UnlockResolution::PermanentNormal)` at `30`s remaining returns `Err(CoordinatorError::UnlockWaitNotReady)` while `confirm_unlock_wait(UnlockResolution::TemporaryOneSession)` succeeds; if saving cleared `temporary_unlocks` fails during session completion or abandonment, the coordinator returns `Err(CoordinatorError::Storage(_))` and leaves `active_session`, `active_session.json`, `session_history.json`, alarm state, and `temporary_unlocks` unchanged.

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

pub const TEMPORARY_UNLOCK_WAIT_SECS: u32 = 30;
pub const UNLOCK_WAIT_SECS: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockResolution {
    TemporaryOneSession,
    PermanentNormal,
}

impl UnlockResolution {
    pub const fn required_wait_secs(self) -> u32; // TemporaryOneSession => 30, PermanentNormal => 60
    pub const fn ready_at_remaining_secs(self) -> u32; // UNLOCK_WAIT_SECS - required_wait_secs
    pub const fn is_ready_at_remaining(self, remaining_secs: u32) -> bool; // remaining_secs <= ready_at_remaining_secs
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
    pub fn is_ready_for(&self, resolution: UnlockResolution) -> bool; // delegates to UnlockResolution::is_ready_at_remaining
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub policies: BTreeMap<String, AppPolicy>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub temporary_unlocks: BTreeSet<String>,
}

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
pub enum ActiveOverlay {
    FrictionDialog,
    UnlockWait(UnlockWait),
    PolicyPicker(InstalledApp),
}

// Added to CoordinatorError:
//   BlockedDuringFocus, InvalidPackageName, NoActiveSession,
//   UnlockWaitRequired, UnlockWaitNotAllowed, UnlockWaitNotReady,
//   PolicyPickerNotAllowed

// crates/unscreen-app/src/components/unlock_wait_dialog.rs
// UnlockWaitDialog props (UNCHANGED):
//   app_label: String, remaining_secs: u32, error_message: Option<String>,
//   on_cancel: EventHandler<()>, on_unlock_one_session: EventHandler<()>, on_mark_normal: EventHandler<()>
// Derives:
//   one_session_locked = !UnlockResolution::TemporaryOneSession.is_ready_at_remaining(remaining_secs)
//   permanent_locked = !UnlockResolution::PermanentNormal.is_ready_at_remaining(remaining_secs)
// Helper copy: "Wait in the foreground: 30s for 1 session, 60s for Normal."

// crates/unscreen-app/src/components/policy_picker_dialog.rs
// PolicyPickerDialog props:
//   app_label: String, current_policy: AppPolicy, error_message: Option<String>,
//   on_select_policy: EventHandler<AppPolicy>, on_cancel: EventHandler<()>
```

### Lifecycle & State Reconciliation

1. **`SessionCoordinator::new(store, platform)`**: Must load `self.launcher_config = self.store.load_launcher_config().unwrap_or_default()` and initialize `current_route = ViewRoute::Home`, `active_overlay = None`, `occasional_drawer_open = false`, and `installed_apps = Vec::new()`.
2. **`SessionCoordinator::restore_on_launch(&mut self, now_secs: u64)`**: Must reload `self.launcher_config = self.store.load_launcher_config().unwrap_or_default()` **before** `self.store.load_active()?`. Must clear `self.active_overlay = None` on **every** outcome (`Idle`, `Resumed`, and `CompletedJustNow`); on `Resumed` or `CompletedJustNow`, must also reset `current_route = ViewRoute::Home` and `occasional_drawer_open = false` (running `OC-L12` before mutating state on `CompletedJustNow`).
3. **Session Transitions (`start_session`, `tick` -> `Completed`, `abandon`, `dismiss_completion`)**: Must reset `self.current_route = ViewRoute::Home`, `self.active_overlay = None`, and `self.occasional_drawer_open = false`.
4. **Top-Level Render Priority (`App()` in `lib.rs`)**:
   - Uses a single `modal_error` signal (`Option<String>`) cleared automatically whenever `active_overlay()` is `None` or changes its **overlay identity** (variant + target app `package_name` / `activity_name`), and **must not** clear on `last_known_remaining_secs` tick updates inside `ActiveOverlay::UnlockWait`.
   - If `completed_session().is_some()` -> must render `CompletionView`.
   - Else match `current_route()`:
     - `ViewRoute::Home` -> must render `ActiveSessionView` (receiving `work_apps`, `occasional_apps`, `show_occasional`, and `show_friction_dialog: coord.friction_dialog_open()`) when `active_session().is_some()`, else `PresetPickerView`.
     - `ViewRoute::AllApps` -> must render `AllAppsView` only when `active_session().is_some()`; when `active_session().is_none()`, must render `PresetPickerView`.
     - `ViewRoute::ManageApps` -> must render `ManageAppsView` passing `(InstalledApp, AppPolicy, bool)` entries plus `active_unlock_wait: Option<UnlockWait>` and `active_policy_picker: Option<(InstalledApp, AppPolicy)>` (and `modal_error: Option<String>`), rendering `UnlockWaitDialog` or `PolicyPickerDialog` when `Some`. Row taps dispatch `open_policy_picker` for non-`Distracting`, `revoke_temporary_unlock` for temporarily unlocked `Distracting`, and `begin_unlock_wait` for locked `Distracting`. `next_app_policy()` is deleted.
     - `ViewRoute::History` -> must render `HistoryView`.

### Accessor & Navigation Contracts

- `pub fn current_route(&self) -> ViewRoute`
- `pub fn installed_apps(&self) -> &[InstalledApp]`
- `pub fn app_policy(&self, package_name: &str) -> AppPolicy`
- `pub fn is_temporarily_unlocked(&self, package_name: &str) -> bool`
- `pub fn active_overlay(&self) -> Option<&ActiveOverlay>`
- `pub fn active_unlock_wait(&self) -> Option<&UnlockWait>` (matches `Some(ActiveOverlay::UnlockWait(wait))`)
- `pub fn active_policy_picker(&self) -> Option<&InstalledApp>` (matches `Some(ActiveOverlay::PolicyPicker(app))`)
- `pub fn launcher_config(&self) -> &LauncherConfig`
- `pub fn friction_dialog_open(&self) -> bool` (matches `Some(ActiveOverlay::FrictionDialog)`)
- `pub fn set_friction_dialog_open(&mut self, open: bool)`: when `open` is `true`, must set `self.active_overlay = Some(ActiveOverlay::FrictionDialog)` **only** when `self.active_session.is_some()` and `(self.active_overlay.is_none() || matches!(self.active_overlay, Some(ActiveOverlay::FrictionDialog)))` (no-op otherwise, never overwriting `UnlockWait`/`PolicyPicker` or wedging idle `ManageApps`); when `open` is `false`, must clear `self.active_overlay = None` only if currently `ActiveOverlay::FrictionDialog`.
- `pub fn occasional_drawer_open(&self) -> bool`
- `pub fn set_occasional_drawer_open(&mut self, open: bool)`
- `pub fn poll_nav_event(&self) -> Option<LauncherNavEvent>`: must delegate to `PlatformServices::poll_nav_event()`, which atomically returns `None` when `!is_foreground()` and pops FIFO otherwise.
- `pub fn requeue_nav_event(&self, event: LauncherNavEvent)`: must delegate to `PlatformServices::requeue_nav_event(event)` (`push_front` when `NAV_EVENTS.len() < 64`, or drop the stale incoming `event` as a no-op when `NAV_EVENTS.len() >= 64` so queue length never exceeds 64 and newer back entries are preserved).
- `pub fn should_apply_nav_event(&self, event: LauncherNavEvent) -> bool`:
  - `Home`: must return `true` when `current_route != ViewRoute::Home || occasional_drawer_open || active_overlay.is_some()`.
  - `Back`: must return `true` when `active_overlay.is_some() || completed_session.is_some() || current_route != ViewRoute::Home || occasional_drawer_open`.
  - `Pause`: must return `true` when `occasional_drawer_open || matches!(active_overlay, Some(ActiveOverlay::UnlockWait(_) | ActiveOverlay::PolicyPicker(_)))`.
  - `Resume`: must return `true` when `matches!(active_overlay, Some(ActiveOverlay::UnlockWait(_) | ActiveOverlay::PolicyPicker(_)))` (clearing it before `tick(now_secs)` runs); otherwise `false` (preserving zero-write behavior).
- `pub fn should_tick(&self, now_secs: u64) -> bool`: must return `true` when `is_foreground()` and either an active session would change/complete or `matches!(active_overlay, Some(ActiveOverlay::UnlockWait(wait)))` would decrement `last_known_remaining_secs`.
- `pub fn navigate_to(&mut self, route: ViewRoute) -> Result<(), CoordinatorError>`:
  - Must return `Err(CoordinatorError::BlockedDuringFocus)` if `route == ViewRoute::ManageApps && self.active_session.is_some()`.
  - Must return `Err(CoordinatorError::NoActiveSession)` if `route == ViewRoute::AllApps && self.active_session.is_none()`.
  - Must set `self.occasional_drawer_open = false` whenever `route != ViewRoute::Home`.
  - Must clear `self.active_overlay` when `route != ViewRoute::ManageApps && matches!(self.active_overlay, Some(ActiveOverlay::UnlockWait(_) | ActiveOverlay::PolicyPicker(_)))`.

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
- Must clear `self.active_overlay = None`, `self.occasional_drawer_open = false`, and set `self.current_route = ViewRoute::Home`.
- Example: Given `ViewRoute::ManageApps` with `ActiveOverlay::PolicyPicker(_)` or `ActiveOverlay::UnlockWait(_)`, `on_home_pressed()` clears `active_overlay()` and returns to `ViewRoute::Home`.

#### OC-L7: `SessionCoordinator::on_back_pressed(&mut self)`
- Must evaluate in strict priority order:
  1. If `self.active_overlay.take().is_some()`: return (keeping `self.current_route` unchanged; `ManageApps` stays on `ManageApps`).
  2. Else if `self.completed_session.is_some()`: call `dismiss_completion()` and return.
  3. Else if `self.current_route` is `AllApps`, `ManageApps`, or `History`: set `self.current_route = ViewRoute::Home` and return.
  4. Else (`self.current_route == ViewRoute::Home`): set `self.occasional_drawer_open = false` (no-op if already `false`).
- Example: Given `ViewRoute::ManageApps` and `ActiveOverlay::PolicyPicker(_)`, first `on_back_pressed()` clears `active_overlay()` while keeping `ViewRoute::ManageApps`; second press returns to `ViewRoute::Home`.

#### OC-L8: `SessionCoordinator::on_pause_lifecycle(&mut self)`
- Must set `self.occasional_drawer_open = false` and clear `self.active_overlay = None` when `matches!(self.active_overlay, Some(ActiveOverlay::UnlockWait(_) | ActiveOverlay::PolicyPicker(_)))` (preserving `ActiveOverlay::FrictionDialog` if open).
- Example: Given `ActiveOverlay::UnlockWait(_)` or `ActiveOverlay::PolicyPicker(_)`, `on_pause_lifecycle()` clears `active_overlay()` to `None`; given `ActiveOverlay::FrictionDialog`, `friction_dialog_open()` remains `true`.

#### OC-L9: `reconcile_nav_wakeup` (`LauncherNavEvent::Resume` & Idle `UnlockWait` Ticks)
- `drain_nav_events` must dispatch `Pause` (`on_pause_lifecycle`), `Resume` (clearing `ActiveOverlay::UnlockWait(_) | ActiveOverlay::PolicyPicker(_)` when active), `Home`, and `Back` before calling `tick(now_secs)`.
- When `is_foreground() && should_tick(now_secs)` is `true`, `reconcile_nav_wakeup` must execute one coalesced `tick(now_secs)` (completing expired sessions or advancing an active idle `UnlockWait` countdown monotonically), and only then run a coalesced `refresh_installed_apps_if_changed` if any `Resume` event was drained.
- Example: Given an `UnlockWait` open at `20`s remaining (or a `PolicyPicker` open) and a queued `Resume` event (even if `Pause` was dropped under queue overflow), `reconcile_nav_wakeup` clears `active_overlay` during `drain_nav_events` before `tick(now_secs)` runs.

#### OC-L10: `begin_unlock_wait`, `cancel_unlock_wait`, `confirm_unlock_wait`, `open_policy_picker`, `dismiss_policy_picker`, `select_policy_from_picker`
- `pub fn begin_unlock_wait(&mut self, app: InstalledApp, now_secs: u64) -> Result<(), CoordinatorError>`: must evaluate preconditions in strict precedence order:
  1. `app.package_name.trim().is_empty()` -> must return `Err(CoordinatorError::InvalidPackageName)`.
  2. `self.active_session.is_some()` -> must return `Err(CoordinatorError::BlockedDuringFocus)`.
  3. `self.active_overlay.is_some()`, `policy != AppPolicy::Distracting`, or `is_temporarily_unlocked(&app.package_name)` -> must return `Err(CoordinatorError::UnlockWaitNotAllowed)` without replacing any active overlay.
  4. Otherwise must set `self.active_overlay = Some(ActiveOverlay::UnlockWait(UnlockWait::start(app, now_secs)))` and return `Ok(())`.
- `pub fn cancel_unlock_wait(&mut self)`: must clear `self.active_overlay = None` if currently `ActiveOverlay::UnlockWait(_)`.
- `pub fn confirm_unlock_wait(&mut self, resolution: UnlockResolution) -> Result<(), CoordinatorError>`: must evaluate preconditions in strict precedence order:
  1. `self.active_session.is_some()` -> must return `Err(CoordinatorError::BlockedDuringFocus)`.
  2. No `ActiveOverlay::UnlockWait(wait)` or `!wait.is_ready_for(resolution)` -> must return `Err(CoordinatorError::UnlockWaitNotReady)`.
  3. Otherwise must stage a cloned `LauncherConfig` (`TemporaryOneSession` -> `grant_temporary_unlock`; `PermanentNormal` -> `set_policy(..., AppPolicy::Normal)`), persist via `self.store.save_launcher_config(&updated)?` (on `Err`, must keep `self.launcher_config` unchanged and must keep `ActiveOverlay::UnlockWait` open at its current remaining seconds for retry/cancel or continued countdown), then must commit `self.launcher_config = updated` and set `self.active_overlay = None`.
- `pub fn open_policy_picker(&mut self, app: InstalledApp) -> Result<(), CoordinatorError>`: must evaluate preconditions in strict precedence order:
  1. `app.package_name.trim().is_empty()` -> must return `Err(CoordinatorError::InvalidPackageName)`.
  2. `self.active_session.is_some()` -> must return `Err(CoordinatorError::BlockedDuringFocus)`.
  3. `self.active_overlay.is_some()` or `self.launcher_config.policy_for(&app.package_name) == AppPolicy::Distracting` -> must return `Err(CoordinatorError::PolicyPickerNotAllowed)` without replacing any active overlay.
  4. Otherwise must set `self.active_overlay = Some(ActiveOverlay::PolicyPicker(app))` and return `Ok(())`.
- `pub fn dismiss_policy_picker(&mut self)`: must clear `self.active_overlay = None` if currently `ActiveOverlay::PolicyPicker(_)`.
- `pub fn select_policy_from_picker(&mut self, policy: AppPolicy) -> Result<(), CoordinatorError>`: must evaluate preconditions in strict precedence order:
  1. `self.active_session.is_some()` -> must return `Err(CoordinatorError::BlockedDuringFocus)`.
  2. No `ActiveOverlay::PolicyPicker(app)` -> must return `Err(CoordinatorError::PolicyPickerNotAllowed)`.
  3. Must call `self.set_app_policy(&pkg, policy)?` (on `Err`, must leave `self.launcher_config` unchanged and must keep `ActiveOverlay::PolicyPicker` open for retry or cancel).
  4. On `Ok(())`, must set `self.active_overlay = None` and return `Ok(())`.
- Example: Calling `begin_unlock_wait` or `open_policy_picker` with `" "` during active focus returns `Err(CoordinatorError::InvalidPackageName)` (`1 > 2` precedence); calling `begin_unlock_wait` for a `Normal` app or `open_policy_picker` for a `Distracting` app during active focus returns `Err(CoordinatorError::BlockedDuringFocus)` (`2 > 3` precedence); calling `begin_unlock_wait` while idle for a `Normal` app or while another overlay is open returns `Err(CoordinatorError::UnlockWaitNotAllowed)`; calling `open_policy_picker` while idle for a `Distracting` app or while another overlay is open returns `Err(CoordinatorError::PolicyPickerNotAllowed)`; calling `select_policy_from_picker` or `confirm_unlock_wait` during active focus with no overlay open returns `Err(CoordinatorError::BlockedDuringFocus)` (`1 > 2` precedence); calling `select_policy_from_picker` while idle with no picker open returns `Err(CoordinatorError::PolicyPickerNotAllowed)`; calling `select_policy_from_picker(AppPolicy::Work)` while `Maps (Occasional)` is open persists `Work` and clears `active_overlay` (or keeps the picker open on `Err(Storage(_))`); calling `confirm_unlock_wait(TemporaryOneSession)` at `31`s remaining returns `Err(CoordinatorError::UnlockWaitNotReady)`; at `30`s remaining, `TemporaryOneSession` succeeds while `PermanentNormal` returns `Err(CoordinatorError::UnlockWaitNotReady)`; storage failure on `confirm_unlock_wait` at `20`s remaining leaves `UnlockWait` open at `20`s remaining, and storage failure at `0`s leaves `UnlockWait` open at `0`s with policy unchanged.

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

1. **Session Start (`PresetPickerView` -> `SessionCoordinator` -> `JsonStore`):** User taps `30m`. `SessionCoordinator::start_session` schedules the completion alarm via `PlatformServices`, saves `active_session.json` atomically via `JsonStore`, resets navigation state (`occasional_drawer_open = false`, `active_overlay = None`), and `App()` renders `ActiveSessionView` with `visible_apps()` (`Work` expanded, `Occasional (1)` collapsed).
2. **Drawer Expansion & App Launch (`ActiveSessionView` -> `SessionCoordinator` -> `AndroidPlatformServices`):** User taps `Occasional (1)` (`set_occasional_drawer_open(true)`), then taps `Maps`. `request_app_launch` checks `active_session().is_some()` and `policy == AppPolicy::Occasional`, calls `AndroidPlatformServices::launch_app("com.example.maps", ...)`, resets `current_route = ViewRoute::Home`, and sets `occasional_drawer_open = false`.
3. **Return via Home (`MainActivity.kt` -> JNI -> `reconcile_nav_wakeup`):** Android invokes `MainActivity.onPause()` (`nativeSetForeground(false)`), then user presses Home: `MainActivity.onResume()` (`nativeSetForeground(true)` -> `LauncherNavEvent::Resume`) and `MainActivity.onNewIntent()` (`nativeOnHomePressed()` -> `LauncherNavEvent::Home`). `reconcile_nav_wakeup` drains `Resume` and `Home`, executes `tick(now_secs)` before refreshing installed apps, and `App()` renders `ActiveSessionView` with the live countdown and collapsed `Occasional` drawer.

### Trace 2: Direct Policy Picker + Staged 30s Unlock Wait -> Auto-Relock

1. **Direct Policy Switch (`ManageAppsView` -> `PolicyPickerDialog` -> `SessionCoordinator`):** While idle, user taps `Maps (Occasional)`. `open_policy_picker` sets `active_overlay = Some(ActiveOverlay::PolicyPicker(maps))`. User taps `Work`; `select_policy_from_picker(AppPolicy::Work)` calls `set_app_policy`, persists atomically, commits state, and clears `active_overlay = None` without crossing `Distracting`.
2. **Staged Wait & Confirmation (`ManageAppsView` -> `SessionCoordinator` -> `UnlockWaitDialog`):** User taps locked `YouTube`. `begin_unlock_wait` sets `active_overlay = Some(ActiveOverlay::UnlockWait(UnlockWait::start(youtube, now_secs)))`. The 500ms foreground loop decrements `last_known_remaining_secs` monotonically without `FLAG_KEEP_SCREEN_ON`. At `30`s remaining, `UnlockWaitDialog` enables `"Unlock for 1 Session"` while keeping `"Mark as Normal"` disabled until `0`s. Confirming `TemporaryOneSession` stages `temporary_unlocks.insert("com.example.youtube")`, persists atomically via `JsonStore::save_launcher_config`, commits state, and clears `active_overlay = None`.
3. **Launch & Auto-Relock (`ActiveSessionView` / `AllAppsView` -> `OC-L12`):** User starts a 30-minute session (`visible_apps().all_apps` includes `YouTube`; `work_apps`/`occasional_apps` exclude it) and launches it via `request_app_launch`. When the session completes or is abandoned, `SessionCoordinator` persists cleared `temporary_unlocks` atomically before cancelling alarms, recording history, clearing `active_session.json`, or clearing `self.active_session`.
