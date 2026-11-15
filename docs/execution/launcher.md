---
type: "ExecutionPlan"
title: "Unscreen Minimalist Launcher Execution Slices"
status: "draft"
generated:
  by: "thinker"
  at: "2026-11-16T01:22:00+08:00"
---

# Execution Plan — Minimalist Launcher (Vertical Slices S4–S6)

Governing ADR: [ADR-004](../decisions/adr-004-minimalist-launcher-architecture.md) (extending [ADR-001](../decisions/adr-001-cross-platform-architecture.md) and [ADR-002](../decisions/adr-002-canonical-dioxus-mobile-architecture.md))  
Governing Contracts: [Launcher System Contracts](../contracts/launcher.md)  
Governing Requirements: [Launcher BDD Requirements](../requirements/launcher.md)

> **Zero-Warning Policy:** All Rust deliverables must pass `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo clippy --target aarch64-linux-android -p unscreen-app --no-default-features --features mobile -- -D warnings`.

---

## Slice S4: Core Launcher Domain, Policy Persistence & Coordinator Contracts
- **Scope**: `crates/unscreen-core`, `crates/unscreen-app/src/coordinator.rs`, `crates/unscreen-app/src/lib.rs`, `crates/unscreen-app/tests/coordinator_tests.rs`
- **Deliverables**:
  1. `crates/unscreen-core/src/models.rs`: Add `InstalledApp`, `AppPolicy`, `LauncherConfig` (`policy_for()`, `set_policy()`), and `sort_installed_apps()` (excluding `com.unscreen`, sorting by `(label.to_lowercase(), label, package_name, activity_name)`).
  2. `crates/unscreen-core/src/storage.rs`: Add `LAUNCHER_CONFIG_FILE = "launcher_config.json"`, `save_launcher_config()`, and `load_launcher_config()` using `atomic_write` (`INV-02` in [ADR-001](../decisions/adr-001-cross-platform-architecture.md)), returning `Ok(LauncherConfig::default())` when missing or whitespace-only.
  3. `crates/unscreen-core/src/ports.rs`: Add `PlatformError::Launcher(String)`, `LauncherNavEvent { Home, Back, Resume, Pause }`, default methods `list_installed_apps`, `launch_app`, `poll_nav_event` on `PlatformServices`, and backing fields/helpers + `PlatformServices` trait overrides on `MockPlatformServices`.
  4. `crates/unscreen-core/src/lib.rs`: Re-export `InstalledApp`, `AppPolicy`, `LauncherConfig`, `LauncherNavEvent`, and `sort_installed_apps`.
  5. `crates/unscreen-app/src/coordinator.rs`: Add `ViewRoute` (`Home`, `AllApps`, `ManageApps`, `DeliberatePause`, `History`), `PendingDeliberatePause`, `LaunchOutcome`, `CoordinatorError::{BlockedDuringFocus, PauseNotElapsed, NoPendingPause, InvalidPackageName}`, launcher state + `friction_dialog_open`, accessors (`current_route`, `pending_pause`, `pause_remaining_secs`, `installed_apps`, `app_policy`, `launcher_config`, `friction_dialog_open`, `set_friction_dialog_open`, `poll_nav_event`, `navigate_to`), lifecycle reconciliation in `new`, `restore_on_launch`, `start_session`, `tick`, `abandon`, `dismiss_completion`, and `OC-L1`–`OC-L8`.
  6. `crates/unscreen-app/src/lib.rs`: Re-export `ViewRoute` / `LaunchOutcome` and update `App()` match arms for `ViewRoute::Home` (temporary stub arms for new routes until S6).
  7. Host unit tests in `crates/unscreen-core/tests/` and `crates/unscreen-app/tests/coordinator_tests.rs` covering `L1`–`L8`, `OC-L1`–`OC-L8`, `saturating_duration_since`, corrupt config boot fallback, and mid-session `BlockedDuringFocus`.

---

