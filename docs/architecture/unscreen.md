---
type: "Architecture"
title: "System Behavior Contract: Unscreen Core"
description: "Domain model, ubiquitous language, and system sequence operation contracts for Unscreen Focus App"
status: "accepted"
generated:
  by: "eg-think"
  at: "2026-11-05T23:12:45+08:00"
verified:
  by: "eg-resolve"
  at: "2026-11-05T23:51:00+08:00"
tags: [architecture, contract, ddd, ssd, ubiquitous-language, unscreen]
---

# System Behavior Contract: Unscreen Core

> Consolidated into Layer 2b living architecture from former standalone `docs/contracts/unscreen.md`.

## 1. Domain Model & Ubiquitous Language (Evans DDD)

### Ubiquitous Language Glossary
| Domain Term | Canonical Meaning & Semantic Boundary |
| :--- | :--- |
| `DurationPreset` | Discrete focus duration choices in `ALL`: `FiveMinutes` (300s), `TwentyMinutes` (1200s), `ThirtyMinutes` (1800s), `FortyFiveMinutes` (2700s), `SixtyMinutes` (3600s), `NinetyMinutes` (5400s), `OneHundredTwentyMinutes` (7200s), `SevenHours` (25200s). Legacy `TenMinutes` (600s, `"10m"`) is retained outside `ALL` solely for backward-compatible deserialization of persisted `session_history.json` and `active_session.json`. |
| `FocusSession` | The Aggregate Root representing an individual session from inception through completion or abandonment. |
| `SessionState` | Discrete lifecycle states: `Active`, `Completed`, `Abandoned`. (App `Idle` is the absence of an active session). |
| `GentleFriction` | Mindful speed bump modal in the UI presentation layer intercepting exit/back gestures during an active session, requiring explicit confirmation before abandonment. |
| `ActiveSessionSnapshot` | Durable snapshot of an in-flight session written to `active_session.json` upon start, used to recover state across process death or reboot. |
| `SessionLog` | Immutable historical record appended to `session_history.json` upon session termination (`Completed` or `Abandoned`). |
| `DailySummary` | Aggregated view of total focused minutes and attempt counts for a calendar date. |
| `EpochDay` | Signed integer index (`i64`) of days elapsed relative to Unix Epoch (`1970-01-01 = 0`). Negative values denote days prior to 1970-01-01. |
| `CivilDate` | Gregorian calendar triple `(year: i32, month: u32, day: u32)` with 1-based month and day. |
| `CurrentEpochDay` | Caller-provided anchor `EpochDay` derived from active device wall-clock time and timezone offset via `epoch_secs_to_epoch_day`. |
| `RelativeDateLabel` | Presentation bucket header formatted as `"Today"`, `"Yesterday"`, or ISO `"YYYY-MM-DD"`. |
| `PlatformServices` | Port trait defining abstract hardware operations (exact alarms, haptics, and notifications). |
| `JsonStore` | Concrete atomic storage engine in `unscreen-core` providing atomic reads/writes to local disk. |
| `SessionCoordinator` | Application runtime coordinator in `unscreen-app` wiring UI views, domain core, storage, and platform adapters. |

### Formal Type & Interface Definitions

