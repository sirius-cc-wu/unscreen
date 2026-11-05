---
type: "Execution"
title: "Execution Plan: Unscreen Focus App"
description: "Vertical testable slices and implementation task breakdown for Unscreen Focus App in Rust and Dioxus"
status: "approved"
generated:
  by: "eg-think"
  at: "2026-11-05T23:13:10+08:00"
verified:
  by: "eg-resolve"
  at: "2026-11-05T23:51:00+08:00"
tags: [execution, slices, tasks, unscreen]
---

# Execution Plan: Unscreen Focus App

## Dependency Graph & Ordering Policy
Slices MUST be implemented and merged in strict bottom-up dependency order ($S_1 \to S_2 \to S_3$).

```mermaid
graph TD
    S1["Slice 1: unscreen-core Domain & JsonStore Persistence"] --> S2["Slice 2: unscreen-app Dioxus UI & SessionCoordinator (Desktop Smoke)"]
    S2 --> S3["Slice 3: unscreen-app Android Platform Adapter & Permissions"]
```

---

## Slice S1: `unscreen-core` Domain Models, Monotonic Math & `JsonStore` Persistence
* **Scope**: Implement pure Rust domain logic and atomic storage in `crates/unscreen-core`: `DurationPreset`, `FocusSession` aggregate, monotonic clamping (`INV-01`), monotonic abandonment math, `SessionLog`, `DailySummary`, `aggregate_daily_totals`, `PlatformServices` port trait, and atomic `JsonStore` (`active_session.json` and `session_history.json`).
* **Target Files**:
  - `Cargo.toml` (create root workspace declaring `members = ["crates/unscreen-core"]`)
  - `crates/unscreen-core/Cargo.toml` (create, `serde = { version = "1.0", features = ["derive"] }`, `serde_json = "1.0"`, `thiserror = "1.0"`, `[dev-dependencies] tempfile = "3.0"`)
  - `crates/unscreen-core/src/lib.rs` (create, exports `session::*`, `storage::*`, `ports::*`)
  - `crates/unscreen-core/src/session.rs` (create domain models: `SessionId`, `DurationPreset`, `SessionState`, `FocusSession`, `SessionLog`, `SessionTickResult`, `SessionRestoreResult`, `DailySummary`, `aggregate_daily_totals`)
  - `crates/unscreen-core/src/storage.rs` (create `JsonStore` and `StorageError` with atomic rename)
  - `crates/unscreen-core/src/ports.rs` (create `PlatformServices` trait, `PlatformError`, and `MockPlatformServices`)
  - `crates/unscreen-core/tests/domain_tests.rs` (create)
  - `crates/unscreen-core/tests/storage_tests.rs` (create)
* **Contract Anchors**:
  - Contracts 1, 2, 3, 4, 6 in `docs/contracts/unscreen.md`.
  - Invariants `INV-01`, `INV-02`, `INV-03`.
* **Acceptance Criteria (Automated)**:
  - [ ] **AC-1.1**: Initializing `FocusSession::start(DurationPreset::ThirtyMinutes, 1000000)` sets target end to `2800` and remaining seconds to `1800`.
  - [ ] **AC-1.2**: Simulating backward clock jump at tick does not increase remaining seconds due to monotonic clamping.
  - [ ] **AC-1.3**: `reconcile_or_resume` on an expired session returns `SessionRestoreResult::CompletedJustNow(SessionLog)`; on an in-flight session returns `SessionRestoreResult::Resumed(FocusSession)`.
  - [ ] **AC-1.4**: Monotonic abandonment: `abandon(current_epoch_secs)` re-evaluates clamping against current time before computing elapsed seconds.
  - [ ] **AC-1.5**: `JsonStore` atomically persists and reloads `active_session.json` and idempotent `session_history.json` (deduplicated by `log.id`).
  - [ ] **AC-1.6**: `aggregate_daily_totals` accurately aggregates completed focus minutes and total attempts with Euclidean local timezone offset.
* **Verification Command**:
  ```bash
  cargo test -p unscreen-core
  ```

---

## Slice S2: `unscreen-app` Dioxus UI Presentation & `SessionCoordinator` (Desktop Smoke Runner)
* **Scope**: Implement `crates/unscreen-app` containing Dioxus views (`PresetPickerView`, `ActiveSessionView`, `CompletionView`, `HistoryView`, `FrictionDialog`), `SessionCoordinator` wiring state directly to views, desktop platform runner (`src/main.rs`) with mobile portrait viewport (390x844), desktop mock platform adapter, and `Dioxus.toml`.
* **Target Files**:
  - `Cargo.toml` (modify root workspace to declare `members = ["crates/unscreen-core", "crates/unscreen-app"]`)
  - `crates/unscreen-app/Cargo.toml` (create with features `default = ["desktop"]`, `desktop = ["dioxus/desktop"]`, `mobile = ["dioxus/mobile"]`; dependencies `dioxus = { version = "0.6" }`, `unscreen-core`, `directories = "5.0"`, `thiserror = "1.0"`)
  - `crates/unscreen-app/Dioxus.toml` (create, desktop application packaging schema)
  - `crates/unscreen-app/src/lib.rs` (create, exports views and components)
  - `crates/unscreen-app/src/main.rs` (create desktop runner with mobile portrait window dimensions: 390x844)
  - `crates/unscreen-app/src/coordinator.rs` (create `SessionCoordinator` and `CoordinatorError`)
  - `crates/unscreen-app/src/views/mod.rs` (create)
  - `crates/unscreen-app/src/views/preset_view.rs` (create)
  - `crates/unscreen-app/src/views/active_view.rs` (create)
  - `crates/unscreen-app/src/views/completion_view.rs` (create)
  - `crates/unscreen-app/src/views/history_view.rs` (create)
  - `crates/unscreen-app/src/components/mod.rs` (create)
  - `crates/unscreen-app/src/components/friction_dialog.rs` (create)
  - `crates/unscreen-app/src/platform/mod.rs` (create)
  - `crates/unscreen-app/src/platform/mock.rs` (create desktop mock platform adapter)
  - `crates/unscreen-app/tests/coordinator_tests.rs` (create)
