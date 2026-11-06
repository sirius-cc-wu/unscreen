---
type: "Decision"
title: "ADR-001: 2-Crate Lean Hexagonal Architecture for Cross-Platform Rust and Dioxus"
description: "Decouple domain state and wall-clock timer logic into a pure Rust core, isolating Dioxus UI presentation and mobile platform lifecycle adapters (Android/iOS) into an application crate"
status: "accepted (partially superseded by ADR-002)"
generated:
  by: "eg-think"
  at: "2026-11-05T23:12:30+08:00"
verified:
  by: "eg-resolve"
  at: "2026-11-05T23:46:00+08:00"
tags: [adr, architecture, rust, dioxus, cross-platform, hexagonal]
---

# ADR-001: 2-Crate Lean Hexagonal Architecture for Cross-Platform Rust and Dioxus

## Context & Problem Statement
The operator requires a minimalist, zero-ad, distraction-free focus timer app ("Unscreen") targeted initially at Android, with explicit requirements to port cleanly to iOS (iPhone) and desktop without rewriting domain behavior.

Mobile operating systems (Android Doze, iOS Background App Refresh) aggressively freeze UI runtimes and background threads when the screen is turned off. Dioxus Mobile operates primarily via an embedded WebView (`wry`), which is subject to immediate process suspension by the OS during screen sleep. If domain timer logic is coupled to Dioxus component lifecycles or naive in-memory sleep loops, sessions will drift, freeze, or fail to signal completion when the phone is locked.

## Decision Outcome
* **Chosen Architecture**: **2-Crate Lean Hexagonal Workspace**:
  - `crates/unscreen-core`: Pure Rust library containing domain entities (`FocusSession`, `DurationPreset`, `SessionLog`, `DailySummary`), software monotonic clamping math, concrete atomic `JsonStore`, and the abstract `PlatformServices` port trait. Completely decoupled from Dioxus and Android NDK. 100% testable via standard `cargo test` in milliseconds on host machines.
  - `crates/unscreen-app`: Single application crate containing Dioxus UI presentation views (`PresetPickerView`, `ActiveSessionView`, `CompletionView`, `HistoryView`, `FrictionDialog`), `SessionCoordinator`, desktop binary runner (`main.rs`), Android mobile entrypoint (`lib.rs` exporting `pub extern "C" fn main()` for `dev.dioxus.main.WryActivity` via `cdylib`), platform adapters (`src/platform/{android, mock, desktop}.rs`), and `Dioxus.toml`.

## Binding Invariants
These rules are binding across all implementations and cannot be violated by downstream Builders:

1. `INV-01 (Monotonic Clamping & Wall-Clock Domain)`:
   - Session remaining time must NEVER rely on periodic tick counters or thread sleep loops (`tokio::time::sleep`, `thread::sleep`).
   - Inputs to the core state machine are Unix epoch timestamps (`u64`). UI intervals (e.g. 1Hz) drive visual refresh, but remaining time is computed as a deterministic function bounded by duration preset:
     $$R_{\text{raw}} = target\_end\_epoch\_secs.\text{saturating\_sub}(current\_epoch\_secs).\min(preset.\text{as\_seconds}() \text{ as } u64) \text{ as } u32$$
     $$R_{\text{clamped}} = \min(last\_known\_remaining\_secs, R_{\text{raw}})$$
   - Monotonic clamping guarantees remaining seconds never increase during an active session, even if system calendar time changes or steps backward.
   - Abandonment re-evaluates monotonic clamping before deriving elapsed seconds: $\text{elapsed} = preset.\text{as\_seconds}() - R_{\text{clamped}}$.
2. `INV-02 (Core Purity & Injected Storage)`:
   - `crates/unscreen-core` must remain 100% free of Android NDK, JNI, iOS SDK, WebView, or Dioxus dependencies.
   - `JsonStore` in `unscreen-core` accepts a storage directory `PathBuf` injected during initialization.
3. `INV-03 (Zero Network Boundary)`:
   - No crate or manifest in the repository may request or declare network permissions (`android.permission.INTERNET`, socket bindings, HTTP clients).
4. `INV-04 (Alarm Port, Permissions & Sensory Isolation)`:
   - All background alarms and sensory cues must be dispatched through `PlatformServices`.
   - On Android, `AndroidManifest.xml` must declare:
     - `android.permission.USE_EXACT_ALARM`
     - `android.permission.SCHEDULE_EXACT_ALARM` (with `android:maxSdkVersion="32"`)
     - `android.permission.VIBRATE`
     - `android.permission.WAKE_LOCK`
     - `android.permission.POST_NOTIFICATIONS`
   - `AndroidManifest.xml` must register `.MainActivity` and `<receiver android:name=".CompletionAlarmReceiver" android:exported="false" />`. *(Note: ADR-002 supersedes the NativeActivity and android_main clauses of INV-04, replacing NativeActivity with dev.dioxus.main.WryActivity and exporting pub extern "C" fn main()).*
   - Background alarms must be caught by a dedicated native `CompletionAlarmReceiver.java` that acquires a temporary partial `WakeLock`, checks `MainActivity.IS_FOREGROUNDED` (suppressing background chimes if app is foregrounded), triggers haptics and audio chime, and posts a notification. On Android, the native receiver owns the alarm alert, avoiding double sensory triggers.
5. `INV-05 (Crash Recovery & Single-Source Launch Reconciliation)`:
   - Starting a session must register the exact alarm first, and only commit active session snapshot upon alarm scheduling success.
   - Storage state reconciliation is single-sourced in `unscreen-core` upon app launch or foreground resume: if $T_{\text{current}} \ge T_{\text{end}}$, the session is reconciled to `Completed` with `ended_at = target_end`, active snapshot is cleared, and an idempotent entry is appended to history.

## Consequences & Mitigations
* **Positive Consequences**:
  - Full portability: Porting to iOS requires only implementing `PlatformServices` for iOS in `unscreen-app/src/platform/ios.rs` without touching core logic or UI views.
  - Zero crate sprawl: 2 lean crates eliminate cross-crate prop ceremony and dependency friction.
  - Zero clock drift: Sessions are immune to thread suspension, OS Doze mode, and DST/clock tampering.
  - Zero dual-writer race: Background receiver handles sensory alerts only; UI/coordinator handles state transitions cleanly.