## Slice S5: Android Manifest, `MainActivity.kt` Home Lifecycle & JNI Bridge
- **Scope**: `android/`, `crates/unscreen-app/Cargo.toml`, `crates/unscreen-app/src/platform/`, `crates/unscreen-app/tests/manifest_tests.rs`, `scripts/`
- **Deliverables**:
  0. `crates/unscreen-app/Cargo.toml`: Ensure `tokio = { version = "1", features = ["time", "sync", "macros"] }`.
  1. `android/app/src/main/AndroidManifest.xml`:
     - Add `CATEGORY_HOME` and `CATEGORY_DEFAULT` to `MainActivity`.
     - Add `<queries>` intent for `ACTION_MAIN` + `CATEGORY_LAUNCHER`.
     - Preserve zero-network invariant (`INV-03`).
  2. `android/app/src/main/kotlin/com/unscreen/MainActivity.kt`:
     - Declare `private external fun nativeOnHomePressed()` and `private external fun nativeOnBackPressed()`.
     - Override `onNewIntent(intent: Intent)` -> `super.onNewIntent(intent); setIntent(intent); nativeOnHomePressed()`.
     - Replace `moveTaskToBack(true)` in `onBackPressed()` with `nativeOnBackPressed()`.
  3. `crates/unscreen-app/src/platform/android.rs`:
     - Maintain a static `Mutex<VecDeque<LauncherNavEvent>>` (capped at 64 entries, dropping oldest on overflow; all locks recovered via `.lock().unwrap_or_else(|e| e.into_inner())`) and `pub fn nav_notify() -> &'static tokio::sync::Notify`.
     - Export `Java_com_unscreen_MainActivity_nativeOnHomePressed` and `Java_com_unscreen_MainActivity_nativeOnBackPressed` pushing `Home` / `Back` and calling `nav_notify().notify_one()`.
     - Update `Java_com_unscreen_MainActivity_nativeSetForeground` to swap `IS_FOREGROUND.swap(is_fg, Ordering::AcqRel)` and push `Resume` / `Pause` + `notify_one()` only when `prev != is_fg`.
     - Implement `PlatformServices::list_installed_apps`, `launch_app`, and `poll_nav_event` on `AndroidPlatformServices`:
       - `list_installed_apps`: `Intent("android.intent.action.MAIN")` + `addCategory("android.intent.category.LAUNCHER")` -> `PackageManager.queryIntentActivities(Intent, int)` (`"(Landroid/content/Intent;I)Ljava/util/List;"`). Wrap **each** `ResolveInfo` iteration in `local_env.with_local_frame(16, |iter_env| ...)` with per-entry fault isolation (skipping null/malformed entries). Read `ResolveInfo.activityInfo` (`"Landroid/content/pm/ActivityInfo;"`), `ActivityInfo.packageName` (`"Ljava/lang/String;"`), `ActivityInfo.name` (`"Ljava/lang/String;"`), and `ResolveInfo.loadLabel(PackageManager)` (`"(Landroid/content/pm/PackageManager;)Ljava/lang/CharSequence;"`), calling `CharSequence.toString()` (`"()Ljava/lang/String;"`) before `env.get_string` (falling back to `package_name` if null/empty).
       - `launch_app`: Construct `Intent("android.intent.action.MAIN")`, call `addCategory("android.intent.category.LAUNCHER")`, `ComponentName(String, String)` (`"(Ljava/lang/String;Ljava/lang/String;)V"`), `Intent.setComponent(ComponentName)`, `Intent.addFlags(LAUNCH_FLAGS)` (`const LAUNCH_FLAGS: i32 = 0x10000000 | 0x00200000;`), and `Context.startActivity(Intent)`.
  4. `crates/unscreen-app/src/platform/desktop.rs`, `mod.rs`, `mock.rs`:
     - Implement `list_installed_apps` and `launch_app` on `DesktopPlatformServices` returning sample apps (`Camera`, `Maps`, `Messages`, `Notes`, `Threads`, `X`, `YouTube`).
     - Keep `DesktopMockPlatform` in `platform/mock.rs` as a `pub use` re-export alias of `MockPlatformServices`.
  5. `crates/unscreen-app/tests/manifest_tests.rs`: Assert `CATEGORY_HOME`, `CATEGORY_DEFAULT`, `<queries>`, and zero-network compliance (`INV-03`).
  6. `scripts/verify-apk.sh` & `scripts/smoke-emulator.sh`:
     - Add `llvm-nm` assertions for `Java_com_unscreen_MainActivity_nativeOnHomePressed` and `Java_com_unscreen_MainActivity_nativeOnBackPressed` in `scripts/verify-apk.sh`.
     - Update `scripts/smoke-emulator.sh` to execute `adb shell cmd package set-home-activity com.unscreen/.MainActivity` immediately after `adb install -r -g "$APK_PATH"`, verify resident `KEYCODE_HOME` (`PID` unchanged), and launch `adb shell am start -W -a android.settings.SETTINGS` to background `com.unscreen` under `always_finish_activities=1` for `R6_RESTART`.

