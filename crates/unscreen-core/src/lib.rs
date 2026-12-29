//! Pure Rust core domain logic and persistence engine for Unscreen Focus App.

pub mod history;
pub mod math;
pub mod models;
pub mod ports;
pub mod storage;

/// Semantic alias for `models` providing cross-specification compatibility.
pub use models as session;

// Direct re-exports of primary domain, storage, and port types
pub use history::{
    aggregate_daily_totals, epoch_day_to_civil_date, epoch_secs_to_epoch_day,
    format_relative_epoch_day,
};
pub use math::{format_countdown, format_remaining_duration};
pub use models::{
    sort_installed_apps, AppPolicy, CompletionAlarmMode, DailySummary, DurationPreset,
    FocusSession, InstalledApp, LauncherConfig, SessionId, SessionLog, SessionRestoreResult,
    SessionState, SessionTickResult, UnlockResolution, UnlockWait, TEMPORARY_UNLOCK_WAIT_SECS,
    UNLOCK_WAIT_SECS,
};
pub use ports::{
    enqueue_nav_event, requeue_nav_event, LauncherNavEvent, MockPlatformServices, PlatformError,
    PlatformServices, MAX_NAV_EVENTS,
};
pub use storage::{JsonStore, StorageError};
