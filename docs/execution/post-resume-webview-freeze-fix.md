---
type: "ExecutionPlan"
title: "Architectural Fix: Post-Resume WebView Freeze via Vendored `dioxus-desktop`"
description: "Implement ADR-005: vendor dioxus-desktop via [patch.crates-io], patch NativeInterpreter in protocol.rs, forward WebView lifecycle in MainActivity.kt, and order post-resume tick before app refresh"
status: "draft"
---

# Execution Plan: Post-Resume WebView Freeze Fix (`ADR-005`)

## Governing References
- [ADR-005: Vendored `dioxus-desktop` Lifecycle Recovery & `MainActivity` WebView Forwarding](../decisions/adr-005-vendored-dioxus-lifecycle-recovery.md)
- [Investigation: Post-Resume WebView Freeze](../architecture/investigations/post-resume-webview-freeze.md)
- [Android Lifecycle Surface Map](../ui/surface-map/android-lifecycle-resume.md) (`ALR-1`: 1Hz countdown survives `onPause`→`onResume`; `ALR-2`: WebView `onclick` remains responsive after `onPause`→`onResume`)

---

## Slice S1: Vendor `dioxus-desktop` & `[patch.crates-io]` Setup (`Cargo.toml`, `vendor/dioxus-desktop/`)

1. Copy clean crate source (excluding `.cargo-ok`, `.cargo_vcs_info.json`, `Cargo.lock`, `Cargo.toml.orig`) from Cargo registry cache:
   - `dioxus-desktop-0.6.3` → `vendor/dioxus-desktop/`
2. Update root `Cargo.toml`:
   - Add `exclude = ["vendor/dioxus-desktop"]` under `[workspace]`.
   - Add `[patch.crates-io]`:
     ```toml
     [patch.crates-io]
     dioxus-desktop = { path = "vendor/dioxus-desktop" }
     ```
3. Remove `[workspace]` and the three upstream `[[test]]` stanzas (`check_eval`, `check_events`, `check_rendering`) from `vendor/dioxus-desktop/Cargo.toml`, remove `[build-dependencies.lazy-js-bundle]`, delete `vendor/dioxus-desktop/headless_tests/`, `vendor/dioxus-desktop/src/ts/native_eval.ts`, `vendor/dioxus-desktop/tsconfig.json`, and `vendor/dioxus-desktop/.vscode/settings.json`, and simplify `vendor/dioxus-desktop/build.rs` (removing `DIOXUS_RELEASE` / `EXAMPLES_TOML`) to:
   ```rust
   fn main() {
       println!("cargo:rerun-if-changed=src/js/native_eval.js");
   }
   ```
   so CI never invokes `bun` or creates a standalone `vendor/dioxus-desktop/Cargo.lock`.
4. Run `cargo update -p dioxus-desktop` to switch `Cargo.lock` to the local path source.

---

## Slice S2: Protocol & Lifecycle Recovery (`vendor/dioxus-desktop`)

### 2.1 `NativeInterpreter.prototype` Recovery Overrides (`vendor/dioxus-desktop/src/protocol.rs`)
In `module_loader` (`protocol.rs:179-198`), inject raw JS inside the existing `<script type="module">` block immediately before `window.interpreter = new NativeInterpreter(...)` (no nested `<script>` tag, no `dioxus-interpreter-js` vendoring), guarded by `if (!NativeInterpreter.prototype.__unscreenPatched)`:
- **Explicit Per-Instance State Initialization:**
  - Set `NativeInterpreter.prototype.__unscreenPatched = true`, `NativeInterpreter.prototype.headless = false`, `NativeInterpreter.prototype.__unscreenInitialized = false`, `NativeInterpreter.prototype.__unscreenRequestInFlight = false`, `NativeInterpreter.prototype.__unscreenRequestSeq = 0`, `NativeInterpreter.prototype.__unscreenAbortController = null`, `NativeInterpreter.prototype.__unscreenParkedBeforeHide = false`, `NativeInterpreter.prototype.__unscreenRequestStartedAt = 0`, `NativeInterpreter.prototype.__unscreenRetryCount = 0`, `NativeInterpreter.prototype.__unscreenRetryTimer = null`, `NativeInterpreter.prototype.__unscreenRafPending = false`, `NativeInterpreter.prototype.__unscreenRafFallbackTimer = null`.
  - After `window.interpreter = new NativeInterpreter(...)`, set `window.interpreter.headless = {headless};`, and inside `window.onload` right after `window.interpreter.initialize(root_element)`, set `window.interpreter.__unscreenInitialized = true;`.
