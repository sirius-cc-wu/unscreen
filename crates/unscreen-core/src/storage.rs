//! Atomic JSON persistence engine for active session snapshots and immutable history logs.

use crate::models::{FocusSession, LauncherConfig, SessionLog};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Errors encountered during disk I/O and JSON serialization/deserialization.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

/// Durable local JSON store managing active sessions and historical records.
#[derive(Debug, Clone)]
pub struct JsonStore {
    base_dir: PathBuf,
}

impl JsonStore {
    pub const ACTIVE_SESSION_FILE: &'static str = "active_session.json";
    pub const SESSION_HISTORY_FILE: &'static str = "session_history.json";
    pub const LAUNCHER_CONFIG_FILE: &'static str = "launcher_config.json";

    /// Creates or opens a `JsonStore` rooted at `base_dir`, creating parent directories if needed.
    pub fn new(base_dir: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let base_dir = base_dir.into();
        fs::create_dir_all(&base_dir)?;
        Ok(Self { base_dir })
    }

    /// Returns a reference to the configured base directory path.
    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Performs an atomic file write in `base_dir` by writing to a temporary file,
    /// syncing to disk, and renaming to `filename`.
    fn atomic_write(&self, filename: &str, data: &[u8]) -> Result<(), StorageError> {
        let target_path = self.base_dir.join(filename);
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_name = format!(".{}_{}_{}.tmp", filename, std::process::id(), timestamp);
        let tmp_path = self.base_dir.join(&tmp_name);

        let write_res = (|| -> Result<(), StorageError> {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(data)?;
            file.sync_all()?;
            fs::rename(&tmp_path, &target_path)?;
            Ok(())
        })();

        if write_res.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }

        write_res
    }

    /// Atomically persists an active session snapshot to `active_session.json`.
    pub fn save_active(&self, session: &FocusSession) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec_pretty(session)?;
        self.atomic_write(Self::ACTIVE_SESSION_FILE, &bytes)
    }

    /// Loads the active session snapshot. Returns `Ok(None)` if the file does not exist.
    pub fn load_active(&self) -> Result<Option<FocusSession>, StorageError> {
        let target_path = self.base_dir.join(Self::ACTIVE_SESSION_FILE);
        match fs::read(&target_path) {
            Ok(data) => {
                if data.iter().all(|b| b.is_ascii_whitespace()) {
                    return Ok(None);
                }
                let session: FocusSession = serde_json::from_slice(&data)?;
                Ok(Some(session))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(StorageError::Io(e)),
        }
    }

    /// Deletes `active_session.json`. Returns `Ok(())` if the file does not exist (idempotent).
    pub fn clear_active(&self) -> Result<(), StorageError> {
        let target_path = self.base_dir.join(Self::ACTIVE_SESSION_FILE);
        match fs::remove_file(&target_path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(StorageError::Io(e)),
        }
    }

    /// Appends a session log to `session_history.json`.
    ///
    /// Deduplicates entries matching `log.id` to prevent duplicate writes across crash-restart cycles.
    /// Preserves chronological descending sort order by `started_at_epoch_secs`.
    pub fn append_log(&self, log: &SessionLog) -> Result<(), StorageError> {
        let mut history = self.get_session_history()?;
        // Deduplicate by log.id
        if history.iter().any(|entry| entry.id == log.id) {
            return Ok(());
        }

        history.push(log.clone());
        history.sort_by_key(|a| std::cmp::Reverse(a.started_at_epoch_secs));

        let bytes = serde_json::to_vec_pretty(&history)?;
        self.atomic_write(Self::SESSION_HISTORY_FILE, &bytes)
    }

    /// Reads all session history records.
    ///
    /// Returns `Ok(Vec::new())` if `session_history.json` does not exist.
    /// Returns records sorted chronologically descending by `started_at_epoch_secs`.
    pub fn get_session_history(&self) -> Result<Vec<SessionLog>, StorageError> {
        let target_path = self.base_dir.join(Self::SESSION_HISTORY_FILE);
        match fs::read(&target_path) {
            Ok(data) => {
                if data.iter().all(|b| b.is_ascii_whitespace()) {
                    return Ok(Vec::new());
                }
                let mut history: Vec<SessionLog> = serde_json::from_slice(&data)?;
                history.sort_by_key(|a| std::cmp::Reverse(a.started_at_epoch_secs));
                Ok(history)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(StorageError::Io(e)),
        }
    }

    /// Atomically persists launcher app policy configuration to `launcher_config.json`.
    pub fn save_launcher_config(&self, config: &LauncherConfig) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec_pretty(config)?;
        self.atomic_write(Self::LAUNCHER_CONFIG_FILE, &bytes)
    }

    /// Loads the launcher app policy configuration from `launcher_config.json`.
    ///
    /// Returns `Ok(LauncherConfig::default())` if the file does not exist or is whitespace-only.
    pub fn load_launcher_config(&self) -> Result<LauncherConfig, StorageError> {
        let target_path = self.base_dir.join(Self::LAUNCHER_CONFIG_FILE);
        match fs::read(&target_path) {
            Ok(data) => {
                if data.iter().all(|b| b.is_ascii_whitespace()) {
                    return Ok(LauncherConfig::default());
                }
                let mut config: LauncherConfig = serde_json::from_slice(&data)?;
                config.normalize();
                Ok(config)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(LauncherConfig::default()),
            Err(e) => Err(StorageError::Io(e)),
        }
    }
}
