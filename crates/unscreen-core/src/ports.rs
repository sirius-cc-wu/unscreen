//! Abstract platform services port for hardware-level operations (alarms, haptics, sounds).

use crate::models::SessionId;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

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
    #[error("Storage resolution failed: {0}")]
    Storage(String),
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

    /// Queries whether the application is currently foregrounded (default true).
    fn is_foreground(&self) -> bool {
        true
    }

    /// Queries the local timezone offset from UTC in seconds at the specified epoch (default 0).
    fn local_timezone_offset_secs(&self, _epoch_secs: u64) -> i32 {
        0
    }
}

/// In-memory mock implementation of `PlatformServices` for host testing.
#[derive(Debug)]
pub struct MockPlatformServices {
    pub scheduled_alarms: Mutex<Vec<(SessionId, u64)>>,
    pub alarm_cancel_count: Mutex<usize>,
    pub haptic_count: Mutex<usize>,
    pub sound_count: Mutex<usize>,
    pub notification_cancel_count: Mutex<usize>,
    pub fail_alarm: Mutex<bool>,
    pub foreground: Arc<AtomicBool>,
    pub utc_offset_secs: Arc<AtomicI32>,
}

impl Default for MockPlatformServices {
    fn default() -> Self {
        Self {
            scheduled_alarms: Mutex::new(Vec::new()),
            alarm_cancel_count: Mutex::new(0),
            haptic_count: Mutex::new(0),
            sound_count: Mutex::new(0),
            notification_cancel_count: Mutex::new(0),
            fail_alarm: Mutex::new(false),
            foreground: Arc::new(AtomicBool::new(true)),
            utc_offset_secs: Arc::new(AtomicI32::new(0)),
        }
    }
}

impl MockPlatformServices {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_fail_alarm(&self, fail: bool) {
        *self.fail_alarm.lock().unwrap() = fail;
    }

    pub fn set_foreground(&self, val: bool) {
        self.foreground.store(val, Ordering::Release);
    }

    pub fn set_utc_offset_secs(&self, offset: i32) {
        self.utc_offset_secs.store(offset, Ordering::Release);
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

    fn is_foreground(&self) -> bool {
        self.foreground.load(Ordering::Acquire)
    }

    fn local_timezone_offset_secs(&self, _epoch_secs: u64) -> i32 {
        self.utc_offset_secs.load(Ordering::Acquire)
    }
}
