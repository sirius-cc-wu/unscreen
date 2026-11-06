//! Desktop platform adapter implementing PlatformServices for host execution.

use chrono::TimeZone;
use unscreen_core::{PlatformError, PlatformServices, SessionId};

/// Desktop platform adapter implementing `PlatformServices`.
#[derive(Debug, Default, Clone)]
pub struct DesktopPlatformServices;

impl DesktopPlatformServices {
    pub fn new() -> Self {
        Self
    }
}

impl PlatformServices for DesktopPlatformServices {
    fn schedule_completion_alarm(
        &self,
        _session_id: SessionId,
        _target_epoch_secs: u64,
    ) -> Result<(), PlatformError> {
        Ok(())
    }

    fn cancel_completion_alarm(&self) -> Result<(), PlatformError> {
        Ok(())
    }

    fn trigger_haptic(&self) -> Result<(), PlatformError> {
        Ok(())
    }

    fn play_completion_sound(&self) -> Result<(), PlatformError> {
        Ok(())
    }

    fn cancel_notification(&self) -> Result<(), PlatformError> {
        Ok(())
    }

    fn is_foreground(&self) -> bool {
        true
    }

    fn local_timezone_offset_secs(&self, epoch_secs: u64) -> i32 {
        chrono::Local
            .timestamp_opt(epoch_secs as i64, 0)
            .earliest()
            .map(|dt| dt.offset().local_minus_utc())
            .unwrap_or(0)
    }
}