```rust
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// Milliseconds since Unix epoch for globally unique, sortable session identification
pub type SessionId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DurationPreset {
    FiveMinutes,
    TenMinutes, // legacy serde-only variant (excluded from ALL)
    TwentyMinutes,
    ThirtyMinutes,
    FortyFiveMinutes,
    SixtyMinutes,
    NinetyMinutes,
    OneHundredTwentyMinutes,
    SevenHours,
}

impl DurationPreset {
    pub fn as_seconds(&self) -> u32 {
        match self {
            Self::FiveMinutes => 300,
            Self::TenMinutes => 600,
            Self::TwentyMinutes => 1200,
            Self::ThirtyMinutes => 1800,
            Self::FortyFiveMinutes => 2700,
            Self::SixtyMinutes => 3600,
            Self::NinetyMinutes => 5400,
            Self::OneHundredTwentyMinutes => 7200,
            Self::SevenHours => 25200,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CompletionAlarmMode {
    #[default]
    Gentle,
    WakeUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    Active,
    Completed,
    Abandoned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusSession {
    pub id: SessionId,
    pub preset: DurationPreset,
    pub started_at_epoch_secs: u64,
    pub target_end_epoch_secs: u64,
    pub last_known_remaining_secs: u32,
    pub state: SessionState,
    #[serde(default)]
    pub wake_up_alarm: bool,
}

impl FocusSession {
    pub fn alarm_mode(&self) -> CompletionAlarmMode {
        if self.wake_up_alarm {
            CompletionAlarmMode::WakeUp
        } else {
            CompletionAlarmMode::Gentle
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionLog {
    pub id: SessionId,
    pub preset: DurationPreset,
    pub started_at_epoch_secs: u64,
    pub ended_at_epoch_secs: u64,
    pub planned_secs: u32,
    pub elapsed_secs: u32,
    pub state: SessionState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionTickResult {
    Running { remaining_secs: u32 },
    Completed(SessionLog),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionRestoreResult {
    Idle,
    Resumed(FocusSession),
    CompletedJustNow(SessionLog),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailySummary {
    pub date_epoch_day: i64,
    pub total_completed_minutes: u32,
    pub total_attempts: u32,
}

// In unscreen-core::history (re-exported at crate root)
pub fn epoch_secs_to_epoch_day(epoch_secs: u64, local_timezone_offset_secs: i32) -> i64;
pub fn epoch_day_to_civil_date(epoch_day: i64) -> (i32, u32, u32);
pub fn format_relative_epoch_day(date_epoch_day: i64, current_epoch_day: i64) -> String;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("Alarm scheduling failed: {0}")]
    Alarm(String),
    #[error("Haptic feedback failed: {0}")]
    Haptics(String),
    #[error("Notification error: {0}")]
    Notification(String),
    #[error("Permission denied: {0}")]
    PermissionDenied(String),
}

#[derive(Debug, thiserror::Error)]
pub enum CoordinatorError {
    #[error("Storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("Platform error: {0}")]
    Platform(#[from] PlatformError),
    #[error("Session is already active")]
    AlreadyActive,
}

pub trait PlatformServices: Send + Sync {
    fn schedule_completion_alarm(
        &self,
        session_id: SessionId,
        target_epoch_secs: u64,
        mode: CompletionAlarmMode,
    ) -> Result<(), PlatformError>;
    fn start_wakeup_alarm(&self, _session_id: SessionId) -> Result<(), PlatformError> { Ok(()) }
    fn stop_wakeup_alarm(&self) -> Result<(), PlatformError> { Ok(()) }
    fn ensure_full_screen_intent_permission(&self) {}
    fn cancel_completion_alarm(&self) -> Result<(), PlatformError>;
    fn trigger_haptic(&self) -> Result<(), PlatformError>;
    fn cancel_notification(&self) -> Result<(), PlatformError>;
    fn is_foreground(&self) -> bool { true }
    fn local_timezone_offset_secs(&self, _epoch_secs: u64) -> i32 { 0 }
}

pub struct JsonStore {
    base_dir: PathBuf,
}

impl JsonStore {
    /// Creates or opens a JsonStore rooted at base_dir.
    pub fn new(base_dir: impl Into<PathBuf>) -> Result<Self, StorageError>;
    /// Atomically persists active session snapshot to active_session.json (via temp file rename).
    pub fn save_active(&self, session: &FocusSession) -> Result<(), StorageError>;
    /// Loads active session snapshot. Returns Ok(None) if active_session.json does not exist.
    pub fn load_active(&self) -> Result<Option<FocusSession>, StorageError>;
    /// Deletes active_session.json. Returns Ok(()) if the file does not exist (idempotent).
    pub fn clear_active(&self) -> Result<(), StorageError>;
    /// Appends session log to session_history.json. Idempotent by matching log.id (no duplicates).
    pub fn append_log(&self, log: &SessionLog) -> Result<(), StorageError>;
    /// Reads all session history. Returns Ok(Vec::new()) if session_history.json does not exist. Sorted chronologically descending.
    pub fn get_session_history(&self) -> Result<Vec<SessionLog>, StorageError>;
}

pub struct SessionCoordinator {
    store: JsonStore,
    platform: Arc<dyn PlatformServices>,
    active_session: Option<FocusSession>,
    completed_session: Option<SessionLog>,
}

impl SessionCoordinator {
    pub fn new(store: JsonStore, platform: Arc<dyn PlatformServices>) -> Self;
    pub fn start_session(&mut self, preset: DurationPreset, now_millis: u64) -> Result<FocusSession, CoordinatorError>;
    pub fn tick(&mut self, current_epoch_secs: u64) -> Result<Option<SessionTickResult>, CoordinatorError>;
    pub fn abandon(&mut self, current_epoch_secs: u64) -> Result<Option<SessionLog>, CoordinatorError>;
    pub fn restore_on_launch(&mut self, current_epoch_secs: u64) -> Result<SessionRestoreResult, CoordinatorError>;
    pub fn is_foreground(&self) -> bool;
    pub fn local_timezone_offset_secs(&self, epoch_secs: u64) -> i32;
    pub fn active_session(&self) -> Option<&FocusSession>;
    pub fn completed_session(&self) -> Option<&SessionLog>;
    pub fn load_history(&self) -> Result<Vec<SessionLog>, CoordinatorError>;
    pub fn load_daily_summaries(&self, local_timezone_offset_secs: i32) -> Result<Vec<DailySummary>, CoordinatorError>;
    pub fn dismiss_completion(&mut self) -> Result<(), CoordinatorError>;
}
```

