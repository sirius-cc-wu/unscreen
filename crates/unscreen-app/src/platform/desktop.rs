//! Desktop platform adapter implementing PlatformServices for host execution.

use chrono::TimeZone;
use unscreen_core::{
    CompletionAlarmMode, InstalledApp, PlatformError, PlatformServices, SessionId,
};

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
        _mode: CompletionAlarmMode,
    ) -> Result<(), PlatformError> {
        Ok(())
    }

    fn start_wakeup_alarm(&self, _session_id: SessionId) -> Result<(), PlatformError> {
        Ok(())
    }

    fn stop_wakeup_alarm(&self) -> Result<(), PlatformError> {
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

    fn list_installed_apps(&self) -> Result<Vec<InstalledApp>, PlatformError> {
        Ok(vec![
            InstalledApp {
                package_name: "com.example.camera".into(),
                activity_name: "com.example.camera.CameraActivity".into(),
                label: "Camera".into(),
            },
            InstalledApp {
                package_name: "com.example.maps".into(),
                activity_name: "com.example.maps.MapsActivity".into(),
                label: "Maps".into(),
            },
            InstalledApp {
                package_name: "com.example.messages".into(),
                activity_name: "com.example.messages.MessagesActivity".into(),
                label: "Messages".into(),
            },
            InstalledApp {
                package_name: "com.example.notes".into(),
                activity_name: "com.example.notes.NotesActivity".into(),
                label: "Notes".into(),
            },
            InstalledApp {
                package_name: "com.example.threads".into(),
                activity_name: "com.example.threads.ThreadsActivity".into(),
                label: "Threads".into(),
            },
            InstalledApp {
                package_name: "com.example.x".into(),
                activity_name: "com.example.x.XActivity".into(),
                label: "X".into(),
            },
            InstalledApp {
                package_name: "com.example.youtube".into(),
                activity_name: "com.example.youtube.YouTubeActivity".into(),
                label: "YouTube".into(),
            },
        ])
    }

    fn launch_app(&self, package_name: &str, activity_name: &str) -> Result<(), PlatformError> {
        println!("[desktop] launch_app: {package_name}/{activity_name}");
        Ok(())
    }
}
