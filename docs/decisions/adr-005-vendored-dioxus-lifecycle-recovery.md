---
type: "ADR"
id: "ADR-005"
title: "Vendored `dioxus-desktop` Lifecycle Recovery & `MainActivity` WebView Forwarding"
status: "proposed"
date: "2026-11-16"
---

# ADR-005: Vendored `dioxus-desktop` Lifecycle Recovery & `MainActivity` WebView Forwarding

## Context
Live USB device testing (`v0.3.1`, [`scripts/verify-device.sh prove-lifecycle`](../../scripts/verify-device.sh)) and the investigation report ([post-resume-webview-freeze.md](../architecture/investigations/post-resume-webview-freeze.md)) established that `MainActivity.onPause()` foreground gating alone does not prevent the post-resume WebView freeze on Android:

1. **Permanent `WryQueueInner::edits_in_progress` Latch (`dioxus-desktop 0.6.3`):** `WebviewInstance::poll_vdom()` returns early whenever `edits_in_progress == true` (`webview.rs:448-451`). Only `WryQueue::handle_request()` receiving `GET http://dioxus.index.html/__edits` when `edit_queue` is empty resets `edits_in_progress = false` (`edits.rs:33-40`).
2. **Uncaught JS Edit-Poll Loop (`dioxus-interpreter-js 0.6.2`):** `NativeInterpreter.waitForRequest()` (`native.ts:386-392`) has no `.catch()` retry, no in-flight request guard, and no `requestAnimationFrame` stall fallback across Android surface teardown/reconnection (`BLASTBufferQueue`).
3. **`wry::android` `rx.recv().unwrap()` Panic Hazard:** `wry-0.45.0/src/android/mod.rs:279-280` blocks a Chromium worker thread on `rx.recv().unwrap()`. Overwriting or dropping a live `WryQueueInner::edit_responder` without calling `responder.respond(...)` drops `tx` and panics the process.
4. **Ignored Lifecycle & `ALooper` Coalescing (`dioxus-desktop` / `tao`):** `dioxus-desktop/src/launch.rs` ignores `tao::event::Event::Suspended` and `Event::Resumed`, and `tao` only drains `EventLoopProxy` events in `EventSource::User` (not `EventSource::Callback` or `EventSource::InputQueue`), risking a stranded `UserWindowEvent::Poll` when `VirtualDom.rx`'s `AtomicWaker` is disarmed.
5. **Missing WebView Lifecycle Forwarding (`MainActivity.kt`):** Auto-generated `WryActivity.kt` never calls `WebView.onPause()` / `WebView.onResume()`.

## Decision
Adopt a **single-crate vendored `[patch.crates-io]` boundary** (`vendor/dioxus-desktop`) paired with **application-layer lifecycle forwarding** (`MainActivity.kt` `WebView.onPause()`/`onResume()` + state-transition ordering in `coordinator.rs`), structured around four invariants:

1. **Minimal Vendored Patch Boundary (`vendor/dioxus-desktop` only):**
   - Vendor `dioxus-desktop 0.6.3` → `vendor/dioxus-desktop/` (excluded from `[workspace].members` in `Cargo.toml` and wired via `[patch.crates-io]`).
   - Do **not** vendor `dioxus-interpreter-js` (avoiding dual `native.ts`/`native.js` maintenance); install the `NativeInterpreter.prototype` recovery overrides directly in `vendor/dioxus-desktop/src/protocol.rs` (`module_loader`, inside the existing `<script type="module">` block).
   - Replace `lazy-js-bundle` in `vendor/dioxus-desktop/build.rs` with `cargo:rerun-if-changed=src/js/native_eval.js` and remove `[build-dependencies.lazy-js-bundle]` from `vendor/dioxus-desktop/Cargo.toml` so CI never requires `bun`.
   - **Exit Criteria:** Remove `vendor/dioxus-desktop` and `[patch.crates-io]` once upgrading to a Dioxus release with native Android lifecycle recovery.