---

## 2. System Sequence Diagrams & Operation Contracts

### Lifecycle Sequence Diagram

```mermaid
sequenceDiagram
    autonumber
    actor User as Operator / UI
    participant App as SessionCoordinator (unscreen-app)
    participant Core as FocusSession (unscreen-core)
    participant Storage as JsonStore (unscreen-core)
    participant AlarmReceiver as Android CompletionAlarmReceiver
    participant Port as PlatformServices Port

    User->>App: start_session(preset, now_millis)
    App->>Port: schedule_completion_alarm(session_id, target_end)
    App->>Core: FocusSession::start(preset, now_millis)
    Core-->>App: FocusSession (Active, target_end)
    App->>Storage: save_active(&session)
    App->>Port: cancel_notification()
    App-->>User: Render ActiveSessionView

    alt Screen Off & Sleeping -> Alarm Fires
        Port->>AlarmReceiver: [OS Alarm Wakeup at target_end]
        Note over AlarmReceiver: Checks IS_FOREGROUNDED flag. If foregrounded, suppresses vibration/notification.
        alt Phone Asleep / In Background
            AlarmReceiver->>AlarmReceiver: Trigger finite USAGE_ALARM vibration & post silent notification (if enabled)
        else App Currently Foregrounded
            Note over AlarmReceiver: Suppress sensory alert (foreground tick owns completion feedback)
        end
        Note over AlarmReceiver: Sensory alerts only. No file I/O in background.
    else User Unlocks / Launches App (Reconciliation)
        User->>App: Launch / Resume
        App->>Storage: load_active()
        Storage-->>App: Some(session)
        App->>Core: session.reconcile_or_resume(current_time)
        alt Completed While Sleeping
            Core-->>App: SessionRestoreResult::CompletedJustNow(log)
            App->>Storage: append_log(&log)
            App->>Storage: clear_active()
            App-->>User: Render CompletionView
        else Still In Flight
            Core-->>App: SessionRestoreResult::Resumed(session)
            App->>Port: schedule_completion_alarm(session.id, target_end)
            App-->>User: Render ActiveSessionView
        end
    else User Dismisses Completion View
        User->>App: dismiss_completion()
        App->>Port: cancel_notification()
        App-->>User: Return to PresetPickerView
    else User Triggers Exit (Gentle Friction)
        User->>App: User requests exit (Back gesture / Quit)
        App-->>User: Display FrictionDialog (in UI)
        alt Keep Focusing
            User->>App: Dismiss Dialog
        else Confirm Abandon
            User->>App: Confirm Abandon
            App->>Core: session.abandon(current_time)
            Core-->>App: SessionLog (Abandoned)
            App->>Port: cancel_completion_alarm()
            App->>Storage: append_log(&log)
            App->>Storage: clear_active()
            App-->>User: Return to PresetPickerView
        end
    end
```

---

### Operation Contract 1: `FocusSession::start(preset: DurationPreset, now_millis: u64) -> FocusSession`
* **Cross-References**: Rule 1 in `docs/requirements/unscreen.md`, `INV-05`
* **Preconditions**:
  - No active session exists.
