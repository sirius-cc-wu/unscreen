<div align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="Unscreen Icon" />
  <h1>Unscreen</h1>
  <p><strong>Focus timer app with zero distractions, zero gamification, zero network access, and pure offline privacy.</strong></p>
</div>

Inspired by Forest's simplicity, but strictly:
- **NO Gamification**: No virtual trees, coins, levels, or streaks.
- **NO Distractions**: Full-screen pure OLED black countdown.
- **NO Pomodoro Prescriptions**: Only single-tap user-selected discrete durations (`10m`, `20m`, `30m`, `45m`, `60m`, `90m`, `120m`).
- **NO Internet Permission (`INV-03`)**: Air-gapped privacy. Zero network permissions, zero telemetry, zero cloud sync.
- **Gentle Friction**: Calm confirmation modal before early exit to prevent accidental impulse abandonment.
- **Resilient Alarm Architecture (`INV-04`, `INV-05`)**: Uses Android exact alarms (`setExactAndAllowWhileIdle`) to reliably wake up in Doze mode, with single-source storage state reconciliation on launch or resume.

---

## Architecture

Unscreen follows a lean 2-crate Hexagonal Architecture implemented in Rust and Dioxus:

* **`crates/unscreen-core`**:
  - Pure Rust domain models (`FocusSession`, `DurationPreset`, `SessionLog`, `DailySummary`).
  - Monotonic remaining time software clamping math (`INV-01`), immune to backward calendar jumps or NTP time changes.
  - Atomic `JsonStore` persistence (`INV-02`) with POSIX tempfile rename and `fsync`.
  - Abstract `PlatformServices` port trait for alarms, notifications, and haptics.
* **`crates/unscreen-app`**:
  - Dioxus reactive UI presentation views (`PresetPickerView`, `ActiveSessionView`, `CompletionView`, `HistoryView`, `FrictionDialog`).
  - `SessionCoordinator` application coordinator managing state transitions and alarm scheduling with automatic rollback.
  - Desktop runner with mobile portrait viewport (`390x844`).
  - Android JNI platform bindings and lifecycle receiver.
* **`android/`**:
  - Android application project (`compileSdk = 34`, `minSdk = 26`).
  - `MainActivity.java`: Extends `NativeActivity` and tracks foreground lifecycle (`IS_FOREGROUNDED`).
  - `CompletionAlarmReceiver.java`: Sensory-only alert in Doze mode (chime, vibration, heads-up notification) with live foreground suppression.
  - Air-gapped `AndroidManifest.xml` with zero network permissions.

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

---

## Specifications & Verification

All design decisions and qualification reports live in `docs/`:
- [BDD Requirements](docs/requirements/unscreen.md)
- [ADR-001 Cross-Platform Architecture](docs/decisions/adr-001-cross-platform-architecture.md)
- [Larman System Contracts](docs/contracts/unscreen.md)
- [Execution Slices](docs/execution/unscreen.md)
- [Gate 1 Goldfish Spec Review](docs/verification/gate1_review_report.md)
- [Gate 2 Slice S1 Qualification](docs/verification/qualification-s1.md)
- [Gate 2 Slice S2 Qualification](docs/verification/qualification-s2.md)
- [Gate 2 Slice S3 Qualification](docs/verification/qualification-s3.md)

---

## License

Apache-2.0
