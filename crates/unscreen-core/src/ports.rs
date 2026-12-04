//! Abstract platform services port for hardware-level operations (alarms, haptics, sounds).

use crate::models::{CompletionAlarmMode, InstalledApp, SessionId};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

/// Maximum number of queued navigation/lifecycle events retained in the platform queue.
pub const MAX_NAV_EVENTS: usize = 64;

/// Appends an event to the back of `queue`, dropping oldest front entries so `queue.len() <= MAX_NAV_EVENTS`.
pub fn enqueue_nav_event(queue: &mut VecDeque<LauncherNavEvent>, event: LauncherNavEvent) {
    while queue.len() >= MAX_NAV_EVENTS {
        queue.pop_front();
    }
    queue.push_back(event);
}

/// Requeues an unhandled event at the front of `queue` unless the queue is already at capacity.
pub fn requeue_nav_event(queue: &mut VecDeque<LauncherNavEvent>, event: LauncherNavEvent) {
    if queue.len() < MAX_NAV_EVENTS {
        queue.push_front(event);
    }
}

/// Navigation and lifecycle events delivered from the host launcher activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherNavEvent {
    Home,
    Back,
    Resume,
    Pause,
}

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
    #[error("Launcher operation failed: {0}")]
    Launcher(String),
}

/// Abstract port interface for platform-specific hardware capabilities.
pub trait PlatformServices: Send + Sync {
    /// Schedules an exact OS alarm to wake the device when the focus duration expires.
    fn schedule_completion_alarm(
        &self,
        session_id: SessionId,
        target_epoch_secs: u64,
        mode: CompletionAlarmMode,
    ) -> Result<(), PlatformError>;

    /// Starts continuous lock-screen wake-up alerting for `session_id` when foregrounded.
    fn start_wakeup_alarm(&self, _session_id: SessionId) -> Result<(), PlatformError> {
        Ok(())
    }

    /// Stops any active continuous wake-up alarm and clears its ongoing notification.
    fn stop_wakeup_alarm(&self) -> Result<(), PlatformError> {
        Ok(())
    }

    /// Best-effort check on Android 14+ (API 34+) to open full-screen intent settings if not yet granted.
    fn ensure_full_screen_intent_permission(&self) {}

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

    /// Requeues an unhandled navigation/lifecycle event at the front of the queue.
    fn requeue_nav_event(&self, _event: LauncherNavEvent) {}

    /// Queries the local timezone offset from UTC in seconds at the specified epoch (default 0).
    fn local_timezone_offset_secs(&self, _epoch_secs: u64) -> i32 {
        0
    }

    /// Queries launchable applications installed on the device.
    fn list_installed_apps(&self) -> Result<Vec<InstalledApp>, PlatformError> {
        Ok(Vec::new())
    }

    /// Launches the specified application activity.
    fn launch_app(&self, _package_name: &str, _activity_name: &str) -> Result<(), PlatformError> {
        Ok(())
    }

    /// Polls the next queued launcher navigation or lifecycle event, if any.
    fn poll_nav_event(&self) -> Option<LauncherNavEvent> {
        None
    }
}

/// In-memory mock implementation of `PlatformServices` for host testing.
#[derive(Debug)]
pub struct MockPlatformServices {
    pub scheduled_alarms: Mutex<Vec<(SessionId, u64, CompletionAlarmMode)>>,
    pub alarm_cancel_count: Mutex<usize>,
    pub haptic_count: Mutex<usize>,
    pub sound_count: Mutex<usize>,
    pub notification_cancel_count: Mutex<usize>,
    pub wakeup_alarm_started: Mutex<Vec<SessionId>>,
    pub wakeup_alarm_stop_count: Mutex<usize>,
    pub full_screen_intent_prompt_count: Mutex<usize>,
    pub fail_alarm: Mutex<bool>,
    pub fail_next_alarms: Mutex<usize>,
    pub fail_wakeup_alarm: Mutex<bool>,
    pub foreground: Arc<AtomicBool>,
    pub utc_offset_secs: Arc<AtomicI32>,
    pub installed_apps: Mutex<Vec<InstalledApp>>,
    pub launched_apps: Mutex<Vec<(String, String)>>,
    pub nav_events: Mutex<VecDeque<LauncherNavEvent>>,
    pub fail_launcher: Mutex<bool>,
}

impl Default for MockPlatformServices {
    fn default() -> Self {
        Self {
            scheduled_alarms: Mutex::new(Vec::new()),
            alarm_cancel_count: Mutex::new(0),
            haptic_count: Mutex::new(0),
            sound_count: Mutex::new(0),
            notification_cancel_count: Mutex::new(0),
            wakeup_alarm_started: Mutex::new(Vec::new()),
            wakeup_alarm_stop_count: Mutex::new(0),
            full_screen_intent_prompt_count: Mutex::new(0),
            fail_alarm: Mutex::new(false),
            fail_next_alarms: Mutex::new(0),
            fail_wakeup_alarm: Mutex::new(false),
            foreground: Arc::new(AtomicBool::new(true)),
            utc_offset_secs: Arc::new(AtomicI32::new(0)),
            installed_apps: Mutex::new(Vec::new()),
            launched_apps: Mutex::new(Vec::new()),
            nav_events: Mutex::new(VecDeque::new()),
            fail_launcher: Mutex::new(false),
        }
    }
}