- **0-Byte `respond_noop` Short-Circuit, Non-Dropping Payload Handling & `waitForRequest(headless)`:**
  - Persist `if (typeof headless === "boolean") { this.headless = headless; }`.
  - Cancel any pending `this.__unscreenRetryTimer` (setting it to `null`) on entry.
  - Guard against duplicate `GET /__edits` if `this.__unscreenRequestInFlight` is already `true` (return early).
  - Set `this.__unscreenRequestInFlight = true`, `const seq = ++this.__unscreenRequestSeq;`, `this.__unscreenParkedBeforeHide = (document.visibilityState === "hidden");`, `this.__unscreenRequestStartedAt = performance.now();`, create `const controller = new AbortController(); this.__unscreenAbortController = controller;`, and call `fetch(new Request(this.editsPath), { signal: controller.signal })`.
  - On `.then((response) => response.arrayBuffer())`:
    - If `seq !== this.__unscreenRequestSeq`: **never drop non-empty DOM mutations** — if `bytes && bytes.byteLength > 0`, apply them via `this.enqueueBytes(bytes); if (this.headless) { this.completeFrameFlush(); } else if (!this.__unscreenRafPending) { this.rafEdits(this.headless, null); }`, and then return without mutating `__unscreenRequestInFlight` or spawning a duplicate fetch.
    - Clear `this.__unscreenRequestInFlight = false`, `this.__unscreenAbortController = null`, `this.__unscreenParkedBeforeHide = false`, and reset `this.__unscreenRetryCount = 0`.
    - **If `!bytes || bytes.byteLength === 0`** (the `respond_noop` empty `200 OK` sentinel): **do not** call `rafEdits`, `enqueueBytes`, or `run_from_bytes` (which would throw `RangeError` in `DataView.getUint32`); if `document.visibilityState === "hidden"`, return without re-fetching (deferring to `handleResume()` on resume); otherwise schedule `this.__unscreenRetryTimer = setTimeout(() => { this.__unscreenRetryTimer = null; this.waitForRequest(this.headless); }, 50)` so a pause/stop window cannot ping-pong.
    - Otherwise (`bytes.byteLength > 0`): call `this.rafEdits(this.headless, bytes)`.
  - On `.catch(...)`:
    - If `seq !== this.__unscreenRequestSeq`, return immediately.
    - Clear `this.__unscreenRequestInFlight = false`, `this.__unscreenAbortController = null`, `this.__unscreenParkedBeforeHide = false`.
    - If `document.visibilityState === "hidden"`, return without scheduling a retry timer (deferring to `handleResume()`).
    - Otherwise increment `this.__unscreenRetryCount += 1`, compute `delayMs = Math.min(50 * Math.pow(2, Math.min(this.__unscreenRetryCount - 1, 5)), 1000)`, and schedule `this.__unscreenRetryTimer = setTimeout(() => { this.__unscreenRetryTimer = null; this.waitForRequest(this.headless); }, delayMs)` (canceling any prior `this.__unscreenRetryTimer`).