2. **`wry` `RequestAsyncResponder` Non-Drop, Quiescent-Suspend & Flush-Before-Effects Invariants (`WryQueue`):**
   - Every code path that replaces, rejects while suspended, exports while suspended, drains, or drops a parked responder (`handle_request`, `send_edits`, `handle_suspended`, `handle_resumed`, `poll_edits_flushed` stall watchdog, `Drop for WryQueueInner`) **must** respond with an empty `200 OK` (`respond_noop`) instead of dropping the responder silently.
   - While `WryQueueInner::suspended == true`, `handle_request` **must not** pop `edit_queue` or park a new responder (immediately returning `respond_noop`).
   - `WryQueue::handle_suspended()`, `handle_resumed()`, and `poll_edits_flushed()` **must never** clear `edit_queue`, and `edits_in_progress` **must only** be cleared to `false` when `edit_queue.is_empty()` (preserving incremental Dioxus DOM diff ordering and flush-before-effects).

3. **Preemptible Lifecycle-Aware Recovery (`dioxus-desktop` + `MainActivity.kt`):**
   - In `NativeInterpreter` overrides (`protocol.rs`): short-circuit `0`-byte `respond_noop` responses before DOM mutation decoding; guard `waitForRequest` against duplicate in-flight `GET /__edits` requests while never discarding non-empty mutation payloads; add `.catch()` exponential backoff retry and `requestAnimationFrame` fallback timer; expose a readiness-gated `handleResume(force)` hook that only aborts stale/pre-hidden requests.
   - In `dioxus-desktop` (`launch.rs`, `app.rs`, `webview.rs`, `edits.rs`): track `initialized: bool` on `WebviewInstance` (skipping JS kick and VDOM polling until `App::handle_initialize_msg` completes); track `suspended: bool` in `WryQueueInner`; always update `WryQueueInner::suspended` on `Event::Suspended` / `Event::Resumed` regardless of `initialized`; handle `WindowEvent::Focused(true)` without clobbering fresh post-resume edits; poll initialized, non-suspended webviews on `#[cfg(target_os = "android")] Event::MainEventsCleared` (preventing `tao` `ALooper_pollAll` `Callback`/`InputQueue` coalescing from stranding `UserWindowEvent::Poll`); and enforce a 2-second foreground stall watchdog in `poll_edits_flushed`.
   - In `MainActivity.kt`: capture `WebView` via `override fun onWebViewCreate(webView: WebView)` (without editing auto-generated `WryActivity.kt`); in `onResume()`, set `MainActivity.IS_FOREGROUNDED = true` and call `nativeSetForeground(true)` (updating Rust `android::IS_FOREGROUND = true` and enqueuing `LauncherNavEvent::Resume` in `crates/unscreen-app/src/platform/android.rs`) **before** `super.onResume()`, and call `webViewRef?.onResume()` **after** `super.onResume()` so `WryActivity.onResume()` writes `ndk_glue::Event::Resume` (`-> tao::event::Event::Resumed`) before Chromium resumes.

4. **Post-Tick State-Transition Ordering (`coordinator.rs`):**
   - In `reconcile_nav_wakeup`, execute `c.tick(now_secs)` **before** `refresh_installed_apps_if_changed(host)` (deferred from `drain_nav_events`), ordering coordinator state transitions synchronously before `PackageManager` JNI scans while preserving deterministic unit-test execution in `coordinator_tests.rs`.

## Consequences
- **Positive:** Fixes the protocol latch, `wry` `rx.recv().unwrap()` panic, and `ALooper` wake coalescing at the source with a single vendored crate; avoids `dioxus-interpreter-js` dual-file maintenance and unnecessary extra foreground-lock/background-cache complexity; zero new CI dependencies; verified end-to-end on physical Android hardware via `scripts/verify-device.sh prove-lifecycle`.
- **Negative:** Adds ~250 KB of vendored source under `vendor/dioxus-desktop/` until upstream Dioxus is upgraded.