* **Postconditions**:
  - A new `FocusSession` instance is created with `state = Active` and `id = now_millis`.
  - `started_at_epoch_secs = now_millis / 1000`.
  - `target_end_epoch_secs = started_at_epoch_secs + preset.as_seconds() as u64`.
  - `last_known_remaining_secs = preset.as_seconds()`.

---

### Operation Contract 2: `FocusSession::evaluate_tick(&mut self, current_epoch_secs: u64) -> SessionTickResult`
* **Cross-References**: Rule 2, Rule 4 in `docs/requirements/unscreen.md`, `INV-01`
* **Preconditions**:
  - Session state is `Active`.
* **Postconditions**:
  - If `current_epoch_secs >= target_end_epoch_secs`:
    - `state` transitions to `Completed`.
    - `last_known_remaining_secs = 0`.
    - Returns `SessionTickResult::Completed(SessionLog { id: self.id, preset: self.preset, started_at_epoch_secs: self.started_at_epoch_secs, ended_at_epoch_secs: self.target_end_epoch_secs, planned_secs: self.preset.as_seconds(), elapsed_secs: self.preset.as_seconds(), state: SessionState::Completed })`.
  - Else:
    - Bounded raw calculation: $R_{\text{raw}} = target\_end\_epoch\_secs.\text{saturating\_sub}(current\_epoch\_secs).\min(self.preset.as\_seconds() \text{ as } u64) \text{ as } u32$.
    - Monotonic clamping: $R_{\text{clamped}} = \min(last\_known\_remaining\_secs, R_{\text{raw}})$.
    - `last_known_remaining_secs = R_{\text{clamped}}`.
    - Returns `SessionTickResult::Running { remaining_secs: R_{\text{clamped}} }`.

---

### Operation Contract 3: `FocusSession::reconcile_or_resume(mut self, current_epoch_secs: u64) -> SessionRestoreResult`
* **Cross-References**: Rule 2 (Examples 2.2, 2.3) in `docs/requirements/unscreen.md`, `INV-05`
* **Preconditions**:
  - Reconstructed from active snapshot upon app launch or resume.
* **Postconditions**:
  - If `current_epoch_secs >= self.target_end_epoch_secs`:
    - `self.state = Completed`.
    - Returns `SessionRestoreResult::CompletedJustNow(SessionLog { id: self.id, preset: self.preset, started_at_epoch_secs: self.started_at_epoch_secs, ended_at_epoch_secs: self.target_end_epoch_secs, planned_secs: self.preset.as_seconds(), elapsed_secs: self.preset.as_seconds(), state: SessionState::Completed })`.
  - Else:
    - Evaluates tick via `evaluate_tick(current_epoch_secs)`.
    - Returns `SessionRestoreResult::Resumed(self)`.

---

### Operation Contract 4: `FocusSession::abandon(mut self, current_epoch_secs: u64) -> SessionLog`
* **Cross-References**: Rule 3 in `docs/requirements/unscreen.md`, `INV-01`
* **Preconditions**:
  - Session state is `Active`.
* **Postconditions**:
  - Evaluates monotonic remaining time at abandonment moment:
    $R_{\text{raw}} = target\_end\_epoch\_secs.\text{saturating\_sub}(current\_epoch\_secs).\min(self.preset.as\_seconds() \text{ as } u64) \text{ as } u32$.
    $R_{\text{clamped}} = \min(self.last\_known\_remaining\_secs, R_{\text{raw}})$.
  - Monotonic elapsed time: `elapsed = self.preset.as_seconds().saturating_sub(R_clamped)`.
  - `self.state = Abandoned`.
  - Returns `SessionLog { id: self.id, preset: self.preset, started_at_epoch_secs: self.started_at_epoch_secs, ended_at_epoch_secs: self.started_at_epoch_secs + elapsed as u64, planned_secs: self.preset.as_seconds(), elapsed_secs: elapsed, state: SessionState::Abandoned }`.

---

### Operation Contract 5: `SessionCoordinator::tick(&mut self, current_epoch_secs: u64) -> Result<Option<SessionTickResult>, CoordinatorError>`
* **Cross-References**: Rule 4 in `docs/requirements/unscreen.md`, `INV-04`, `INV-05`
* **Preconditions**:
  - Called periodically by the UI tick loop (1Hz).
