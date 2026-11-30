---
type: "Architecture Decision"
title: "ADR-004: Minimalist Text-Only Android Launcher Architecture"
description: "Extend unscreen into a resident Android HOME launcher with PlatformServices launcher methods, PackageManager JNI bridge, atomic policy persistence, and WryActivity Home/Back lifecycle handling"
id: "ADR-004"
status: "accepted"
date: "2026-11-16"
superseded_by: ""
generated: { by: "agent/thinker", at: "2026-11-16T01:22:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-01T02:40:00+08:00" }
tags: [adr, architecture, rust, dioxus, android, launcher, jni]
---

# ADR-004: Minimalist Text-Only Android Launcher Architecture

> **Amended by [ADR-006](adr-006-session-gated-launcher-and-work-occasional-split.md):** Sections 2–3's `foreground_epoch` / `FOREGROUND_EPOCH` support and Sections 4–5's `AppPolicy::Pinned` model, idle `Home` app launching (`PresetPickerView` pinned list / idle `All Apps`), and 5-second `DeliberatePause` workflow are superseded by ADR-006. Sections 1–3's `AndroidManifest.xml`, resident `MainActivity.kt` Home/Back/Resume lifecycle, remaining `PlatformServices` port methods, atomic `JsonStore` persistence (`launcher_config.json`), and `sort_installed_apps` remain in force and are consolidated in the living blueprint [docs/architecture/launcher.md](../architecture/launcher.md).

## Context & Problem Statement
Unscreen currently operates as a standalone focus timer ([ADR-001](adr-001-cross-platform-architecture.md), [ADR-002](adr-002-canonical-dioxus-mobile-architecture.md)). Users frequently unlock their phone and reflexively tap distracting apps before noticing or opening `unscreen`.

Converting `unscreen` into an Android Home launcher (`CATEGORY_HOME`) introduces four architectural constraints:
1. **Android Home Lifecycle vs. `MainActivity.kt` Kill-Guards**: In [ADR-002](adr-002-canonical-dioxus-mobile-architecture.md), `MainActivity` added `moveTaskToBack(true)` in `onBackPressed()` and a `processCreated` kill-restart guard (`R6_RESTART`). A Home launcher cannot `moveTaskToBack(true)` on Back press, and must handle repeated Home button presses via `onNewIntent()` without recreating the Activity or WebView.
2. **Package Visibility on Android 11+ (API 30+)**: Since `minSdk` is 30 ([ADR-002](adr-002-canonical-dioxus-mobile-architecture.md)), `PackageManager.queryIntentActivities()` filters out other apps unless declared in `AndroidManifest.xml`.
3. **Hexagonal Boundary & Desktop Testability**: `unscreen-core` must remain pure Rust with zero Android/JNI or async-runtime dependencies, and `unscreen-app` must remain runnable on Linux desktop and fully testable via host unit tests.
4. **Zero-Network Invariant (`INV-03` in [ADR-001](adr-001-cross-platform-architecture.md))**: Launcher capabilities must not introduce `INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE` permissions.

---

## Decision Outcome

### 1. Android Manifest & Package Visibility (`INV-03` Preserved)
- Add `<category android:name="android.intent.category.HOME" />` and `<category android:name="android.intent.category.DEFAULT" />` to `com.unscreen.MainActivity`'s `<intent-filter>` in `android/app/src/main/AndroidManifest.xml`, retaining `android:launchMode="singleTask"`.
- Add a `<queries>` block for launchable activities:
  ```xml
  <queries>
      <intent>
          <action android:name="android.intent.action.MAIN" />
          <category android:name="android.intent.category.LAUNCHER" />
      </intent>
  </queries>
  ```
  This grants `queryIntentActivities` visibility for all launcher-eligible apps on API 30+ without requiring `QUERY_ALL_PACKAGES` or any network permissions.

### 2. Resident `MainActivity.kt` Home, Back & Resume Lifecycle
- **Home Press (`onNewIntent`)**: Override `onNewIntent(intent: Intent)` in `MainActivity.kt`, call `super.onNewIntent(intent)`, `setIntent(intent)`, and invoke `nativeOnHomePressed()`.
- **Back Press (`onBackPressed`)**: Remove `moveTaskToBack(true)` and instead invoke `nativeOnBackPressed()`. `SessionCoordinator` handles back navigation internally (popping sub-views, and treating Back on root `Home` or `ActiveSessionView` as a no-op).
- **Foreground Edge Events (`nativeSetForeground`)**: `Java_com_unscreen_MainActivity_nativeSetForeground` and `push_nav_event` synchronize `IS_FOREGROUND` and `FOREGROUND_EPOCH` with `NAV_EVENTS` under `NAV_EVENTS.lock()` (via `enqueue_nav_event_locked`), swapping `IS_FOREGROUND` and incrementing `FOREGROUND_EPOCH` / pushing `LauncherNavEvent::Resume` or `LauncherNavEvent::Pause` only when `prev != is_fg` (preventing a duplicate `PackageManager` sweep on cold start). All JNI callbacks and `poll_nav_event()` recover poisoned mutexes via `.lock().unwrap_or_else(|e| e.into_inner())` (never unwinding across `extern "system"`), cap the `VecDeque<LauncherNavEvent>` at 64 entries (dropping oldest on overflow), drop the `MutexGuard` before waking `tokio::sync::Notify` (`android::nav_notify()`), and wake `nav_notify()` **only** when `IS_FOREGROUND` is `true`.
- **Retain `R6_RESTART` Guard**: Keep the `processCreated` guard in `onCreate()` solely as a defensive fallback if Android destroys and recreates `MainActivity` while the process is alive (protecting against Dioxus 0.6 `APP_OBJECTS.take()` panic per [ADR-002](adr-002-canonical-dioxus-mobile-architecture.md)). Normal Home presses route through `onNewIntent()`, keeping the process resident.