---

## Slice S6: Dioxus Pure Text-Only Launcher UI & Deliberate Pause Flow
- **Scope**: `crates/unscreen-app/src/views/`, `crates/unscreen-app/src/lib.rs`
- **Deliverables**:
  1. **Home View (`views/preset_view.rs`)**:
     - `PresetPickerView(pinned_apps: Vec<InstalledApp>, on_select: EventHandler<DurationPreset>, on_launch_app: EventHandler<InstalledApp>, on_open_all_apps: EventHandler<()>, on_open_manage_apps: EventHandler<()>, on_open_history: EventHandler<()>)`.
     - Pure `#000000` OLED black, text-only, keying apps by `"{app.package_name}/{app.activity_name}"`.
  3. **Active Session View (`views/active_view.rs`)**:
     - `ActiveSessionView(remaining_secs: u32, preset: DurationPreset, show_friction_dialog: bool, on_toggle_friction: EventHandler<bool>, on_open_all_apps: EventHandler<()>, on_abandon: EventHandler<()>)`.
  4. **Alphabetical All Apps View (`views/all_apps_view.rs`)**:
     - `AllAppsView(apps: Vec<InstalledApp>, on_launch_app: EventHandler<InstalledApp>, on_back: EventHandler<()>)`, keyed by `"{app.package_name}/{app.activity_name}"`.
  5. **Deliberate Pause View (`views/pause_view.rs`)**:
     - `DeliberatePauseView(app: InstalledApp, remaining_secs: u32, on_confirm: EventHandler<()>, on_cancel: EventHandler<()>)`. `Open <App>` enabled only when `remaining_secs == 0`.
  6. **Manage Apps View (`views/manage_apps_view.rs`)**:
     - `ManageAppsView(apps: Vec<(InstalledApp, AppPolicy)>, on_cycle_policy: EventHandler<InstalledApp>, on_back: EventHandler<()>)`.
     - Cycling order is deterministic: `Normal -> Pinned -> Distracting -> Normal`.
  7. **Module Exports & App Wiring (`views/mod.rs` & `lib.rs`)**:
     - Export `AllAppsView`, `DeliberatePauseView`, `ManageAppsView` in `views/mod.rs` and `lib.rs`.
     - Update `App()` to render by lifecycle priority (`CompletionView` first, else `current_route()`) and maintain a `pause_tick: Signal<u64>` updated by the `use_future` loop when `pending_pause().is_some() && is_foreground()` so `DeliberatePauseView` re-renders smoothly.
     - In `use_future`, refresh `installed_apps` once on initial mount and on `LauncherNavEvent::Resume` (which also invokes `tick(now_secs)` when `active_session().is_some()`), and use `tokio::select!` with `android::nav_notify().notified()` (on Android) to process `Home`, `Back`, `Resume`, and `Pause` immediately.
