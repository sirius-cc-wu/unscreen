# Investigation Report: Post-Resume WebView Freeze on Android (`v0.3.1`)

- **Status:** Root Cause Confirmed (Read-Only Synthesis)
- **Target Version:** `unscreen v0.3.1` (`4ca5550` / verification harness `042ac09`)
- **Affected Surface:** `android-lifecycle-resume` (`ALR-1` 1Hz countdown & `ALR-2` `onclick` interactivity)
- **Stack Scope:** `MainActivity.kt` → `WryActivity.kt` → `wry 0.45.0` → `tao 0.30.8` → `dioxus-desktop 0.6.3` → `dioxus-interpreter-js 0.6.2` → `unscreen-app`

---

## 1. Overview & Observed Device Evidence

On `unscreen v0.3.1`, guarding Dioxus `Signal` writes behind an `is_foreground()` check (`5eda4f9`, `a47c06a`) prevented background `Signal` mutations while the activity was paused, but **did not resolve the post-resume UI freeze on physical Android hardware**.

When an active focus session is backgrounded via the Android Home key (`KEYCODE_HOME`) and then resumed (`am start`), the WebView renders **exactly one** updated frame after `onResume` and then permanently freezes: both the 1Hz countdown display and all DOM `onclick` handlers (`All Apps`, `Quit`) stop updating the screen for the remainder of the process lifetime.

### Device Verification Timeline (USB Phone, PID `32424`, WebView `157.0.8103.40`)