impl MockPlatformServices {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_fail_alarm(&self, fail: bool) {
        *self.fail_alarm.lock().unwrap_or_else(|e| e.into_inner()) = fail;
    }

    pub fn set_fail_next_alarms(&self, count: usize) {
        *self
            .fail_next_alarms
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = count;
    }

    pub fn set_fail_wakeup_alarm(&self, fail: bool) {
        *self
            .fail_wakeup_alarm
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = fail;
    }

    pub fn set_foreground(&self, val: bool) {
        self.foreground.store(val, Ordering::Release);
    }

    pub fn set_utc_offset_secs(&self, offset: i32) {
        self.utc_offset_secs.store(offset, Ordering::Release);
    }

    pub fn set_installed_apps(&self, apps: Vec<InstalledApp>) {
        *self
            .installed_apps
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = apps;
    }

    pub fn push_nav_event(&self, event: LauncherNavEvent) {
        let mut queue = self.nav_events.lock().unwrap_or_else(|e| e.into_inner());
        enqueue_nav_event(&mut queue, event);
    }

    pub fn set_fail_launcher(&self, fail: bool) {
        *self.fail_launcher.lock().unwrap_or_else(|e| e.into_inner()) = fail;
    }
}

impl PlatformServices for MockPlatformServices {
    fn schedule_completion_alarm(
        &self,
        session_id: SessionId,
        target_epoch_secs: u64,
        mode: CompletionAlarmMode,
    ) -> Result<(), PlatformError> {
        if *self.fail_alarm.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(PlatformError::Alarm("Mock alarm failure".into()));
        }
        {
            let mut remaining_fails = self
                .fail_next_alarms
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if *remaining_fails > 0 {
                *remaining_fails -= 1;
                return Err(PlatformError::Alarm("Mock alarm failure".into()));
            }
        }
        self.scheduled_alarms
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((session_id, target_epoch_secs, mode));
        Ok(())
    }

    fn start_wakeup_alarm(&self, session_id: SessionId) -> Result<(), PlatformError> {
        if *self
            .fail_wakeup_alarm
            .lock()
            .unwrap_or_else(|e| e.into_inner())
        {
            return Err(PlatformError::Alarm("Mock wake-up alarm failure".into()));
        }
        self.wakeup_alarm_started
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(session_id);
        Ok(())
    }

    fn stop_wakeup_alarm(&self) -> Result<(), PlatformError> {
        *self
            .wakeup_alarm_stop_count
            .lock()
            .unwrap_or_else(|e| e.into_inner()) += 1;
        Ok(())
    }

    fn ensure_full_screen_intent_permission(&self) {
        *self.full_screen_intent_prompt_count.lock().unwrap() += 1;
    }

    fn cancel_completion_alarm(&self) -> Result<(), PlatformError> {
        *self
            .alarm_cancel_count
            .lock()
            .unwrap_or_else(|e| e.into_inner()) += 1;
        Ok(())
    }

    fn trigger_haptic(&self) -> Result<(), PlatformError> {
        *self.haptic_count.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        Ok(())
    }

    fn play_completion_sound(&self) -> Result<(), PlatformError> {
        *self.sound_count.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        Ok(())
    }

    fn cancel_notification(&self) -> Result<(), PlatformError> {
        *self
            .notification_cancel_count
            .lock()
            .unwrap_or_else(|e| e.into_inner()) += 1;
        Ok(())
    }

    fn is_foreground(&self) -> bool {
        self.foreground.load(Ordering::Acquire)
    }

    fn requeue_nav_event(&self, event: LauncherNavEvent) {
        let mut queue = self.nav_events.lock().unwrap_or_else(|e| e.into_inner());
        requeue_nav_event(&mut queue, event);
    }

    fn local_timezone_offset_secs(&self, _epoch_secs: u64) -> i32 {
        self.utc_offset_secs.load(Ordering::Acquire)
    }

    fn list_installed_apps(&self) -> Result<Vec<InstalledApp>, PlatformError> {
        if *self.fail_launcher.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(PlatformError::Launcher("Mock launcher list failure".into()));
        }
        Ok(self
            .installed_apps
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn launch_app(&self, package_name: &str, activity_name: &str) -> Result<(), PlatformError> {
        if *self.fail_launcher.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(PlatformError::Launcher(
                "Mock launcher launch failure".into(),
            ));
        }
        self.launched_apps
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((package_name.to_string(), activity_name.to_string()));
        Ok(())
    }

    fn poll_nav_event(&self) -> Option<LauncherNavEvent> {
        if !self.is_foreground() {
            return None;
        }
        self.nav_events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
    }
}
