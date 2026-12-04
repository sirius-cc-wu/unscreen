//! Core domain models and aggregate state machine for Unscreen Focus App.

use crate::math;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    SevenHours,
}

impl DurationPreset {
    /// All available presets in ascending order of duration.
    pub const ALL: [DurationPreset; 8] = [
        DurationPreset::TenMinutes,
        DurationPreset::TwentyMinutes,
        DurationPreset::ThirtyMinutes,
        DurationPreset::FortyFiveMinutes,
        DurationPreset::SixtyMinutes,
        DurationPreset::NinetyMinutes,
        DurationPreset::OneHundredTwentyMinutes,
        DurationPreset::SevenHours,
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
            Self::SevenHours => 25_200,
        }
    }

    /// Returns the short label representation (e.g. "10m", "45m", "120m", "7h").
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TenMinutes => "10m",
            Self::TwentyMinutes => "20m",
            Self::ThirtyMinutes => "30m",
            Self::FortyFiveMinutes => "45m",
            Self::SixtyMinutes => "60m",
            Self::NinetyMinutes => "90m",
            Self::OneHundredTwentyMinutes => "120m",
            Self::SevenHours => "7h",
        }
    }
}

/// Alert delivery contract when a focus session reaches countdown zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CompletionAlarmMode {
    #[default]
    Gentle,
    WakeUp,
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
    #[serde(default)]
    pub wake_up_alarm: bool,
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
            wake_up_alarm: false,
        }
    }

    /// Returns the completion alarm mode derived from `wake_up_alarm`.
    pub fn alarm_mode(&self) -> CompletionAlarmMode {
        if self.wake_up_alarm {
            CompletionAlarmMode::WakeUp
        } else {
            CompletionAlarmMode::Gentle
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

/// Metadata for a launchable application installed on the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    pub package_name: String,
    pub activity_name: String,
    pub label: String,
}

/// Classification policy controlling how an installed app is presented and launched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AppPolicy {
    #[serde(alias = "Pinned")]
    Work,
    Occasional,
    #[default]
    Normal,
    Distracting,
}

/// Persisted per-package launcher policy configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LauncherConfig {
    pub policies: BTreeMap<String, AppPolicy>,
}

impl LauncherConfig {
    /// Returns the configured policy for `package_name`, defaulting to `AppPolicy::Normal`.
    pub fn policy_for(&self, package_name: &str) -> AppPolicy {
        self.policies.get(package_name).copied().unwrap_or_default()
    }

    /// Sets the policy for `package_name`, removing the entry if set back to `AppPolicy::Normal`.
    pub fn set_policy(&mut self, package_name: &str, policy: AppPolicy) {
        if policy == AppPolicy::Normal {
            self.policies.remove(package_name);
        } else {
            self.policies.insert(package_name.to_string(), policy);
        }
    }
}

/// Filters out `com.unscreen` and sorts launchable apps case-insensitively by label.
pub fn sort_installed_apps(mut apps: Vec<InstalledApp>) -> Vec<InstalledApp> {
    apps.retain(|app| app.package_name != "com.unscreen");
    apps.sort_by_cached_key(|app| {
        (
            app.label.to_lowercase(),
            app.label.clone(),
            app.package_name.clone(),
            app.activity_name.clone(),
        )
    });
    apps
}