* **Postconditions**:
  - If `!self.platform.is_foreground()`: returns `Ok(None)` immediately without mutating session state or clearing `active_session.json` on disk (B-02 background suspension).
  - If `self.active_session` is `None`: returns `Ok(None)`.
  - If `Some(mut session)`:
    - Evaluates `result = session.evaluate_tick(current_epoch_secs)`.
    - If `SessionTickResult::Running { remaining_secs }`:
      - Updates `self.active_session = Some(session)`.
      - Returns `Ok(Some(result))`.
    - If `SessionTickResult::Completed(log)`:
      - Calls `self.platform.cancel_completion_alarm()`.
      - **Stale Resume Rule**:
        - If `current_epoch_secs <= log.ended_at_epoch_secs + 2`: live foreground completion; dispatches `self.platform.trigger_haptic()` for baseline `Gentle` completion (errors logged as warnings; `WakeUp` routing is governed by `docs/architecture/wakeup-alarm.md` `OC-W3`).
        - Else: unfreezing tick $>2\text{s}$ after expiration; sensory alert is suppressed (handled by native alarm receiver while sleeping).
      - Appends `self.store.append_log(&log)` (idempotent).
      - Clears `self.store.clear_active()`.
      - Sets `self.active_session = None` and `self.completed_session = Some(log.clone())`.
      - Returns `Ok(Some(SessionTickResult::Completed(log)))`.

---

### Operation Contract 6: `aggregate_daily_totals(logs: &[SessionLog], local_timezone_offset_secs: i32) -> Vec<DailySummary>`
* **Cross-References**: Rule 5, Example 5.1 in `docs/requirements/unscreen.md`
* **Preconditions**:
  - Logs retrieved from `JsonStore::get_session_history()`.
* **Postconditions**:
  - Groups logs by local calendar date: `date_epoch_day = (started_at_epoch_secs as i64 + local_timezone_offset_secs as i64).div_euclid(86400)`.
  - Sums elapsed minutes for sessions where `state == SessionState::Completed`.
  - Counts total attempts (`Completed` + `Abandoned`).
  - Returns sorted chronologically descending.

---

### Operation Contract 7: `SessionCoordinator::start_session(&mut self, preset: DurationPreset, now_millis: u64) -> Result<FocusSession, CoordinatorError>`
* **Cross-References**: Rule 1 in `docs/requirements/unscreen.md`, `INV-04`, `INV-05`
* **Preconditions**:
  - `self.active_session.is_none()`. If `self.active_session.is_some()`, returns `Err(CoordinatorError::AlreadyActive)`.
* **Postconditions**:
  - Calls `FocusSession::start(preset, now_millis)`.
  - Calls `self.platform.schedule_completion_alarm(session.id, session.target_end_epoch_secs, CompletionAlarmMode::Gentle)?`.
  - Calls `self.store.save_active(&session)`. If persistence fails, automatically rolls back by calling `self.platform.cancel_completion_alarm()` and returns `Err(CoordinatorError::Storage(e))`.
  - Calls `self.platform.cancel_notification()`.
  - Sets `self.active_session = Some(session.clone())`.
  - Sets `self.completed_session = None`.
  - Returns `Ok(session)`.

---

### Operation Contract 8: `SessionCoordinator::restore_on_launch(&mut self, current_epoch_secs: u64) -> Result<SessionRestoreResult, CoordinatorError>`
* **Cross-References**: Rule 2 in `docs/requirements/unscreen.md`, `INV-05`
* **Preconditions**:
  - Invoked upon application launch or lifecycle resume (`onResume`).