- **Guarded `enqueueBytes`, `flushQueuedBytes`, `completeFrameFlush`, and `rafEdits(headless, bytes)`:**
  - Replace `NativeInterpreter.prototype.enqueueBytes` and `NativeInterpreter.prototype.flushQueuedBytes` with explicit array-safe bodies:
    - `NativeInterpreter.prototype.enqueueBytes = function(bytes) { if (!bytes || bytes.byteLength === 0) return; if (!Array.isArray(this.queuedBytes)) { this.queuedBytes = []; } this.queuedBytes.push(bytes); };`
    - `NativeInterpreter.prototype.flushQueuedBytes = function() { const byteArray = Array.isArray(this.queuedBytes) ? this.queuedBytes : []; this.queuedBytes = []; for (const bytes of byteArray) { if (bytes && bytes.byteLength > 0) { this.run_from_bytes(bytes); } } };`
  - Define `NativeInterpreter.prototype.completeFrameFlush = function()`:
    - Clear `this.__unscreenRafPending = false` and cancel `this.__unscreenRafFallbackTimer` (setting it to `null`).
    - If `Array.isArray(this.queuedBytes) && this.queuedBytes.length > 0`, run `try { this.flushQueuedBytes(); } finally { this.waitForRequest(this.headless); }`.
  - In `rafEdits(headless, bytes)`:
    - Persist `if (typeof headless === "boolean") { this.headless = headless; }`.
    - Call `this.enqueueBytes(bytes)` unconditionally **before** branching on `if (this.headless)`.
    - If `this.headless`, call `this.completeFrameFlush()` and return.
    - Otherwise, if `!this.__unscreenRafPending`, set `this.__unscreenRafPending = true`, arm `requestAnimationFrame(() => this.completeFrameFlush())`, and arm `this.__unscreenRafFallbackTimer = setTimeout(() => this.completeFrameFlush(), 100)`.
- **`handleResume(force = false)` & Browser Listeners:**
  - Add `NativeInterpreter.prototype.handleResume = function(force = false)`:
    - If `!this.__unscreenInitialized`, return early (do not start edit polling before `window.onload` / `initialize()`).
    - First, abort any stale in-flight request when `this.__unscreenRequestInFlight && (this.__unscreenParkedBeforeHide || (force === true && performance.now() - this.__unscreenRequestStartedAt >= 1500))`: increment `this.__unscreenRequestSeq += 1`, call `this.__unscreenAbortController?.abort()`, reset `this.__unscreenAbortController = null`, `this.__unscreenParkedBeforeHide = false`, and clear `this.__unscreenRequestInFlight = false`.
    - Next, if `this.__unscreenRafPending` or `(Array.isArray(this.queuedBytes) && this.queuedBytes.length > 0)`, call `this.completeFrameFlush()`.
    - Finally, if `!this.__unscreenRequestInFlight`: cancel `this.__unscreenRetryTimer`, reset `this.__unscreenRetryCount = 0`, and call `this.waitForRequest(this.headless)`.
  - Register `document.addEventListener("visibilitychange", ...)`: when `document.visibilityState === "hidden"` and `window.interpreter?.__unscreenRequestInFlight`, set `window.interpreter.__unscreenParkedBeforeHide = true`; when `document.visibilityState === "visible"`, call `window.interpreter?.handleResume?.(true)`.
  - Register `window.addEventListener("focus", ...)` calling `window.interpreter?.handleResume?.(false)`.

