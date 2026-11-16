---
type: "ExecutionPlan"
title: "Scoped Fix: Prevent Dioxus WebView Wedge on Android onPause/onResume"
description: "Eliminate Dioxus Signal writes and send_edits() while Android MainActivity is paused/backgrounded, enforce atomic foreground nav-event gating, and synchronize OC-L5/OC-L9/ADR-004"
status: "draft"
---

# Scoped Fix: Android `onPause` / `onResume` WebView Wedge

## Problem & Root Cause Evidence

On Android (`v0.3.0`, `versionCode 6`), `unscreen` responds to all button taps on a fresh launch, but **permanently stops responding to all WebView `onclick` events** (presets `10m`–`120m`, `All Apps`, `Manage Apps`, `View History`) after a single `onPause` → `onResume` cycle (e.g., screen off/on or switching away and back).

### Verified Mechanism
1. In `dioxus-desktop` `0.6.3`, `WryQueue::send_edits()` sets `edits_in_progress = true` and `WebViewHandler::poll_vdom()` returns early at `poll_edits_flushed()` without polling `self.dom.wait_for_work()` until the WebView acknowledges the edit batch.
2. In [MainActivity.kt](../../android/app/src/main/kotlin/com/unscreen/MainActivity.kt#L45-L49), `onPause()` currently calls `super.onPause()` (`WryActivity.pause()`) *before* `IS_FOREGROUNDED = false` and `nativeSetForeground(false)`.
3. In [android.rs](../../crates/unscreen-app/src/platform/android.rs#L48-L85), `Java_com_unscreen_MainActivity_nativeSetForeground` swaps `IS_FOREGROUND` and calls `push_nav_event(LauncherNavEvent::Pause)`, which unconditionally calls `nav_notify().notify_one()` and wakes the Dioxus `use_future` task.
4. In [lib.rs](../../crates/unscreen-app/src/lib.rs#L34-L56) and [lib.rs](../../crates/unscreen-app/src/lib.rs#L111-L141), `use_future` drains `LauncherNavEvent::Pause` while `!is_foreground()` and unconditionally invokes `coordinator.write().on_pause_lifecycle()`.
5. Calling `coordinator.write()` marks `Signal<SessionCoordinator>` dirty even when `pending_pause` is `None`, triggering `render_immediate()` → `send_edits()` right as Android pauses/hides the WebView (`visibilityChanged oldVisibility=true newVisibility=false`). The paused WebView cannot flush that edit batch, leaving `edits_in_progress = true` and wedging `poll_vdom()` across `onResume()`.

### Foreground State Delegation Chain
`SessionCoordinator::is_foreground(&self)` ([coordinator.rs](../../crates/unscreen-app/src/coordinator.rs#L233-L235)) delegates to `self.platform.is_foreground()` ([ports.rs](../../crates/unscreen-core/src/ports.rs#L58-L60)), which reads `IS_FOREGROUND` ([android.rs](../../crates/unscreen-app/src/platform/android.rs#L31), read at [android.rs](../../crates/unscreen-app/src/platform/android.rs#L476-L478)) on Android (updated by `MainActivity.nativeSetForeground` in [MainActivity.kt](../../android/app/src/main/kotlin/com/unscreen/MainActivity.kt#L39-L49)) and `MockPlatformServices.foreground` ([ports.rs](../../crates/unscreen-core/src/ports.rs#L92), read at [ports.rs](../../crates/unscreen-core/src/ports.rs#L185-L187)) in host tests (updated by `platform.set_foreground(bool)` at [ports.rs](../../crates/unscreen-core/src/ports.rs#L128-L130)).

---

## Scope & Changes

### 1. Android Lifecycle Ordering, Atomic Foreground/Queue Synchronization, and `foreground_epoch`
- **[MainActivity.kt](../../android/app/src/main/kotlin/com/unscreen/MainActivity.kt#L45-L49)**: In `onPause()`, set `IS_FOREGROUNDED = false` and invoke `nativeSetForeground(false)` **before** calling `super.onPause()` so `is_foreground()` is `false` before `WryActivity` pauses.
- **[ports.rs](../../crates/unscreen-core/src/ports.rs#L58-L65)** & **[ports.rs](../../crates/unscreen-core/src/ports.rs#L213-L215)**:
  - Add `fn foreground_epoch(&self) -> u64 { 0 }` and `fn requeue_nav_event(&self, _event: LauncherNavEvent) {}` to `PlatformServices`.
  - In `MockPlatformServices`: track `foreground_epoch: AtomicU64` (incremented in `set_foreground(bool)` whenever `prev != foreground`), implement `foreground_epoch()`, update `MockPlatformServices::poll_nav_event` to return `None` when `!self.is_foreground()`, and implement `requeue_nav_event` via `push_front`.
- **[android.rs](../../crates/unscreen-app/src/platform/android.rs#L31-L85)** & **[android.rs](../../crates/unscreen-app/src/platform/android.rs#L706-L711)**:
  - Keep `Java_com_unscreen_MainActivity_nativeSetForeground` as the **sole** writer of `IS_FOREGROUND` (and `FOREGROUND_EPOCH: AtomicU64`), preserving lifecycle single-source-of-truth for full-screen and multi-window modes.
  - Extract `fn enqueue_nav_event_locked(queue: &mut VecDeque<LauncherNavEvent>, event: LauncherNavEvent)` operating on an already-locked `VecDeque<LauncherNavEvent>` so callers never re-enter `NAV_EVENTS.lock()`.
  - Synchronize `IS_FOREGROUND`, `FOREGROUND_EPOCH`, and `NAV_EVENTS` under `NAV_EVENTS.lock()`, and always drop the `MutexGuard` **before** calling `nav_notify().notify_one()`:
    - In `Java_com_unscreen_MainActivity_nativeSetForeground`, hold `NAV_EVENTS.lock()` while swapping `IS_FOREGROUND`; when `prev != is_fg`, increment `FOREGROUND_EPOCH` and call `enqueue_nav_event_locked(&mut queue, LauncherNavEvent::Resume | Pause)`. Drop the lock, and call `nav_notify().notify_one()` **only** when `is_fg` is `true`.
    - In `push_nav_event(event)`, lock `NAV_EVENTS`, call `enqueue_nav_event_locked(&mut queue, event)`, read `let is_fg = IS_FOREGROUND.load(Ordering::Acquire);`, drop the lock, and call `nav_notify().notify_one()` **only** when `is_fg` is `true` (so `Pause` and background `onNewIntent` `Home` events remain buffered until `onResume()`).
  - In `AndroidPlatformServices::poll_nav_event`, hold `NAV_EVENTS.lock()`, check `if !IS_FOREGROUND.load(Ordering::Acquire) { return None; }`, and otherwise `pop_front()`.
  - Implement `AndroidPlatformServices::foreground_epoch(&self)` (`FOREGROUND_EPOCH.load(Ordering::Acquire)`) and `AndroidPlatformServices::requeue_nav_event(&self, event)` (lock `NAV_EVENTS` and `push_front(event)`).

### 2. Coordinator API Updates ([coordinator.rs](../../crates/unscreen-app/src/coordinator.rs))
- **`PendingDeliberatePause` (`foreground_epoch: u64`)**:
  Record `foreground_epoch: self.platform.foreground_epoch()` inside `PendingDeliberatePause` in `request_app_launch`. In `pause_remaining_secs(&self, now: Instant)`, return `None` if `!self.platform.is_foreground()` or `pending.foreground_epoch != self.platform.foreground_epoch()`.
- **`pub fn poll_nav_event(&self) -> Option<LauncherNavEvent>`** ([coordinator.rs](../../crates/unscreen-app/src/coordinator.rs#L321-L324)):
  Delegate directly to `self.platform.poll_nav_event()` (atomic foreground gating lives inside `PlatformServices::poll_nav_event`). Expose `pub fn requeue_nav_event(&self, event: LauncherNavEvent)` delegating to `self.platform.requeue_nav_event(event)`.
- **`pub fn should_apply_nav_event(&self, event: LauncherNavEvent) -> bool`**:
  Read-only (`&self`) pre-write predicate:
  - `LauncherNavEvent::Home`: `self.current_route != ViewRoute::Home || self.pending_pause.is_some() || self.friction_dialog_open` (matching `reset_navigation_state()` per [`OC-L6`](../contracts/launcher.md#L165-L168), without checking `completed_session`).
  - `LauncherNavEvent::Back`: `self.friction_dialog_open || self.completed_session.is_some() || self.current_route != ViewRoute::Home`.
  - `LauncherNavEvent::Pause`: `self.pending_pause.is_some() || self.current_route == ViewRoute::DeliberatePause` (preserving [`OC-L8`](../contracts/launcher.md#L176-L177) and [`Rule L5`](../requirements/launcher.md#L21)).
  - `LauncherNavEvent::Resume`: `false` (handled via coalesced post-drain flag in `drain_nav_events` per `OC-L9`).
- **`pub fn should_tick(&self, now_secs: u64) -> bool`**:
  Returns `true` iff `self.is_foreground()` is `true`, `self.active_session` exists, and `session.evaluate_tick(now_secs)` would either change `last_known_remaining_secs` or complete the session.
- **`pub struct SortedInstalledApps(Vec<InstalledApp>)`**, **`pub fn query_sorted_installed_apps(&self) -> Result<SortedInstalledApps, CoordinatorError>`**, and **`pub fn apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)`**:
  `query_sorted_installed_apps(&self)` calls `self.platform.list_installed_apps()` without mutating `self` and returns `Ok(SortedInstalledApps(sort_installed_apps(raw_apps)))`. `apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps)` assigns `self.installed_apps = sorted_apps.0` directly without re-sorting, replacing the legacy `refresh_installed_apps(&mut self)` method so `OC-L1` has zero uncalled production paths.
- **Navigation Reconciliation Host & Helpers (`coordinator.rs`)**:
  Define `pub trait NavCoordinatorHost` (`peek_coord`, `write_coord`), `pub fn refresh_installed_apps_if_changed<H: NavCoordinatorHost>`, private `fn handle_nav_event<H: NavCoordinatorHost>`, private `fn drain_nav_events<H: NavCoordinatorHost>`, and `pub fn reconcile_nav_wakeup<H: NavCoordinatorHost>(host: &mut H, now_secs: u64)` in `coordinator.rs` (re-exporting `SortedInstalledApps`, `NavCoordinatorHost`, `refresh_installed_apps_if_changed`, and `reconcile_nav_wakeup` in `lib.rs`).
- **`pub fn confirm_deliberate_pause(&mut self, now: Instant) -> Result<(), CoordinatorError>`** ([coordinator.rs](../../crates/unscreen-app/src/coordinator.rs#L414-L435)):
  1. Preserve `if self.active_session.is_some()` ([coordinator.rs](../../crates/unscreen-app/src/coordinator.rs#L415-L419)) as the **first** guard (`OC-L5`: clears `pending_pause`, sets `current_route = ViewRoute::Home`, returns `Err(CoordinatorError::BlockedDuringFocus)`).
  2. Next, check `if !self.platform.is_foreground() { self.on_pause_lifecycle(); return Err(CoordinatorError::NoPendingPause); }`, and after reading `pending`, check `if pending.foreground_epoch != self.platform.foreground_epoch() { self.on_pause_lifecycle(); return Err(CoordinatorError::NoPendingPause); }` (preventing passive countdown expiration across `onPause` → `onResume` per `OC-L8` / `Rule L5`).
  3. Preserve the existing `OC-L5` fallible launch order: evaluate `now.saturating_duration_since(pending.started_at) < DELIBERATE_PAUSE_DURATION`, invoke `self.platform.launch_app(&pending.app.package_name, &pending.app.activity_name)?` **before** clearing `self.pending_pause = None` and resetting `self.current_route = ViewRoute::Home`.

### 3. Dioxus `use_future` & Single Drain Loop ([lib.rs](../../crates/unscreen-app/src/lib.rs))
- **Dioxus `NavCoordinatorHost` implementation & foreground-guarded refresh**:
  Implement `NavCoordinatorHost` for `Signal<SessionCoordinator>` in `lib.rs` (via `self.peek()` and `self.write()`), and call `refresh_installed_apps_if_changed(&mut coordinator)` on startup and inside `drain_nav_events` on `Resume`. `refresh_installed_apps_if_changed` checks `peek_coord(|c| c.is_foreground())`, calls `query_sorted_installed_apps()`, and invokes `write_coord(|c| c.apply_sorted_installed_apps(new_apps))` **only** if `is_foreground()` is still `true` and `new_apps.as_slice() != c.installed_apps()`.
- **Sleep / wakeup gating ([lib.rs](../../crates/unscreen-app/src/lib.rs#L117-L127))**:
  On Android (`#[cfg(target_os = "android")]`), when `!coordinator.peek().is_foreground()`, await `crate::platform::android::nav_notify().notified().await` directly without arming the 500ms timer; when `is_foreground()`, use `tokio::select!` with `sleep(Duration::from_millis(500))` and `nav_notify().notified()`.
- **Single foreground drain loop (`reconcile_nav_wakeup` in `coordinator.rs`)**:
  - Remove the pre-sleep `drain_nav_events` call in `lib.rs`.
  - `fn handle_nav_event<H: NavCoordinatorHost>(host: &mut H, event: LauncherNavEvent)`:
    Returns early if `!host.peek_coord(|c| c.should_apply_nav_event(event))`. Re-checks `if !host.peek_coord(|c| c.is_foreground())` immediately before `write_coord`: if `!is_foreground()`, calls `host.peek_coord(|c| c.requeue_nav_event(event))` and returns without mutating the `Signal`. Otherwise applies `on_home_pressed()` / `on_back_pressed()` / `on_pause_lifecycle()`.
  - `fn drain_nav_events<H: NavCoordinatorHost>(host: &mut H)`:
    Loops `while let Some(event) = host.peek_coord(|c| c.poll_nav_event())`, tracking `saw_resume |= matches!(event, LauncherNavEvent::Resume)` and calling `handle_nav_event(host, event)` (if `!host.peek_coord(|c| c.is_foreground())`, breaks immediately after `handle_nav_event` requeues). After the queue is drained, if `saw_resume`, calls `refresh_installed_apps_if_changed(host)`.
  - In `reconcile_nav_wakeup(host, now_secs)`, inside `if host.peek_coord(|c| c.is_foreground())`:
    - `drain_nav_events(host);`
    - Re-check `if host.peek_coord(|c| c.is_foreground() && c.should_tick(now_secs))` and call `host.write_coord(|c| c.tick(now_secs))` (coalesced post-drain tick, preventing intra-batch `[Resume, Back]` clobbering of `CompletionView`).
  - In `use_future`, after `reconcile_nav_wakeup(&mut coordinator, now_secs)`, replace `pause_tick` (`Signal<u64>`) with `let mut pause_tick = use_signal(|| Some(5u32));`, re-check `if coordinator.peek().is_foreground()`, and update `pause_tick.set(current_rem)` only when `current_rem.is_some() && current_rem != *pause_tick.peek()`.
  - In `PresetPickerView` and `AllAppsView` `on_launch_app`, when `request_app_launch` transitions to `ViewRoute::DeliberatePause`, set `pause_tick.set(Some(5))` so `ViewRoute::DeliberatePause` reads `pause_tick.read().unwrap_or(5)` directly without redundant `5s` re-renders or double `Instant::now()` evaluation.

### 4. Contract & ADR Synchronization
- **[docs/decisions/adr-004-minimalist-launcher-architecture.md](../decisions/adr-004-minimalist-launcher-architecture.md#L43)**: Pre-existing Stage 3 ADR baseline documenting `IS_FOREGROUND` / `FOREGROUND_EPOCH` / `NAV_EVENTS` synchronization under `NAV_EVENTS.lock()` and foreground-only `nav_notify()` wakeups.
- **[docs/contracts/launcher.md](../contracts/launcher.md#L69-L185)**: Updated `SortedInstalledApps`, `NavCoordinatorHost`, `poll_nav_event`, `OC-L1`, `OC-L5`, and `OC-L9`.

---

## Tests & Verification

### 1. Automated Host Tests ([coordinator_tests.rs](../../crates/unscreen-app/tests/coordinator_tests.rs))
Add tests in [coordinator_tests.rs](../../crates/unscreen-app/tests/coordinator_tests.rs) using `DesktopMockPlatform` with explicit `platform.set_foreground(false)` / `platform.set_foreground(true)`:
1. **`should_apply_nav_event` no-op & active transitions**: returns `false` for `Home` on `Home` (including when `completed_session().is_some()`), `Back` on `Home`, `Pause` when `pending_pause().is_none()`, and `Resume`; returns `true` when state transitions.
2. **Backgrounded `poll_nav_event` gating**: queueing `[LauncherNavEvent::Pause, LauncherNavEvent::Home]` while `platform.set_foreground(false)` leaves `poll_nav_event()` returning `None`; after `platform.set_foreground(true)`, `poll_nav_event()` yields both in FIFO order.
3. **Foreground continuity & `foreground_epoch` in `confirm_deliberate_pause`**: returns `Err(CoordinatorError::BlockedDuringFocus)` when `active_session().is_some()`, returns `Err(CoordinatorError::NoPendingPause)` and clears `pending_pause` when `platform.set_foreground(false)`, and also returns `Err(CoordinatorError::NoPendingPause)` and clears `pending_pause` after `platform.set_foreground(false)` → `platform.set_foreground(true)` (without calling `poll_nav_event()`).
4. **`should_tick` edge detection & foreground guard**: returns `false` when `!is_foreground()`, when no `active_session`, or when `now_secs` does not change `last_known_remaining_secs`, and `true` when `is_foreground()` and `last_known_remaining_secs` changes or the session completes.

Run:
- `cargo test --workspace`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo clippy --target aarch64-linux-android -p unscreen-app --no-default-features --features mobile -- -D warnings`

### 2. Device Verification (Connected Android Device `adb -s SX4LHMB491800667`)
- Build the Android release APK:
  ```bash
  cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release -p unscreen-app --lib --no-default-features --features mobile
  cd android && ./gradlew assembleRelease
  ```
- Install `android/app/build/outputs/apk/release/app-release.apk` via `adb -s SX4LHMB491800667 install -r android/app/build/outputs/apk/release/app-release.apk`.
- Verify `All Apps`, `Manage Apps`, `View History`, and `10m` work on fresh launch.
- Trigger `onPause` → `onResume` (background via `android.settings.SETTINGS` + `KEYCODE_HOME`, and screen off/on).
- Verify `All Apps`, `Manage Apps`, `View History`, and `10m` still respond after `onResume()`.
- Verify a `AppPolicy::Distracting` app's 5-second `DeliberatePauseView` countdown reaches `0s`, enables `"Open {app.label}"`, launches cleanly, and returns to `Home` on Back/Recents.