* **Postconditions**:
  - Reads active snapshot via `self.store.load_active()?`.
  - If `None`: preserves `self.completed_session` (does not reset if user is currently reviewing completion metrics) and returns `Ok(SessionRestoreResult::Idle)`.
  - If `Some(session)`: evaluates `restore_result = session.reconcile_or_resume(current_epoch_secs)`.
    - If `SessionRestoreResult::CompletedJustNow(log)`:
      - Calls `self.platform.cancel_completion_alarm()`.
      - Calls `self.store.append_log(&log)` and `self.store.clear_active()`.
      - Sets `self.active_session = None`, `self.completed_session = Some(log.clone())`.
      - Returns `Ok(SessionRestoreResult::CompletedJustNow(log))`.
    - If `SessionRestoreResult::Resumed(active_session)`:
      - Reschedules exact alarm via `self.platform.schedule_completion_alarm(active_session.id, active_session.target_end_epoch_secs, active_session.alarm_mode())?` to ensure alarm registration is refreshed following device reboot or OS eviction.
      - Sets `self.active_session = Some(active_session.clone())`.
      - Returns `Ok(SessionRestoreResult::Resumed(active_session))`.

---

### Operation Contract 9: `SessionCoordinator::abandon(&mut self, current_epoch_secs: u64) -> Result<Option<SessionLog>, CoordinatorError>`
* **Cross-References**: Rule 3 in `docs/requirements/unscreen.md`, `INV-01`, `INV-04`
* **Preconditions**:
  - Called upon operator confirmation in Gentle Friction modal.
* **Postconditions**:
  - If `self.active_session.is_none()`: returns `Ok(None)`.
  - If `Some(session)`:
    - Evaluates `log = session.abandon(current_epoch_secs)`.
    - Calls `self.platform.cancel_completion_alarm()`.
    - Calls `self.store.append_log(&log)` and `self.store.clear_active()`.
    - Sets `self.active_session = None`.
    - Returns `Ok(Some(log))`.

---

### Operation Contract 10: `SessionCoordinator::dismiss_completion(&mut self) -> Result<(), CoordinatorError>`
* **Cross-References**: Rule 4 (Example 4.2) in `docs/requirements/unscreen.md`
* **Preconditions**:
  - User taps dismiss / return to preset picker on `CompletionView`.
* **Postconditions**:
  - Calls `self.platform.cancel_notification()`.
  - Sets `self.completed_session = None`.
  - Returns `Ok(())`.

---

### Operation Contract 11: Local Epoch Day Derivation, Civil Date Conversion, and Relative Day Labeling
* **Signatures**:
  - `epoch_secs_to_epoch_day(epoch_secs: u64, local_timezone_offset_secs: i32) -> i64`
  - `epoch_day_to_civil_date(epoch_day: i64) -> (i32, u32, u32)`
  - `format_relative_epoch_day(date_epoch_day: i64, current_epoch_day: i64) -> String`
* **Cross-References**: Rule 5 (Example 5.3) in `docs/requirements/unscreen.md`, `ADR-003` (`INV-01`, `INV-02`, `INV-03`)
* **Preconditions**:
  - `date_epoch_day`: Signed local calendar day index relative to Unix Epoch (`1970-01-01 = 0`, negative values represent dates prior to 1970-01-01).
  - `current_epoch_day`: The current active day index derived via `epoch_secs_to_epoch_day(now_secs, local_timezone_offset_secs)`.
* **Postconditions**:
  - `epoch_secs_to_epoch_day(epoch_secs, local_timezone_offset_secs)`:
    - Calculates signed local epoch seconds: `local_epoch_secs = epoch_secs as i64 + local_timezone_offset_secs as i64`.
    - Evaluates Euclidean day bucket: `local_epoch_secs.div_euclid(86400)`.
    - Serves as the single source of truth for both `aggregate_daily_totals` and caller current day derivation.
  - `epoch_day_to_civil_date(epoch_day)`:
    - Converts signed epoch day into proleptic Gregorian calendar date triple `(year: i32, month: u32, day: u32)` with 1-based month ($[1, 12]$) and day ($[1, 31]$) using Howard Hinnant's public-domain Euclidean civil calendar algorithm.
    - Pure integer arithmetic, zero heap allocation, deterministic across leap years and century boundaries.
  - `format_relative_epoch_day(date_epoch_day, current_epoch_day)`:
    - If `date_epoch_day == current_epoch_day`: returns `"Today"`.
    - If `date_epoch_day == current_epoch_day - 1`: returns `"Yesterday"`.
    - If `date_epoch_day < current_epoch_day - 1` or `date_epoch_day > current_epoch_day`: calls `epoch_day_to_civil_date(date_epoch_day)` and formats as zero-padded ISO date string `format!("{year:04}-{month:02}-{day:02}")`.

