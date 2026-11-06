//! Application session coordinator wiring domain models, persistence, and platform services.

use std::sync::Arc;
use unscreen_core::{
    aggregate_daily_totals, DailySummary, DurationPreset, FocusSession, JsonStore, PlatformError,
    PlatformServices, SessionLog, SessionRestoreResult, SessionTickResult, StorageError,
};

/// Errors encountered by the session coordinator.
#[derive(Debug, thiserror::Error)]
pub enum CoordinatorError {
    #[error("Storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("Platform error: {0}")]
    Platform(#[from] PlatformError),
    #[error("Session is already active")]
    AlreadyActive,
}

/// Runtime coordinator managing focus session lifecycle, persistence, and platform services.
#[derive(Clone)]
pub struct SessionCoordinator {
    store: JsonStore,
    platform: Arc<dyn PlatformServices>,
    active_session: Option<FocusSession>,
    completed_session: Option<SessionLog>,
}

impl SessionCoordinator {
    /// Creates a new `SessionCoordinator` with injected storage and platform adapters.
    pub fn new(store: JsonStore, platform: Arc<dyn PlatformServices>) -> Self {
        Self {
            store,
            platform,
            active_session: None,
            completed_session: None,
        }
    }

    /// Operation Contract 7: Starts a new focus session.
    ///
    /// Precondition: No active session is running.
    /// Invariant INV-05: Registers exact alarm first, rolling back if snapshot persistence fails.
    pub fn start_session(
        &mut self,
        preset: DurationPreset,
        now_millis: u64,
    ) -> Result<FocusSession, CoordinatorError> {
        if self.active_session.is_some() {
            return Err(CoordinatorError::AlreadyActive);
        }

        let session = FocusSession::start(preset, now_millis);

        // Schedule hardware/OS completion alarm first
        self.platform
            .schedule_completion_alarm(session.id, session.target_end_epoch_secs)?;

        // Persist active snapshot; rollback alarm if persistence fails
        if let Err(e) = self.store.save_active(&session) {
            let _ = self.platform.cancel_completion_alarm();
            return Err(CoordinatorError::Storage(e));
        }

        // Cancel notification after validation, alarm scheduling, and snapshot commit succeed
        let _ = self.platform.cancel_notification();

        self.active_session = Some(session.clone());
        self.completed_session = None;
        Ok(session)
    }

    /// Operation Contract 5: Evaluates a 1Hz periodic tick or foreground wake event.
    ///
    /// Stale Resume Rule: <= 2s past expiration triggers live audio/haptic cues;
    /// > 2s suppresses sensory cues (assumes background alarm already sounded).
    pub fn tick(
        &mut self,
        current_epoch_secs: u64,
    ) -> Result<Option<SessionTickResult>, CoordinatorError> {
        // B-02: Suspend state mutation while backgrounded to preserve active snapshot on disk.
        if !self.platform.is_foreground() {
            return Ok(None);
        }

        let mut session = match self.active_session.take() {
            Some(s) => s,
            None => return Ok(None),
        };

        let result = session.evaluate_tick(current_epoch_secs);

        match result {
            SessionTickResult::Running { remaining_secs: _ } => {
                self.active_session = Some(session);
                Ok(Some(result))
            }
            SessionTickResult::Completed(log) => {
                let _ = self.platform.cancel_completion_alarm();

                // Stale Resume Rule: <= 2s triggers sensory cues; > 2s suppresses them
                if current_epoch_secs <= log.ended_at_epoch_secs + 2 {
                    let _ = self.platform.trigger_haptic();
                    let _ = self.platform.play_completion_sound();
                }

                self.store.append_log(&log)?;
                self.store.clear_active()?;
                self.active_session = None;
                self.completed_session = Some(log.clone());
                Ok(Some(SessionTickResult::Completed(log)))
            }
        }
    }

    /// Operation Contract 9: Abandons the active session with monotonic elapsed calculation.
    pub fn abandon(
        &mut self,
        current_epoch_secs: u64,
    ) -> Result<Option<SessionLog>, CoordinatorError> {
        let session = match self.active_session.take() {
            Some(s) => s,
            None => return Ok(None),
        };

        let log = session.abandon(current_epoch_secs);
        let _ = self.platform.cancel_completion_alarm();
        self.store.append_log(&log)?;
        self.store.clear_active()?;
        self.active_session = None;
        Ok(Some(log))
    }

    /// Operation Contract 8: Reconciles active session state upon app launch or resume.
    pub fn restore_on_launch(
        &mut self,
        current_epoch_secs: u64,
    ) -> Result<SessionRestoreResult, CoordinatorError> {
        let snapshot = match self.store.load_active()? {
            Some(s) => s,
            None => {
                // Preserve completed_session if operator is currently reviewing metrics
                return Ok(SessionRestoreResult::Idle);
            }
        };

        match snapshot.reconcile_or_resume(current_epoch_secs) {
            SessionRestoreResult::CompletedJustNow(log) => {
                let _ = self.platform.cancel_completion_alarm();
                self.store.append_log(&log)?;
                self.store.clear_active()?;
                self.active_session = None;
                self.completed_session = Some(log.clone());
                Ok(SessionRestoreResult::CompletedJustNow(log))
            }
            SessionRestoreResult::Resumed(active_session) => {
                self.platform.schedule_completion_alarm(
                    active_session.id,
                    active_session.target_end_epoch_secs,
                )?;
                self.active_session = Some(active_session.clone());
                Ok(SessionRestoreResult::Resumed(active_session))
            }
            SessionRestoreResult::Idle => {
                self.active_session = None;
                Ok(SessionRestoreResult::Idle)
            }
        }
    }

    /// Queries whether the underlying platform is currently foregrounded.
    pub fn is_foreground(&self) -> bool {
        self.platform.is_foreground()
    }

    /// Queries the local timezone offset in seconds for the given epoch.
    pub fn local_timezone_offset_secs(&self, epoch_secs: u64) -> i32 {
        self.platform.local_timezone_offset_secs(epoch_secs)
    }

    /// Returns a reference to the active session, if any.
    pub fn active_session(&self) -> Option<&FocusSession> {
        self.active_session.as_ref()
    }

    /// Returns a reference to the recently completed session, if any.
    pub fn completed_session(&self) -> Option<&SessionLog> {
        self.completed_session.as_ref()
    }

    /// Reads all historical session logs.
    pub fn load_history(&self) -> Result<Vec<SessionLog>, CoordinatorError> {
        self.store
            .get_session_history()
            .map_err(CoordinatorError::from)
    }

    /// Aggregates historical logs into daily focus totals for the given timezone offset.
    pub fn load_daily_summaries(
        &self,
        local_timezone_offset_secs: i32,
    ) -> Result<Vec<DailySummary>, CoordinatorError> {
        let history = self.load_history()?;
        Ok(aggregate_daily_totals(&history, local_timezone_offset_secs))
    }

    /// Operation Contract 10: Clears the completed session reference upon user dismissal.
    pub fn dismiss_completion(&mut self) -> Result<(), CoordinatorError> {
        let _ = self.platform.cancel_notification();
        self.completed_session = None;
        Ok(())
    }
}