### 2.2 `WryQueue`, `WebviewInstance`, `App`, and `launch.rs` (`vendor/dioxus-desktop/src/`)
- **`edits.rs`:**
  - Import `std::time::{Duration, Instant};`.
  - Define `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum EditsFlushStatus { Ready { recovered_stall: bool }, Pending { needs_kick: bool } }`.
  - Define pure Dependency Injection trait (zero `#[cfg(test)]` and zero test-only methods/adapters in `src/`):
    ```rust
    pub trait EditResponder: Send + 'static {
        fn respond(self, response: wry::http::Response<Vec<u8>>);
    }
    ```
    implemented for `wry::RequestAsyncResponder` (test-local `TestResponder` lives in `tests/wry_queue_tests.rs`).
  - Parameterize `pub struct WryQueue<R: EditResponder = wry::RequestAsyncResponder>` (and `WryQueueInner<R: EditResponder>`) with `stall_timeout: Duration` (defaulting to `Duration::from_secs(2)` in `WryQueue::default()`, plus `pub fn with_stall_timeout(stall_timeout: Duration) -> Self` constructing `WryQueueInner` directly without an unused `Default for WryQueueInner`).
  - Define `fn respond_noop<R: EditResponder>(responder: R)` returning `wry::http::Response::new(Vec::new())` (`200 OK`, `0` bytes) so `wry::android`'s `rx.recv().unwrap()` never panics.
  - Recover poisoned `RwLock` / `Mutex` guards via `.unwrap_or_else(|e| e.into_inner())` at all lock sites in `edits.rs`, `webview.rs`, and `app.rs`.
  - Store `edit_responder: Option<R>`, `suspended: bool`, and `edits_sent_at: Option<Instant>` in `WryQueueInner<R>`.
  - Implement `Drop for WryQueueInner<R>` to drain `self.edit_responder.take()` via `respond_noop`.
  - Remove the unused private `fn edits_in_progress(&self) -> bool` (avoiding `dead_code` warnings under `-D warnings`).
  - Keep `pub fn handle_request(&self, responder: R)` (generic over `R: EditResponder`):
    - If `myself.edit_responder.take()` is `Some(prev)`, call `respond_noop(prev)` before proceeding.
    - If `myself.suspended`: immediately call `respond_noop(responder)` and return (never pop `edit_queue` or park a responder while suspended).
    - If `myself.edit_queue.pop_back()` is `Some(bytes)`: set `myself.edits_sent_at = Some(Instant::now())` and `responder.respond(wry::http::Response::new(bytes))`.
    - Else (`edit_queue` is empty): drain and wake `myself.waiting_for_edits_flushed`, set `myself.edits_in_progress = false`, `myself.edits_sent_at = None`, and `myself.edit_responder = Some(responder)`.
  - In `pub fn send_edits(&self)`:
    - Export `serialized_edits = myself.mutation_state.export_memory()`.
    - Set `myself.edits_in_progress = true` and `myself.edits_sent_at = (!myself.suspended).then(Instant::now)`.
    - If `myself.suspended`: release any `if let Some(prev) = myself.edit_responder.take() { respond_noop(prev); }` and call `myself.edit_queue.push_front(serialized_edits)`.
    - Else (`!myself.suspended`): `if let Some(responder) = myself.edit_responder.take() { responder.respond(wry::http::Response::new(serialized_edits)); } else { myself.edit_queue.push_front(serialized_edits); }`.
  - Add `pub fn is_suspended(&self) -> bool` returning `self.inner.read().unwrap_or_else(|e| e.into_inner()).suspended`.
  - Add `pub fn handle_suspended(&self)`:
    - Set `myself.suspended = true`, `myself.edits_sent_at = None`, and release any `myself.edit_responder.take()` via `respond_noop` (leaving `edit_queue` intact).
  - Add `pub fn handle_resumed(&self) -> bool`:
    - Determine `was_suspended = myself.suspended` and `stalled = myself.edits_sent_at.is_some_and(|t| t.elapsed() >= myself.stall_timeout)`.
    - Set `myself.suspended = false`.
    - If `was_suspended || stalled`: release any `myself.edit_responder.take()` via `respond_noop`; if `myself.edit_queue.is_empty()`, drain and wake `myself.waiting_for_edits_flushed`, set `myself.edits_in_progress = false`, `myself.edits_sent_at = None`; if `!myself.edit_queue.is_empty()`, keep `edits_in_progress = true` and set `myself.edits_sent_at = Some(Instant::now())`.
    - Return `was_suspended || stalled`.
  - Update `pub fn poll_edits_flushed(&self, cx: &mut std::task::Context<'_>) -> EditsFlushStatus`:
    - If `!myself.edits_in_progress`, return `EditsFlushStatus::Ready { recovered_stall: false }`.
    - If `!myself.suspended && myself.edits_sent_at.is_some_and(|t| t.elapsed() >= myself.stall_timeout)`:
      - Always release any `myself.edit_responder.take()` via `respond_noop`.
      - If `myself.edit_queue.is_empty()`: drain and wake `myself.waiting_for_edits_flushed`, set `myself.edits_in_progress = false`, `myself.edits_sent_at = None`, and return `EditsFlushStatus::Ready { recovered_stall: true }`.
      - Else (`!myself.edit_queue.is_empty()`): keep `myself.edits_in_progress = true`, reset `myself.edits_sent_at = Some(Instant::now())`, push `cx.waker().clone()` to `myself.waiting_for_edits_flushed`, and return `EditsFlushStatus::Pending { needs_kick: true }`.
    - Otherwise push `cx.waker().clone()` to `waiting_for_edits_flushed` and return `EditsFlushStatus::Pending { needs_kick: false }`.
  - Add integration tests in `vendor/dioxus-desktop/tests/wry_queue_tests.rs` (zero `#[cfg(test)]` in `src/edits.rs`) using a test-local `struct TestResponder(...)` + `WryQueue<TestResponder>::with_stall_timeout(Duration::from_millis(20))`, mutating `MutationState` via `with_mutation_state_mut` and flushing via `send_edits()`, and asserting `AtomicUsize` wake counts when `waiting_for_edits_flushed` drains.