### 3. Unified `PlatformServices` Port & `SessionCoordinator` (`unscreen-core` & `unscreen-app`)
Extend `PlatformServices` in `crates/unscreen-core/src/ports.rs` rather than introducing a parallel port trait:
- Add `#[error("Launcher operation failed: {0}")] Launcher(String)` to `PlatformError`.
- Add `LauncherNavEvent { Home, Back, Resume, Pause }` to `crates/unscreen-core/src/ports.rs`.
- Add five synchronous methods with default implementations to `PlatformServices`:
  - `fn list_installed_apps(&self) -> Result<Vec<InstalledApp>, PlatformError> { Ok(Vec::new()) }`
  - `fn launch_app(&self, _package_name: &str, _activity_name: &str) -> Result<(), PlatformError> { Ok(()) }`
  - `fn poll_nav_event(&self) -> Option<LauncherNavEvent> { None }`
  - `fn foreground_epoch(&self) -> u64 { 0 }`
  - `fn requeue_nav_event(&self, _event: LauncherNavEvent) {}`
- `unscreen-core` remains strictly synchronous; `crates/unscreen-app/src/platform/android.rs` exposes `pub fn nav_notify() -> &'static tokio::sync::Notify` for immediate `tokio::select!` wakeups in `unscreen-app` (with `tokio = { version = "1", features = ["time", "sync", "macros"] }` declared in `crates/unscreen-app/Cargo.toml`).

**Adapter Responsibilities**:
- **`AndroidPlatformServices` (`crates/unscreen-app/src/platform/android.rs`)**:
  - Thin JNI translation of `PackageManager.queryIntentActivities` (`ACTION_MAIN` + `CATEGORY_LAUNCHER`), wrapping **each** `ResolveInfo` iteration in `local_env.with_local_frame(16, |iter_env| ...)` with per-entry fault isolation (skipping malformed/null entries instead of failing the whole list) and calling `CharSequence.toString()` before `env.get_string` (falling back to `package_name` if null/empty).
  - Does **not** filter `com.unscreen` or sort—`unscreen-core::sort_installed_apps()` is the single source of truth.
  - `launch_app` constructs `Intent("android.intent.action.MAIN")`, calls `addCategory("android.intent.category.LAUNCHER")`, sets `ComponentName(package_name, activity_name)`, adds `FLAG_ACTIVITY_NEW_TASK | FLAG_ACTIVITY_RESET_TASK_IF_NEEDED` (`0x10000000 | 0x00200000`), and calls `Context.startActivity(intent)` inside `jcall`.
- **`DesktopPlatformServices` (`crates/unscreen-app/src/platform/desktop.rs`)**:
  - Returns a deterministic set of sample `InstalledApp` entries (`Camera`, `Maps`, `Messages`, `Notes`, `Threads`, `X`, `YouTube`) and logs `launch_app` calls to stdout.
- **`MockPlatformServices` (`crates/unscreen-core/src/ports.rs`)**:
  - Stores `installed_apps`, `launched_apps`, `nav_events`, and `fail_launcher` for host unit testing.

### 4. Domain Model & Atomic Policy Persistence (`unscreen-core`)
- Add `InstalledApp { package_name: String, activity_name: String, label: String }`, `AppPolicy { Pinned, Normal, Distracting }`, and `LauncherConfig { policies: BTreeMap<String, AppPolicy> }` in `crates/unscreen-core/src/models.rs`.
- Add `sort_installed_apps(apps: Vec<InstalledApp>) -> Vec<InstalledApp>` in `crates/unscreen-core/src/models.rs`, excluding `package_name == "com.unscreen"` and sorting by `(app.label.to_lowercase(), app.label, app.package_name, app.activity_name)`.
- Extend `JsonStore` (`crates/unscreen-core/src/storage.rs`) with `LAUNCHER_CONFIG_FILE = "launcher_config.json"`, `save_launcher_config()`, and `load_launcher_config()` using `atomic_write` (`INV-02`). `load_launcher_config()` returns `Ok(LauncherConfig::default())` if the file is missing or whitespace-only; `SessionCoordinator` falls back to `LauncherConfig::default()` if deserialization fails on boot.

### 5. `SessionCoordinator` Launcher State & Dioxus UI (`unscreen-app`)
- Manage `installed_apps`, `launcher_config`, `current_route: ViewRoute`, `pending_pause: Option<PendingDeliberatePause>`, and `friction_dialog_open: bool` directly inside `SessionCoordinator` (`crates/unscreen-app/src/coordinator.rs`).
- **5-Second Deliberate Pause**: Uses injected monotonic `Instant` (`OC-L4`, `OC-L5`) and `now.saturating_duration_since(started_at) >= Duration::from_secs(5)`. Aborted on `LauncherNavEvent::Pause` (`onPause`), `Home`, or `Back`.
- **Dioxus UI**: Pure `#000000` OLED-black text-only views (`PresetPickerView` as `Home`, `ActiveSessionView` with subtle `"All Apps"` button, `AllAppsView`, `ManageAppsView`, `DeliberatePauseView`), keying all app list items by `"{app.package_name}/{app.activity_name}"`.

---

## Consequences
- **Positive**: Single hexagonal port (`PlatformServices`) and single coordinator (`SessionCoordinator`) keep the architecture lean, host-testable, and free of duplicate sorting/filtering logic.
- **Trade-off**: Dioxus `WryActivity` hosts a WebView (~40–80MB RAM while resident); keeping the UI pure text-only minimizes memory and render overhead.
- **Trade-off**: Apps opened via system notifications or recent-apps switcher are not intercepted (OS-level Accessibility/DeviceAdmin blocking is out of scope).
