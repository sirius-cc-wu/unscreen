//! Abstract platform services port for hardware-level operations (alarms, haptics, sounds).

use crate::models::SessionId;
use std::sync::Mutex;

/// Platform error types encountered during system interactions.
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum PlatformError {
    #[error("Alarm scheduling failed: {0}")]
    Alarm(String),
    #[error("Haptic feedback failed: {0}")]
    Haptics(String),
    #[error("Audio playback failed: {0}")]
    Audio(String),
    #[error("Notification error: {0}")]
    Notification(String),
    #[error("Permission denied: {0}")]
    PermissionDenied(String),
}

/// Abstract port interface for platform-specific hardware capabilities.
pub trait PlatformServices: Send + Sync {
    /// Schedules an exact OS alarm to wake the device when the focus duration expires.
    fn schedule_completion_alarm(
        &self,
        session_id: SessionId,
        target_epoch_secs: u64,
    ) -> Result<(), PlatformError>;

    /// Cancels any currently scheduled completion alarm.
    fn cancel_completion_alarm(&self) -> Result<(), PlatformError>;

    /// Triggers the non-jarring completion haptic vibration pattern.
    fn trigger_haptic(&self) -> Result<(), PlatformError>;

    /// Plays the subtle completion chime sound.
    fn play_completion_sound(&self) -> Result<(), PlatformError>;

    /// Cancels active completion notifications.
    fn cancel_notification(&self) -> Result<(), PlatformError>;
}

/// In-memory mock implementation of `PlatformServices` for host testing.
#[derive(Debug, Default)]
pub struct MockPlatformServices {
    pub scheduled_alarms: Mutex<Vec<(SessionId, u64)>>,
    pub alarm_cancel_count: Mutex<usize>,
    pub haptic_count: Mutex<usize>,
    pub sound_count: Mutex<usize>,
    pub notification_cancel_count: Mutex<usize>,
    pub fail_alarm: Mutex<bool>,
}

impl MockPlatformServices {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_fail_alarm(&self, fail: bool) {
        *self.fail_alarm.lock().unwrap() = fail;
    }
}

impl PlatformServices for MockPlatformServices {
    fn schedule_completion_alarm(
        &self,
        session_id: SessionId,
        target_epoch_secs: u64,
    ) -> Result<(), PlatformError> {
        if *self.fail_alarm.lock().unwrap() {
            return Err(PlatformError::Alarm("Mock alarm failure".into()));
        }
        self.scheduled_alarms
            .lock()
            .unwrap()
            .push((session_id, target_epoch_secs));
        Ok(())
    }

    fn cancel_completion_alarm(&self) -> Result<(), PlatformError> {
        *self.alarm_cancel_count.lock().unwrap() += 1;
        Ok(())
    }

    fn trigger_haptic(&self) -> Result<(), PlatformError> {
        *self.haptic_count.lock().unwrap() += 1;
        Ok(())
    }

    fn play_completion_sound(&self) -> Result<(), PlatformError> {
        *self.sound_count.lock().unwrap() += 1;
        Ok(())
    }

    fn cancel_notification(&self) -> Result<(), PlatformError> {
        *self.notification_cancel_count.lock().unwrap() += 1;
        Ok(())
    }
}