- **`ipc.rs`, `webview.rs`, `app.rs` & `launch.rs`:**
  - In `ipc.rs`: fix `pub(crate) fn method(&self) -> IpcMethod<'_>` (`L69`), and change `UserWindowEvent::Ipc { id: WindowId, msg: IpcMessage }` to unit variant `UserWindowEvent::Ipc` (moving `msg` into `pending_ipcs` without `.clone()` in `webview.rs` and matching `UserWindowEvent::Ipc => app.drain_pending_ipcs()` in `launch.rs`).
  - In `webview.rs`: import `edits::{EditsFlushStatus, WryQueue}`; add `pub(crate) initialized: bool` to `WebviewInstance` (`false` in `new`, `true` in `App::handle_initialize_msg`); add private `fn kick_edit_loop(&self)` (`_ = self.desktop_context.webview.evaluate_script(...)`), `pub(crate) fn handle_suspended(&self)`, and `pub(crate) fn handle_resumed(&self)` (`let should_kick = self.edits.wry_queue.handle_resumed(); if self.initialized && should_kick { self.kick_edit_loop(); }`); guard `poll_vdom(&mut self)` entry with `if !self.initialized || self.edits.wry_queue.is_suspended() { return; }`, matching `EditsFlushStatus`.
  - In `app.rs`: gate `float_all`, `show_devtools`, and `connect_preserve_window_state_handler` with `#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]` (zero dead-code warnings on `aarch64-linux-android`).
  - In `app.rs` & `launch.rs`: add `SharedContext::pending_ipcs` + `pub(crate) fn drain_pending_ipcs(&mut self)`; in `pub(crate) fn handle_initialize_msg(&mut self, id: WindowId)`, guard with `let Some(view) = self.webviews.get_mut(&id) else { return; }; if view.initialized { return; } view.initialized = true;`; add `pub(crate) fn poll_all_vdoms(&mut self)`, `pub(crate) fn handle_suspended(&self)`, `pub(crate) fn handle_resumed(&mut self)`, and `pub(crate) fn handle_window_focused(&mut self, id: WindowId)`; wire `Event::Suspended`, `Event::Resumed`, `WindowEvent::Focused(true)`, and `#[cfg(target_os = "android")] Event::MainEventsCleared => { app.drain_pending_ipcs(); app.poll_all_vdoms(); }`.

---

## Slice S3: `MainActivity.kt` WebView Lifecycle + `coordinator.rs` Post-Tick Resume Ordering

### 3.1 `android/app/src/main/kotlin/com/unscreen/MainActivity.kt`
- Add `import android.webkit.WebView` and `private var webViewRef: WebView? = null`, capturing the WebView in:
  ```kotlin
  override fun onWebViewCreate(webView: WebView) {
      super.onWebViewCreate(webView)
      webViewRef = webView
      if (!IS_FOREGROUNDED) {
          webView.onPause()
      }
  }
  ```