Captured via [verify-device.sh](file:///home/ccwu/Projects/unscreen/scripts/verify-device.sh#L165-L222) (`scripts/verify-device.sh prove-lifecycle`) into `target/verification/artifacts/`:

| Phase | Artifact & Timestamp | Observed Device State |
| :--- | :--- | :--- |
| **1. Pre-Pause (Healthy)** | [lifecycle-before-pause/ui.xml](file:///home/ccwu/Projects/unscreen/target/verification/artifacts/lifecycle-before-pause/ui.xml#L1)<br>`21:33:13` – `21:33:25` | Active 10-minute focus session (`TARGET: 10M`). Countdown ticks normally at 1Hz from `09:54` down to `09:49` prior to backgrounding. |
| **2. Background (`KEYCODE_HOME`)** | [lifecycle-after-resume-1/logcat.txt](file:///home/ccwu/Projects/unscreen/target/verification/artifacts/lifecycle-after-resume-1/logcat.txt#L106-L108)<br>`21:33:25.590` – `21:33:25.617` | `VRI[MainActivity]: visibilityChanged oldVisibility=true newVisibility=false` (`21:33:25.590`). `BLASTBufferQueue: [VRI[MainActivity]#0](f:0,a:1) destructor()` (`21:33:25.616`) and `BufferQueueConsumer` disconnect (`21:33:25.617`). |
| **3. Resume & Single Render (`09:48`)** | [lifecycle-after-resume-1/logcat.txt](file:///home/ccwu/Projects/unscreen/target/verification/artifacts/lifecycle-after-resume-1/logcat.txt#L109-L112)<br>[lifecycle-after-resume-1/ui.xml](file:///home/ccwu/Projects/unscreen/target/verification/artifacts/lifecycle-after-resume-1/ui.xml#L1)<br>`21:33:27.358` – `21:33:27.365` | `am start -W -n com.unscreen/.MainActivity` reconnects `BLASTBufferQueue: [VRI[MainActivity]#1]` at `21:33:27.358`. Exactly **one** post-resume buffer (`mFrameNumber=1`, `graphicBufferId=139260019605525`) is acquired at `21:33:27.365`, painting `09:48` in the WebView DOM. |
| **4. Post-Resume Timer Freeze** | [lifecycle-after-resume-2/ui.xml](file:///home/ccwu/Projects/unscreen/target/verification/artifacts/lifecycle-after-resume-2/ui.xml#L1)<br>`21:33:30+` (+3s wait) | UIAutomator dump still shows `09:48`. Zero additional `BLASTBufferQueue` frames are emitted after `21:33:27.365`. |
| **5. Post-Resume `onclick` Freeze** | [lifecycle-after-resume-tap/ui.xml](file:///home/ccwu/Projects/unscreen/target/verification/artifacts/lifecycle-after-resume-tap/ui.xml#L1)<br>[lifecycle-after-resume-tap/logcat.txt](file:///home/ccwu/Projects/unscreen/target/verification/artifacts/lifecycle-after-resume-tap/logcat.txt#L112-L116)<br>`21:33:32+` | Tapping `"All Apps"` at `(359, 1388)` shifts Android accessibility/input focus onto the `"All Apps"` button (`focused="true"` on the `android.widget.Button` node), proving the Android view and Chromium hit-test thread are alive, but the view never transitions away from `TARGET: 10M` / `09:48`. |

---

## 2. End-to-End Runtime Architecture & Sequence Diagram

### Cross-Layer Responsibilities

1. **Android Host (`MainActivity.kt` & `WryActivity.kt`):**
   - [MainActivity.kt](file:///home/ccwu/Projects/unscreen/android/app/src/main/kotlin/com/unscreen/MainActivity.kt#L39-L55) (`launchMode="singleTask"` in [AndroidManifest.xml](file:///home/ccwu/Projects/unscreen/android/app/src/main/AndroidManifest.xml#L33)) forwards lifecycle transitions both to `super` (`WryActivity`) and to `unscreen-app` via JNI (`nativeSetForeground(boolean)`, `nativeOnHomePressed()`, `nativeOnBackPressed()`).
   - [WryActivity.kt](file:///home/ccwu/Projects/unscreen/android/app/src/main/kotlin/dev/dioxus/main/WryActivity.kt#L17-L84) holds `private lateinit var mWebView: RustWebView` (`L18`) and forwards `onStart`/`onResume`/`onPause`/`onStop` (`L65-L84`) to `tao`'s native JNI functions, **without ever calling `mWebView.onPause()` or `mWebView.onResume()`**.
2. **Custom Protocol Interception (`RustWebViewClient.kt` & `wry::android`):**
   - Dioxus mounts the app at `http://dioxus.index.html/` and uses two internal endpoints ([protocol.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/protocol.rs#L11-L21)):
     - `GET http://dioxus.index.html/__edits`: long-polled by JS to stream binary Sledgehammer DOM mutations from Rust.
     - `POST http://dioxus.index.html/__events`: called via synchronous `XMLHttpRequest` by JS to dispatch DOM events (`onclick`, etc.) to Rust.
   - [RustWebViewClient.kt](file:///home/ccwu/Projects/unscreen/android/app/src/main/kotlin/dev/dioxus/main/RustWebViewClient.kt#L28-L48) intercepts both URLs in `shouldInterceptRequest` (on a Chromium network worker thread) and calls `handleRequest` in [wry-0.45.0/src/android/binding.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/wry-0.45.0/src/android/binding.rs#L101-L171).
   - [wry-0.45.0/src/android/mod.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/wry-0.45.0/src/android/mod.rs#L221-L281) creates a single-shot `std::sync::mpsc::channel()`, passes a `RequestAsyncResponder` to `dioxus-desktop`, and **synchronously blocks the Chromium worker thread on `rx.recv().unwrap()` (`L280`)** until `responder.respond(...)` sends the HTTP response (`L276`).
3. **Event Loop & Waker (`tao::android` & `dioxus-desktop`):**
   - [tao-0.30.8/src/platform_impl/android/ndk_glue.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tao-0.30.8/src/platform_impl/android/ndk_glue.rs#L255-L309) spawns the Rust main thread with a `ThreadLooper` listening to `PIPE[0]` (lifecycle callbacks) and `ForeignLooper::wake()` (user events).
   - When a Dioxus `Signal` or future wakes the VirtualDom, [tao_waker](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/waker.rs#L12-L32) calls `EventLoopProxy::send_event(UserWindowEvent::Poll(id))`, which pushes to a `crossbeam_channel` and calls `self.looper.wake()` ([tao-0.30.8/src/platform_impl/android/mod.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tao-0.30.8/src/platform_impl/android/mod.rs#L398-L402)).
   - [dioxus-desktop-0.6.3/src/launch.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/launch.rs#L27-L108) handles `UserWindowEvent::Poll(id)` (`L40`) by calling `WebviewInstance::poll_vdom()` ([webview.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/webview.rs#L440-L473)), while completely ignoring `Event::Suspended` and `Event::Resumed` (`L27-L38`, `L107`).
4. **Edit Streaming Handshake (`WryQueue` & `native.ts`):**
   - [dioxus-desktop-0.6.3/src/edits.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/edits.rs#L17-L78) coordinates DOM flushes via `WryQueueInner::edits_in_progress`.
   - [dioxus-interpreter-js-0.6.2/src/ts/native.ts](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-interpreter-js-0.6.2/src/ts/native.ts#L370-L392) runs a recursive `waitForRequest()` → `fetch(this.editsPath)` → `rafEdits()` → `requestAnimationFrame()` → `flushQueuedBytes()` → `waitForRequest()` loop.
5. **Application Coordinator & Lifecycle Loop (`unscreen-app`):**
   - [crates/unscreen-app/src/lib.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/lib.rs#L113-L145) runs a `use_future` loop that sleeps 500ms while foregrounded (or awaits `nav_notify().notified()` while backgrounded) and calls `reconcile_nav_wakeup(&mut coordinator, now_secs)` ([coordinator.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/coordinator.rs#L621-L632)).

### Mermaid Sequence Diagram

```mermaid
sequenceDiagram
    autonumber
    participant OS as Android OS / MainActivity
    participant WV as Chromium WebView (native.ts)
    participant WRY as wry::android (shouldInterceptRequest)
    participant WQ as dioxus-desktop (WryQueue / poll_vdom)
    participant APP as unscreen-app (use_future / Coordinator)

    Note over WV,APP: Phase 1: Pre-Pause Steady State (09:54 -> 09:49)
    WV->>WRY: GET http://dioxus.index.html/__edits (waitForRequest)
    WRY->>WQ: WryQueue::handle_request(responder)
    Note over WQ: edit_queue is empty:<br/>edits_in_progress = false<br/>edit_responder = Some(responder)
    APP->>WQ: 500ms tick -> coordinator.write() (09:49) -> tao_waker
    WQ->>WQ: poll_vdom() -> poll_edits_flushed() == Ready
    WQ->>WQ: dom.render_immediate() & send_edits()
    Note over WQ: edits_in_progress = true
    WQ-->>WRY: responder.respond(bytes for "09:49")
    WRY-->>WV: 200 OK (ArrayBuffer)
    WV->>WV: rafEdits() -> requestAnimationFrame -> flushQueuedBytes("09:49")
    WV->>WRY: Next waitForRequest(): GET /__edits

    Note over OS,APP: Phase 2: KEYCODE_HOME -> Background (21:33:25.590)
    OS->>APP: MainActivity.onPause() -> nativeSetForeground(false)
    OS->>OS: WryActivity.onPause()/onStop() (mWebView.onPause NEVER called)<br/>BLASTBufferQueue#0 destructor() (21:33:25.616)

    Note over OS,APP: Phase 3: am start -> Resume & Single Render "09:48" (21:33:27.358)
    OS->>APP: MainActivity.onNewIntent() -> nativeOnHomePressed()
    OS->>OS: BLASTBufferQueue#1 constructor() (21:33:27.358)
    OS->>APP: MainActivity.onResume() -> nativeSetForeground(true) + nav_notify
    APP->>APP: drain_nav_events() -> refresh_installed_apps_if_changed() (sync JNI)<br/>tick() -> coordinator.write() ("09:48")

    alt Sub-case A: "09:48" sent via surviving responder; follow-up fetch/rAF dies
        WQ->>WQ: poll_vdom() -> render_immediate("09:48") -> send_edits()<br/>edits_in_progress = true
        WQ-->>WRY: responder.respond(bytes for "09:48")
        WRY-->>WV: 200 OK ("09:48") -> painted at 21:33:27.365 (mFrameNumber=1)
        WV--xWRY: Follow-up waitForRequest() fetch(__edits) fails/aborts (NO .catch()!)
    else Sub-case B: "09:48" emitted during pause race; rAF flushes on resume after fetch died
        WQ->>WQ: Late send_edits("09:48") sets edits_in_progress = true
        WV->>WV: Pending rAF fires on BLASTBufferQueue#1 reconnect (21:33:27.365) -> paints "09:48"
        WV--xWRY: waitForRequest() fetch(__edits) aborted across surface teardown (NO .catch()!)
    end

    Note over WV,APP: Phase 4: Permanent Deadlock (edits_in_progress == true Forever)
    loop Every 1s Timer Tick (09:47, 09:46, ...)
        APP->>WQ: coordinator.write() -> tao_waker -> UserWindowEvent::Poll
        WQ->>WQ: poll_vdom() -> poll_edits_flushed() sees edits_in_progress == true<br/>Pushes waker & returns early at webview.rs:450!
    end

    Note over OS,APP: Phase 5: User Taps "All Apps" (21:33:32+)
    OS->>WV: Touch tap on "All Apps" button (focused="true")
    WV->>WRY: Sync XHR: POST http://dioxus.index.html/__events (dioxus-data header)
    WRY->>WQ: WebviewEdits::handle_event() -> runtime.handle_event("click")
    WQ->>APP: on_open_all_apps -> coordinator.write().navigate_to(AllApps) -> tao_waker
    WQ-->>WRY: SynchronousEventResponse {"preventDefault": false}
    WRY-->>WV: 200 OK (Sync XHR finishes cleanly; no JS error)
    WQ->>WQ: poll_vdom() wakes on main thread -> poll_edits_flushed() == Pending<br/>Returns early at webview.rs:450! AllApps view NEVER rendered!
```

---

## 3. Exact Root Cause & Contributing Factors

### 3.1 Why `v0.3.1`'s `onPause` Signal-Write Guard Was Necessary but Insufficient

In `v0.3.1` (`5eda4f9`, `a47c06a`), `unscreen-app` added `IS_FOREGROUND` checks in [lib.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/lib.rs#L119-L143) and [coordinator.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/coordinator.rs#L149-L151) to avoid mutating Dioxus `Signal`s while backgrounded.

- **Why it was necessary:** While the activity is stopped (`BLASTBufferQueue` disconnected), Chromium suspends `requestAnimationFrame` callbacks. Any `Signal` write while backgrounded triggers `poll_vdom()` → `send_edits()`, which sets `edits_in_progress = true` and queues mutations that JS cannot flush until `requestAnimationFrame` resumes.
- **Why it was insufficient:** The `dioxus-desktop` ↔ `dioxus-interpreter-js` edit-streaming protocol relies on a fragile, single-in-flight long-poll loop (`GET http://dioxus.index.html/__edits`) with **no error recovery, no lifecycle awareness, and a permanent latch (`edits_in_progress`)**. When that loop breaks across an Android `onPause` → `onStop` → `onStart` → `onResume` transition (or when a race at the `onPause` boundary queues an edit during surface teardown), `edits_in_progress` latches to `true` and can never be cleared from Rust application code.

### 3.2 Primary Root Cause: The `edits_in_progress` Latch in `dioxus-desktop` + Uncaught `waitForRequest()` in `dioxus-interpreter-js`

The permanent freeze is caused by a two-sided protocol deadlock between [dioxus-desktop-0.6.3/src/webview.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/webview.rs#L440-L473), [dioxus-desktop-0.6.3/src/edits.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/edits.rs#L28-L78), and [dioxus-interpreter-js-0.6.2/src/ts/native.ts](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-interpreter-js-0.6.2/src/ts/native.ts#L370-L392):

1. **`poll_vdom()` gates all VirtualDom work and rendering on `edits_in_progress == false`** ([webview.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/webview.rs#L447-L472)):
   ```rust
   let edits_flushed_poll = self.edits.wry_queue.poll_edits_flushed(&mut cx);
   if edits_flushed_poll.is_pending() {
       return;
   }
   ```
   Whenever `WryQueue::send_edits()` ([edits.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/edits.rs#L52-L62)) exports a batch of DOM mutations, it sets `myself.edits_in_progress = true` (`L56`). While `edits_in_progress` is `true`, `poll_edits_flushed()` (`L69-L78`) registers `cx.waker()` in `waiting_for_edits_flushed` and returns `Poll::Pending`, causing `poll_vdom()` to return immediately at `L450`.

2. **Only an incoming `GET /__edits` when `edit_queue` is empty can clear `edits_in_progress`** ([edits.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/edits.rs#L29-L41)):
   ```rust
   pub fn handle_request(&self, responder: wry::RequestAsyncResponder) {
       let mut myself = self.inner.write().unwrap();
       if let Some(bytes) = myself.edit_queue.pop_back() {
           responder.respond(wry::http::Response::new(bytes));
       } else {
           for waker in myself.waiting_for_edits_flushed.drain(..) {
               waker.wake();
           }
           myself.edits_in_progress = false;
           myself.edit_responder = Some(responder);
       }
   }
   ```
   Notice that even if `edit_queue` had queued bytes, popping and responding at `L31-L32` **leaves `edits_in_progress = true`** until the WebView processes those bytes in `requestAnimationFrame` and issues *another* `GET http://dioxus.index.html/__edits` request that hits the `else` branch (`L33-L40`).

3. **`native.ts` has zero `.catch()` or retry on `fetch(this.editsPath)`** ([native.ts](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-interpreter-js-0.6.2/src/ts/native.ts#L370-L392)):
   ```ts
   rafEdits(headless: boolean, bytes: ArrayBuffer) {
     if (headless) {
       this.run_from_bytes(bytes);
       this.waitForRequest(headless);
     } else {
       this.enqueueBytes(bytes);
       requestAnimationFrame(() => {
         this.flushQueuedBytes();
         this.waitForRequest(headless);
       });
     }
   }

   waitForRequest(headless: boolean) {
     fetch(new Request(this.editsPath))
       .then((response) => response.arrayBuffer())
       .then((bytes) => {
         this.rafEdits(headless, bytes);
       });
   }
   ```
   This loop is initiated **only once** in `window.onload` ([protocol.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/protocol.rs#L190-L197)). If `fetch(new Request(this.editsPath))` or `response.arrayBuffer()` rejects, aborts, or stalls across the Android background/foreground surface transition, or if `requestAnimationFrame` is dropped while the `BLASTBufferQueue` surface is torn down (`21:33:25.616`) and recreated (`21:33:27.358`):
   - The frame `09:48` (either flushed by the first post-resume `requestAnimationFrame` at `21:33:27.365` or delivered via the pre-existing `edit_responder`) is painted as `mFrameNumber=1`.
   - The `waitForRequest()` chain terminates silently with an unhandled promise rejection or stalled callback.
   - No further `GET http://dioxus.index.html/__edits` request ever reaches `WryQueue::handle_request()`.
   - `edits_in_progress` remains `true` for the rest of the process lifetime.

4. **Why `onclick` also freezes while touch focus still moves:**
   - When the user taps `"All Apps"`, [native.ts](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-interpreter-js-0.6.2/src/ts/native.ts#L459-L484) (`handleVirtualdomEventSync`) sends a synchronous `POST http://dioxus.index.html/__events` with the event payload in the `dioxus-data` header.
   - [webview.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/webview.rs#L47-L154) (`WebviewEdits::handle_event`) runs **directly on the Chromium `shouldInterceptRequest` worker thread** (acquiring `android_runtime_lock()` at `L85`), invokes `self.runtime.handle_event(...)` (`L150`), executes `coordinator.write().navigate_to(ViewRoute::AllApps)` ([lib.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/lib.rs#L178)), wakes `tao_waker`, and immediately returns `{"preventDefault":false}` to JS (`L55`).
   - However, `handle_event` only mutates the `Signal` and marks the VirtualDom scope dirty; it does **not** diff the VirtualDom or emit DOM edits. Diffing happens on the main thread inside `WebviewInstance::poll_vdom()` ([webview.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/webview.rs#L440-L473)), which immediately hits `if edits_flushed_poll.is_pending() { return; }` at `L449-L451` and exits.

### 3.3 Contributing Factors Across the Stack

| # | Component & Location | Mechanism & Impact |
| :--- | :--- | :--- |
| **CF-1** | **Non-atomic `is_foreground()` check before `Signal` mutation**<br>[lib.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/lib.rs#L133-L143)<br>[coordinator.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/coordinator.rs#L621-L631) | `lib.rs` checks `if coordinator.peek().is_foreground()` at `L133`, then calls `reconcile_nav_wakeup` (`L135`) and `pause_tick.set(current_rem)` (`L140`) without holding the `NAV_EVENTS` lock across the `Signal` write. If `MainActivity.onPause()` calls `nativeSetForeground(false)` ([android.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/platform/android.rs#L82-L105)) on the UI thread between `is_foreground()` (`coordinator.rs:627`) and `host.write_coord(|c| c.tick(now_secs))` (`coordinator.rs:628`), the tick mutates the `Signal` and triggers `send_edits()` (`edits_in_progress = true`) right as the WebView surface is disconnecting. |
| **CF-2** | **`WryActivity.kt` omits `mWebView.onPause()` / `mWebView.onResume()`**<br>[WryActivity.kt](file:///home/ccwu/Projects/unscreen/android/app/src/main/kotlin/dev/dioxus/main/WryActivity.kt#L18-L84) | `WryActivity` declares `private lateinit var mWebView: RustWebView` (`L18`) and overrides `onResume()` (`L70-L73`) and `onPause()` (`L75-L78`) to call JNI `resume()`/`pause()`, never notifying the Android `WebView` of activity pause/resume lifecycle state and keeping `mWebView` `private` so `MainActivity` cannot access it directly. |
| **CF-3** | **`dioxus-desktop` ignores `tao::event::Event::Resumed` & `Event::Suspended`**<br>[launch.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/launch.rs#L27-L108)<br>[tao/android/mod.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tao-0.30.8/src/platform_impl/android/mod.rs#L126-L145) | `tao` delivers `Event::Suspended` on `onPause` and `Event::Resumed` on `onResume`, while `tao`'s `EventLoopProxy::send_event` (`mod.rs:398-402`) continues waking the `ForeignLooper` unconditionally. `dioxus-desktop` drops both lifecycle events into `_ => {}` (`launch.rs:107`), never resetting `edits_in_progress` or re-triggering `window.interpreter.waitForRequest()` on resume. |
| **CF-4** | **`wry::android` blocks Chromium worker threads on `rx.recv().unwrap()`**<br>[wry/src/android/mod.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/wry-0.45.0/src/android/mod.rs#L276-L281) | Every intercepted `GET /__edits` parks a Chromium network worker thread inside JNI `shouldInterceptRequest` on `rx.recv().unwrap()` (`L280`). If Chromium aborts or times out a request on the JS side while `edit_responder` is still held or replaced, the worker thread lifecycle and JS `fetch` state become desynchronized. |
| **CF-5** | **`MainActivity.onNewIntent` queues `Home` before `onResume`**<br>[MainActivity.kt](file:///home/ccwu/Projects/unscreen/android/app/src/main/kotlin/com/unscreen/MainActivity.kt#L39-L55)<br>[android.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/platform/android.rs#L59-L67) | Because `MainActivity` uses `launchMode="singleTask"`, re-launching `MainActivity` invokes `onNewIntent` (`L51-L55`) **before** `onResume` (`L39-L43`), queuing `LauncherNavEvent::Home` while `IS_FOREGROUND == false` ahead of `LauncherNavEvent::Resume`. |
| **CF-6** | **Synchronous JNI `PackageManager` query on the VirtualDom thread during resume**<br>[coordinator.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/coordinator.rs#L566-L582)<br>[android.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/platform/android.rs#L531-L659) | On every `LauncherNavEvent::Resume` (`coordinator.rs:615-617`), `refresh_installed_apps_if_changed` runs `list_installed_apps()` synchronously inside the `use_future` task on the VirtualDom thread, executing `PackageManager.queryIntentActivities` plus per-app `ResolveInfo.loadLabel` JNI calls right in the critical `onResume` wakeup window before `tick()`. |

---

## 4. Recommended Fix Options & Playbook Handoff

Because the root cause spans the boundary between `dioxus-interpreter-js` / `dioxus-desktop` (upstream crates) and `unscreen`'s Android host (`MainActivity.kt` / `WryActivity.kt` / `unscreen-app`), there are two primary architectural fix strategies (which can also be combined for defense-in-depth), plus mandatory `unscreen-app` hygiene fixes.

### Comparison of Primary Fix Options

| Dimension | Option A: Patch Upstream `dioxus-desktop` + `dioxus-interpreter-js` via `[patch.crates-io]` | Option B: Host Lifecycle + JS Recovery Hook via `evaluateJavascript` in `WryActivity` / `MainActivity` |
| :--- | :--- | :--- |
| **Core Mechanism** | 1. Vendor/patch `dioxus-desktop 0.6.3` and `dioxus-interpreter-js 0.6.2` in workspace `[patch.crates-io]`.<br>2. In `dioxus-interpreter-js` (`native.ts` / `native.js` `L386-L392`), add `.catch()` retry backoff and an idempotent `inFlight` guard to `waitForRequest()`.<br>3. In `dioxus-desktop` (`launch.rs` `L27-L38`, `edits.rs` `L29-L78`), handle `tao::event::Event::Resumed` by clearing stale `edits_in_progress`, waking `waiting_for_edits_flushed`, and calling `poll_vdom()`. | 1. Keep upstream `dioxus-*` crates unpatched.<br>2. Expose/forward `mWebView` lifecycle in [WryActivity.kt](file:///home/ccwu/Projects/unscreen/android/app/src/main/kotlin/dev/dioxus/main/WryActivity.kt#L70-L78) (`mWebView.onPause()` / `mWebView.onResume()`).<br>3. On `onResume`, inject an idempotent JS recovery snippet via `mWebView.evaluateJavascript(...)` that patches `window.interpreter.waitForRequest` with an active-request guard + `.catch()` retry and immediately triggers `fetch(window.interpreter.editsPath)` so `WryQueue::handle_request()` clears `edits_in_progress = false` and wakes `waiting_for_edits_flushed`. |
| **Why It Unblocks `edits_in_progress`** | Directly resets `WryQueueInner::edits_in_progress` in Rust on `Event::Resumed` and makes JS `waitForRequest()` self-healing on fetch errors. | Forces a fresh `GET http://dioxus.index.html/__edits` from the WebView on `onResume`. When `WryQueue::handle_request()` ([edits.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/edits.rs#L29-L41)) receives this request (with 1–2 chained requests if `edit_queue` is non-empty), it drains `edit_queue`, sets `edits_in_progress = false` (`L38`), wakes all `waiting_for_edits_flushed` wakers (`L35-L37`), and installs the fresh `edit_responder` (`L39`). |
| **Pros** | - Fixes the protocol state machine directly in Rust (`WryQueue`) and JS (`native.js`).<br>- Can drop stale `edit_responder` cleanly on `Event::Suspended` so Chromium worker threads are not parked across backgrounding. | - Zero Cargo crate vendoring or `[patch.crates-io]` maintenance burden.<br>- Contained entirely within `android/app/src/main/kotlin/...` and `crates/unscreen-app/`.<br>-Note: [WryActivity.kt](file:///home/ccwu/Projects/unscreen/android/app/src/main/kotlin/dev/dioxus/main/WryActivity.kt) is already checked into the repository at `android/app/src/main/kotlin/dev/dioxus/main/WryActivity.kt`. |
| **Cons / Risks** | - Requires maintaining local copies of `dioxus-desktop-0.6.3` (and pre-bundled `native.js` in `dioxus-interpreter-js-0.6.2`) in the repo.<br>- Note: `dioxus-desktop` embeds `SLEDGEHAMMER_JS` (`unified_bindings.rs`), not `NATIVE_JS`, for parts of its bundle—must patch the exact JS string injected by `protocol.rs:181-185`. | - If an old `edit_responder` from before `onPause` is still parked in `WryQueueInner` while `edits_in_progress == false`, a new `GET /__edits` overwrites `edit_responder = Some(responder)`, dropping the old `RequestAsyncResponder` without responding—which would panic the old Chromium worker thread at `rx.recv().unwrap()` ([wry/src/android/mod.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/wry-0.45.0/src/android/mod.rs#L280)) unless guarded! |

> [!CAUTION]
> **Critical Hazard for Option B (`rx.recv().unwrap()` in `wry`):**
> In [wry-0.45.0/src/android/mod.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/wry-0.45.0/src/android/mod.rs#L279-L280), `shouldInterceptRequest` blocks on `rx.recv().unwrap()`. If `WryQueueInner::edit_responder` ([edits.rs](file:///home/ccwu/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-desktop-0.6.3/src/edits.rs#L39)) still holds a live `RequestAsyncResponder` whose `tx` has not been used, overwriting `myself.edit_responder = Some(responder)` drops the previous `RequestAsyncResponder` (and its `tx`), causing `rx.recv().unwrap()` on the previous Chromium worker thread to **panic the process**!
> Therefore, in **Option B**, JS must **not** blindly fire a duplicate `fetch(this.editsPath)` if one is already in flight; instead, JS must wrap `window.interpreter.waitForRequest` so that it tracks whether a `fetch` or `requestAnimationFrame` is currently pending/in-flight, attaches a `.catch()` retry, and on `onResume` / `visibilitychange` re-invokes `flushQueuedBytes()` + `waitForRequest()` **only if** the loop is not currently in-flight (or after a stalled `rAF` is flushed).

### Companion `unscreen-app` Fixes (Required in Both Options)

Regardless of whether Option A or Option B is chosen for the WebView edit-stream recovery, `unscreen-app` should remediate the two application-layer contributing factors:

1. **Make the foreground check + nav wakeup / `Signal` mutation atomic with respect to `nativeSetForeground(false)`** ([platform/android.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/platform/android.rs#L82-L105), [lib.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/lib.rs#L133-L143), [coordinator.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/coordinator.rs#L621-L632)):
   - Prevent `onPause` from racing between `is_foreground()` and `coordinator.write()` / `pause_tick.set()`, so `send_edits()` can never be triggered after `MainActivity.onPause()` begins.
2. **Decouple synchronous JNI `list_installed_apps()` from the VirtualDom thread on `Resume`** ([coordinator.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/coordinator.rs#L566-L582), [platform/android.rs](file:///home/ccwu/Projects/unscreen/crates/unscreen-app/src/platform/android.rs#L531-L659)):
   - Move `PackageManager.queryIntentActivities` + `loadLabel` off the `reconcile_nav_wakeup` critical path (e.g., onto `tokio::task::spawn_blocking`) so the first post-resume timer `tick()` and UI reconciliation execute immediately without blocking the VirtualDom thread for tens of milliseconds of JNI calls.

### Playbook Handoff Checklist

1. **Select Strategy:** Decide between **Option B** (JS `waitForRequest` state-tracking + `rAF`/fetch recovery hook via `WryActivity`/`MainActivity` + `mWebView.onPause()`/`onResume()`, avoiding crate patches while respecting the single-in-flight `edit_responder` invariant) vs. **Option A** (`[patch.crates-io]` on `dioxus-desktop` + `dioxus-interpreter-js`).
2. **Implement Companion Fixes:** Close the non-atomic `is_foreground()` write window in `lib.rs`/`coordinator.rs` and offload `list_installed_apps()` from the synchronous resume wakeup path.
3. **Verify on Physical USB Device:** Run `scripts/verify-device.sh prove-lifecycle` and confirm:
   - `ALR-1`: Post-resume timer ticks across multiple seconds (`t_after1 != t_after2`).
   - `ALR-2`: Post-resume `cmd_tap_text "All Apps"` transitions the DOM away from `ActiveSessionView` (`TARGET: 10M` no longer present in `lifecycle-after-resume-tap/ui.xml`).
