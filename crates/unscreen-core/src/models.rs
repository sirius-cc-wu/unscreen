//! Core domain models and aggregate state machine for Unscreen Focus App.

use crate::math;
use serde::{Deserialize, Serialize};

/// Milliseconds since Unix epoch for globally unique, sortable session identification.
pub type SessionId = u64;

/// Standardized discrete focus duration presets to eliminate decision fatigue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DurationPreset {
    TenMinutes,
    TwentyMinutes,
    ThirtyMinutes,
    FortyFiveMinutes,
    SixtyMinutes,
    NinetyMinutes,
    OneHundredTwentyMinutes,
}

impl DurationPreset {
    /// All available presets in ascending order of duration.
    pub const ALL: [DurationPreset; 7] = [
        DurationPreset::TenMinutes,
        DurationPreset::TwentyMinutes,
        DurationPreset::ThirtyMinutes,
        DurationPreset::FortyFiveMinutes,
        DurationPreset::SixtyMinutes,
        DurationPreset::NinetyMinutes,
        DurationPreset::OneHundredTwentyMinutes,
    ];

    /// Returns the target duration in seconds for this preset.
    pub fn as_seconds(&self) -> u32 {
        match self {
            Self::TenMinutes => 600,
            Self::TwentyMinutes => 1200,
            Self::ThirtyMinutes => 1800,
            Self::FortyFiveMinutes => 2700,
            Self::SixtyMinutes => 3600,
            Self::NinetyMinutes => 5400,
            Self::OneHundredTwentyMinutes => 7200,
        }
    }

    /// Returns the short label representation (e.g. "10m", "45m", "120m").
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TenMinutes => "10m",
            Self::TwentyMinutes => "20m",
            Self::ThirtyMinutes => "30m",
            Self::FortyFiveMinutes => "45m",
            Self::SixtyMinutes => "60m",
            Self::NinetyMinutes => "90m",
            Self::OneHundredTwentyMinutes => "120m",
        }
    }
}

/// Discrete lifecycle states of a focus session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    Active,
    Completed,
    Abandoned,
}

/// The Aggregate Root representing an individual focus session from start through completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusSession {
    pub id: SessionId,
    pub preset: DurationPreset,
    pub started_at_epoch_secs: u64,
    pub target_end_epoch_secs: u64,
    pub last_known_remaining_secs: u32,
    pub state: SessionState,
}

impl FocusSession {
    /// Operation Contract 1: Starts a new focus session.
    pub fn start(preset: DurationPreset, now_millis: u64) -> Self {
        let started_at_epoch_secs = now_millis / 1000;
        let target_end_epoch_secs = started_at_epoch_secs + preset.as_seconds() as u64;
        let last_known_remaining_secs = preset.as_seconds();
        Self {
            id: now_millis,
            preset,
            started_at_epoch_secs,
            target_end_epoch_secs,
            last_known_remaining_secs,
            state: SessionState::Active,
        }
    }

    /// Operation Contract 2: Evaluates a 1Hz tick or foreground wake event.
    pub fn evaluate_tick(&mut self, current_epoch_secs: u64) -> SessionTickResult {
        if current_epoch_secs >= self.target_end_epoch_secs {
            self.state = SessionState::Completed;
            self.last_known_remaining_secs = 0;
            SessionTickResult::Completed(SessionLog {
                id: self.id,
                preset: self.preset,
                started_at_epoch_secs: self.started_at_epoch_secs,
                ended_at_epoch_secs: self.target_end_epoch_secs,
                planned_secs: self.preset.as_seconds(),
                elapsed_secs: self.preset.as_seconds(),
                state: SessionState::Completed,
            })
        } else {
            let clamped = math::calculate_remaining_secs(
                self.target_end_epoch_secs,
                current_epoch_secs,
                self.preset.as_seconds(),
                self.last_known_remaining_secs,
            );
            self.last_known_remaining_secs = clamped;
            SessionTickResult::Running {
                remaining_secs: clamped,
            }
        }
    }

    /// Operation Contract 3: Reconciles active session state upon app launch or resume.
    pub fn reconcile_or_resume(mut self, current_epoch_secs: u64) -> SessionRestoreResult {
        if current_epoch_secs >= self.target_end_epoch_secs {
            self.state = SessionState::Completed;
            self.last_known_remaining_secs = 0;
            SessionRestoreResult::CompletedJustNow(SessionLog {
                id: self.id,
                preset: self.preset,
                started_at_epoch_secs: self.started_at_epoch_secs,
                ended_at_epoch_secs: self.target_end_epoch_secs,
                planned_secs: self.preset.as_seconds(),
                elapsed_secs: self.preset.as_seconds(),
                state: SessionState::Completed,
            })
        } else {
            let _ = self.evaluate_tick(current_epoch_secs);
            SessionRestoreResult::Resumed(self)
        }
    }

    /// Operation Contract 4: Abandons the active session with monotonic elapsed calculation.
    pub fn abandon(mut self, current_epoch_secs: u64) -> SessionLog {
        let (_, elapsed) = math::calculate_abandoned_elapsed_secs(
            self.target_end_epoch_secs,
            current_epoch_secs,
            self.preset.as_seconds(),
            self.last_known_remaining_secs,
        );
        self.state = SessionState::Abandoned;
        SessionLog {
            id: self.id,
            preset: self.preset,
            started_at_epoch_secs: self.started_at_epoch_secs,
            ended_at_epoch_secs: self.started_at_epoch_secs + elapsed as u64,
            planned_secs: self.preset.as_seconds(),
            elapsed_secs: elapsed,
            state: SessionState::Abandoned,
        }
    }
}

/// Immutable historical record persisted upon session completion or abandonment.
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

/// Evaluation result from an active session tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionTickResult {
    Running { remaining_secs: u32 },
    Completed(SessionLog),
}

/// Reconciliation result when restoring an active session snapshot on launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionRestoreResult {
    Idle,
    Resumed(FocusSession),
    CompletedJustNow(SessionLog),
}

/// Daily aggregated summary of focus activity for a calendar date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailySummary {
    pub date_epoch_day: i64,
    pub total_completed_minutes: u32,
    pub total_attempts: u32,
}