- In `onResume()`: set `MainActivity.IS_FOREGROUNDED = true` and call `nativeSetForeground(true)` (updating Rust `android::IS_FOREGROUND = true` and enqueuing `LauncherNavEvent::Resume` in `crates/unscreen-app/src/platform/android.rs`) **before** `super.onResume()`, and call `webViewRef?.onResume()` **after** `super.onResume()` (so `WryActivity.onResume()` writes `ndk_glue::Event::Resume` (`-> tao::event::Event::Resumed`) before Chromium resumes).
- In `onPause()`: set `MainActivity.IS_FOREGROUNDED = false`, call `nativeSetForeground(false)`, call `webViewRef?.onPause()`, then call `super.onPause()`.

### 3.2 `crates/unscreen-app/src/coordinator.rs` & `crates/unscreen-app/tests/coordinator_tests.rs`
- In `drain_nav_events<H: NavCoordinatorHost>(host: &mut H) -> bool`, preserve the loop body (`saw_resume |= matches!(event, LauncherNavEvent::Resume);`) and return `saw_resume` instead of calling `refresh_installed_apps_if_changed(host)` inline.
- In `reconcile_nav_wakeup<H: NavCoordinatorHost>(host: &mut H, now_secs: u64)`:
  1. `let saw_resume = drain_nav_events(host);`
  2. Run `if host.peek_coord(|c| c.is_foreground() && c.should_tick(now_secs))` preserving `if let Err(err) = host.write_coord(|c| c.tick(now_secs)) { log_unexpected_coordinator_error("tick failed", &err); }` **first**.
  3. Then `if saw_resume { refresh_installed_apps_if_changed(host); }`.
- In `crates/unscreen-app/tests/coordinator_tests.rs`:
  1. Update the peek sequence comments at lines 1070–1071 of `test_oc_l9_mid_drain_backgrounding_requeues_and_breaks_with_zero_writes` to reflect that peek `10` is `reconcile_nav_wakeup post-drain is_foreground && should_tick -> false` and peek `11` is `refresh_installed_apps_if_changed entry is_foreground -> false` (preserving `assert_eq!(host.peek_count.get(), 11)`).
  2. Add an `on_peek_coord: Option<Box<dyn Fn(usize, &SessionCoordinator)>>` hook to `ObservableHost` and add unit test `test_oc_l9_reconcile_nav_wakeup_ticks_before_resume_app_refresh` with an active session (`should_tick(now_secs) == true`), a queued `LauncherNavEvent::Resume`, and a modified installed-apps list, asserting that when `refresh_installed_apps_if_changed` peeks, `c.active_session().unwrap().last_known_remaining_secs` has already been updated by `c.tick(now_secs)`.

---

## Verification Plan
1. `cargo update -p dioxus-desktop` & `cargo tree -p unscreen-app -i dioxus-desktop` (verify local `vendor/dioxus-desktop` resolution).
2. `cargo fmt --check` and `rustfmt --edition 2021 --check vendor/dioxus-desktop/src/edits.rs vendor/dioxus-desktop/tests/wry_queue_tests.rs`
3. `cargo test --workspace` and `cargo test -p dioxus-desktop --test wry_queue_tests`
4. `RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets -- -D warnings` and `RUSTFLAGS="-D warnings" cargo clippy -p dioxus-desktop --all-targets -- -D warnings`
5. `RUSTFLAGS="-D warnings" cargo clippy --target aarch64-linux-android -p unscreen-app --no-default-features --features mobile -- -D warnings` (plus `.github/workflows/ci.yml` updated to run Clippy with `RUSTFLAGS="-D warnings"` and test `vendor/dioxus-desktop`).
6. Build & install Android release APK:
   ```bash
   export WRY_ANDROID_PACKAGE=dev.dioxus.main
   export WRY_ANDROID_LIBRARY=unscreen_app
   export WRY_ANDROID_KOTLIN_FILES_OUT_DIR="$PWD/android/app/src/main/kotlin/dev/dioxus/main"
   cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release -p unscreen-app --lib --no-default-features --features mobile
   (cd android && ./gradlew assembleRelease --stacktrace)
   adb install -r android/app/build/outputs/apk/release/app-release.apk
   scripts/verify-device.sh prove-lifecycle
   ```
   (Verifies `ALR-1` post-resume 1Hz timer ticks and `ALR-2` post-resume `onclick("All Apps")` navigation.)
