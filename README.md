<div align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="Unscreen Icon" />
  <h1>Unscreen</h1>
  <p><strong>Minimalist, air-gapped focus timer and pure text-only OLED Android Home launcher.</strong></p>
</div>

Inspired by Forest's simplicity, built strictly without digital traps:
- **Session-Gated Launching**: Idle Home shows only focus presets (`10m`–`120m`), `Manage Apps`, and `View History`—requiring an active focus commitment before opening apps.
- **Calm Utility Tiers**: During an active session, primary `Work` apps stay one tap away, `Occasional` apps sit inside a collapsible auto-reset drawer, `Normal` apps remain reachable in `All Apps`, and `Distracting` apps are hard-hidden and unlaunchable.
- **Pure Text-Only OLED Black**: Zero app icons, zero wallpapers, zero widgets, zero notification badges, zero gamification, and zero Pomodoro prescriptions.
- **Air-Gapped Privacy (`INV-03`)**: Zero `INTERNET` or network permissions, zero telemetry, zero cloud sync; local policies (`launcher_config.json` with automatic `"Pinned"` → `Work` migration) and session logs use atomic disk persistence (`INV-02`).
- **Gentle Friction & Resilient Alarms (`INV-04`, `INV-05`)**: Calm exit confirmation during focus plus Android exact alarms (`setExactAndAllowWhileIdle`) for reliable Doze wakeup and single-source launch/resume reconciliation.

---

## Architecture

Unscreen follows a lean 2-crate Hexagonal Architecture implemented in Rust and Dioxus:

* **`crates/unscreen-core`**:
  - Pure Rust domain models (`FocusSession`, `DurationPreset`, `SessionLog`, `DailySummary`, `InstalledApp`, `AppPolicy`, `LauncherConfig`).
  - Monotonic remaining time clamping math (`INV-01`), immune to backward calendar jumps or NTP time changes.
  - Zero-dependency Euclidean civil calendar formatting (`ADR-003`) for `"Today"` / `"Yesterday"` / `"YYYY-MM-DD"` history buckets.
  - Atomic `JsonStore` persistence (`active_session.json`, `session_history.json`, `launcher_config.json`) via tempfile rename and `fsync` (`INV-02`).
  - Synchronous `PlatformServices` port trait (`LauncherNavEvent`, installed-app query/launch, alarms, notifications, haptics, audio).
* **`crates/unscreen-app`**:
  - Dioxus reactive UI views (`PresetPickerView`, `ActiveSessionView`, `AllAppsView`, `ManageAppsView`, `CompletionView`, `HistoryView`, `FrictionDialog`).
  - `SessionCoordinator` application coordinator managing session lifecycle, launcher routing, `Occasional` drawer state, and alarm rollback.
  - Desktop runner with mobile portrait viewport (`390x844`).
  - Android JNI platform bindings, `PackageManager` query bridge, and `tokio::sync::Notify` wakeup loop.
* **`vendor/dioxus-desktop`**:
  - Single-crate vendored `dioxus-desktop 0.6.3` patch fixing Android WebView post-resume edit-poll recovery and `ALooper` wakeups (`ADR-005`).
* **`android/`**:
  - Android application project (`compileSdk = 34`, `minSdk = 30`, `targetSdk = 34`).
  - `MainActivity.kt`: Extends Dioxus `WryActivity` as a resident `CATEGORY_HOME` launcher (`singleTask`), forwarding `onNewIntent`, `onBackPressed`, `onPause`/`onResume`, and `WebView` lifecycle events via JNI.
  - `CompletionAlarmReceiver.java`: Sensory-only Doze alarm alert (chime, vibration, notification) with foreground suppression.
  - Air-gapped `AndroidManifest.xml` with `<queries>` for launchable apps and zero network permissions.

---

## Build & Test

### Run Workspace Tests
```bash
cargo test --workspace
```

### Run Linter
```bash
cargo clippy --workspace --all-targets -- -D warnings
```

### Run Desktop App
```bash
cargo run -p unscreen-app
```

### Android Cross-Compilation Check
```bash
cargo clippy --target aarch64-linux-android -p unscreen-app --no-default-features --features mobile -- -D warnings
```

### Build Android APK
```bash
cargo install cargo-ndk
cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release -p unscreen-app --no-default-features --features mobile
cd android && ./gradlew assembleRelease
```
The compiled APK will be located at `android/app/build/outputs/apk/release/app-release.apk`.

### Live Device Verification
With an unlocked Android device or emulator connected over `adb` and Unscreen installed:
```bash
scripts/verify-device.sh doctor
scripts/verify-device.sh prove-lifecycle
```
See the [Glass Surface Map](docs/ui/surface-map/README.md) for mapped UI surfaces and artifact capture details.

---

## Specifications & Verification

All design decisions, specifications, and verification records live in `docs/`:
- **Requirements (Layer 2a)**: [Focus Timer Requirements](docs/requirements/unscreen.md) | [Minimalist Launcher Requirements](docs/requirements/launcher.md)
- **Architecture (Layer 2b)**: [Core Architecture & Contracts](docs/architecture/unscreen.md) | [Wake-Up Alarm Architecture](docs/architecture/wakeup-alarm.md) | [Minimalist Launcher Architecture](docs/architecture/launcher.md) | [Post-Resume Freeze Investigation](docs/architecture/investigations/post-resume-webview-freeze.md)
- **Architecture Decision Records (Layer 3)**:
  - [ADR-001 Cross-Platform Architecture](docs/decisions/adr-001-cross-platform-architecture.md)
  - [ADR-002 Canonical Dioxus Mobile Architecture](docs/decisions/adr-002-canonical-dioxus-mobile-architecture.md)
  - [ADR-003 Zero-Dependency Civil Date Formatting](docs/decisions/adr-003-zero-dependency-civil-date-formatting.md)
  - [ADR-004 Minimalist Text-Only Android Launcher Architecture](docs/decisions/adr-004-minimalist-launcher-architecture.md)
  - [ADR-005 Vendored `dioxus-desktop` Lifecycle Recovery](docs/decisions/adr-005-vendored-dioxus-lifecycle-recovery.md)
  - [ADR-006 Session-Gated App Launching & Work/Occasional Split](docs/decisions/adr-006-session-gated-launcher-and-work-occasional-split.md)
- **Runtime Surface Map**: [Glass Surface Map](docs/ui/surface-map/README.md)
- **Verification & Conformance**:
  - [Launcher Conformance Record (v0.4.1)](docs/verification/conformance-launcher.md)
  - [ADR-005 Post-Resume Qualification](docs/verification/qualification-adr005-post-resume-fix.md)
  - [Gate 1 Goldfish Spec Review](docs/verification/gate1_review_report.md)
  - [Slice S1 Qualification](docs/verification/qualification-s1.md) | [S2](docs/verification/qualification-s2.md) | [S3](docs/verification/qualification-s3.md) | [S4](docs/verification/qualification-s4.md) | [S5](docs/verification/qualification-s5.md) | [S6](docs/verification/qualification-s6.md)

---

## License

Apache-2.0