* **Contract Anchors**:
  - Operation Contracts 1–10 in `docs/contracts/unscreen.md`.
  - Rules 1, 2, 3, 4, 5 in `docs/requirements/unscreen.md`.
* **Acceptance Criteria (Automated)**:
  - [ ] **AC-2.1**: `cargo build -p unscreen-app` produces a runnable desktop host binary with portrait mobile dimensions.
  - [ ] **AC-2.2**: `SessionCoordinator` integration test: start session $\to$ tick $\to$ restore active snapshot on simulated restart $\to$ completion $\to$ idempotent history persistence.
  - [ ] **AC-2.3**: Stale resume suppression: unfreezing tick $>2\text{s}$ past expiration suppresses duplicate sensory alerts; foreground zero-crossing triggers audio/haptics.
  - [ ] **AC-2.4**: Tapping quit opens `FrictionDialog` without mutating core session; confirming abandonment cancels pending alarm and returns to preset picker.
* **Verification Command**:
  ```bash
  cargo test -p unscreen-app
  ```

---

## Slice S3: `unscreen-app` Android Platform Adapter, Wakeup & Permissions
* **Scope**: Implement Android platform bindings in `crates/unscreen-app`: native JNI bindings for `AlarmManager.setExactAndAllowWhileIdle()` (using `PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE` for API 31+ compliance), `MainActivity.java` extending `NativeActivity` to manage `IS_FOREGROUNDED`, `CompletionAlarmReceiver.java` (sensory alert in Doze with HIGH importance `NotificationChannel`), `Vibrator`, `RingtoneManager` notification chime, Android storage directory resolution via `ndk-context`, and back-gesture interception hook. Configure `AndroidManifest.xml` registering `.MainActivity`, `.CompletionAlarmReceiver`, and zero `INTERNET` permission.
* **Target Files**:
  - `crates/unscreen-app/Cargo.toml` (modify to add `[lib] crate-type = ["cdylib", "rlib"]`, Android target dependencies `jni = "0.21"`, `android-activity = { version = "0.5", features = ["native-activity"] }`, `ndk-context = "0.1"`)
  - `crates/unscreen-app/src/platform/android.rs` (create JNI bindings for alarm, haptics, audio, back-callback)
  - `android/build.gradle` (create, `compileSdk = 34`, `minSdk = 26`, `targetSdk = 34`)
  - `android/settings.gradle` (create)
  - `android/app/build.gradle` (create)
  - `android/app/src/main/AndroidManifest.xml` (create manifest declaring `.MainActivity` as main NativeActivity, `<receiver android:name=".CompletionAlarmReceiver" android:exported="false" />`, meta-data lib_name "unscreen_app", and permissions)
  - `android/app/src/main/java/com/unscreen/MainActivity.java` (create, extends `android.app.NativeActivity`, maintains `public static volatile boolean IS_FOREGROUNDED` toggled in `onResume` [`true`] and `onPause` [`false`])
  - `android/app/src/main/java/com/unscreen/CompletionAlarmReceiver.java` (create notification channel & sensory alert using `RingtoneManager` notification sound and vibrator pattern; checks `MainActivity.IS_FOREGROUNDED` to suppress alert if app is currently in foreground)
  - `crates/unscreen-app/tests/manifest_tests.rs` (create)
* **Contract Anchors**:
  - ADR-001 Invariants `INV-03`, `INV-04`, `INV-05`.
* **Acceptance Criteria (Automated)**:
  - [ ] **AC-3.1**: `manifest_tests.rs` asserts `AndroidManifest.xml` declares `USE_EXACT_ALARM`, `SCHEDULE_EXACT_ALARM` (`maxSdkVersion="32"`), `VIBRATE`, `WAKE_LOCK`, `POST_NOTIFICATIONS`, registers activity `.MainActivity`, and registers receiver `.CompletionAlarmReceiver` with `exported="false"`.
  - [ ] **AC-3.2**: `manifest_tests.rs` asserts `AndroidManifest.xml` strictly contains NO `android.permission.INTERNET` (`INV-03`).
  - [ ] **AC-3.3**: Host unit test verifies alarm scheduling and cancellation dispatches against the platform interface via mock adapter.
* **Verification Command**:
  ```bash
  cargo test -p unscreen-app --test manifest_tests
  ```
