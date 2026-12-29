use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::{tempdir, TempDir};
use unscreen_app::coordinator::SessionCoordinator;
use unscreen_app::platform::DesktopMockPlatform;
use unscreen_app::NavCoordinatorHost;
use unscreen_core::{
    DurationPreset, FocusSession, InstalledApp, JsonStore, LauncherNavEvent, UnlockResolution,
};

pub fn sample_app(package_name: &str, activity_name: &str, label: &str) -> InstalledApp {
    InstalledApp {
        package_name: package_name.to_string(),
        activity_name: activity_name.to_string(),
        label: label.to_string(),
    }
}

pub fn assert_nav_predicates(coord: &SessionCoordinator, expected: [bool; 4]) {
    assert_eq!(
        [
            coord.should_apply_nav_event(LauncherNavEvent::Home),
            coord.should_apply_nav_event(LauncherNavEvent::Back),
            coord.should_apply_nav_event(LauncherNavEvent::Pause),
            coord.should_apply_nav_event(LauncherNavEvent::Resume),
        ],
        expected
    );
}

/// RAII guard that replaces the launcher config file with a directory to force
/// rename/save failures and restores the previous config bytes on drop.
pub struct ConfigRenameBlocker {
    path: PathBuf,
    backup: Option<Vec<u8>>,
}

impl Drop for ConfigRenameBlocker {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.path);
        if let Some(bytes) = self.backup.take() {
            let _ = std::fs::write(&self.path, bytes);
        }
    }
}

/// RAII guard that marks the temporary store directory read-only and restores
/// writable permissions on drop.
pub struct ReadonlyDirGuard {
    path: PathBuf,
}

impl Drop for ReadonlyDirGuard {
    fn drop(&mut self) {
        let perms = std::fs::Permissions::from_mode(0o755);
        let _ = std::fs::set_permissions(&self.path, perms);
    }
}

/// Shared integration test harness for `SessionCoordinator`.
pub struct CoordinatorTestHarness {
    pub tmp: TempDir,
    pub store: JsonStore,
    pub platform: Arc<DesktopMockPlatform>,
    pub coord: SessionCoordinator,
}

impl CoordinatorTestHarness {
    pub fn new() -> Self {
        let tmp = tempdir().expect("tempdir");
        let store = JsonStore::new(tmp.path()).expect("store");
        let platform = Arc::new(DesktopMockPlatform::new());
        let coord = SessionCoordinator::new(store.clone(), platform.clone());
        Self {
            tmp,
            store,
            platform,
            coord,
        }
    }

    pub fn config_path(&self) -> PathBuf {
        self.tmp.path().join(JsonStore::LAUNCHER_CONFIG_FILE)
    }

    pub fn seed_apps(&mut self, apps: Vec<InstalledApp>) {
        self.platform.set_installed_apps(apps);
        let sorted = self
            .coord
            .query_sorted_installed_apps()
            .expect("query apps");
        self.coord.apply_sorted_installed_apps(sorted);
    }

    /// Starts a focus session using a default preset when duration is irrelevant to the test.
    pub fn start_any_session(&mut self, now_millis: u64) -> FocusSession {
        self.start_session(DurationPreset::TenMinutes, now_millis)
    }

    pub fn start_session(&mut self, preset: DurationPreset, now_millis: u64) -> FocusSession {
        self.coord
            .start_session(preset, now_millis)
            .expect("start session")
    }

    pub fn grant_one_session_unlock(&mut self, app: &InstalledApp, start_secs: u64) {
        self.coord
            .begin_unlock_wait(app.clone(), start_secs)
            .expect("begin unlock wait");
        self.coord
            .tick(start_secs + 30)
            .expect("advance to temporary unlock threshold");
        self.coord
            .confirm_unlock_wait(UnlockResolution::TemporaryOneSession)
            .expect("confirm temporary unlock");
    }

    pub fn block_config_rename(&self) -> ConfigRenameBlocker {
        let path = self.config_path();
        let backup = std::fs::read(&path).ok();
        if path.exists() {
            std::fs::remove_file(&path).expect("remove config file");
        }
        std::fs::create_dir(&path).expect("create blocking config dir");
        ConfigRenameBlocker { path, backup }
    }

    pub fn lock_base_dir(&self) -> ReadonlyDirGuard {
        let path = self.tmp.path().to_path_buf();
        let perms = std::fs::Permissions::from_mode(0o555);
        std::fs::set_permissions(&path, perms).expect("set readonly permissions");
        ReadonlyDirGuard { path }
    }

    pub fn restart(&self) -> SessionCoordinator {
        SessionCoordinator::new(self.store.clone(), self.platform.clone())
    }
}

pub struct SimpleHost {
    pub coord: SessionCoordinator,
}

impl NavCoordinatorHost for SimpleHost {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R {
        f(&self.coord)
    }

    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R {
        f(&mut self.coord)
    }
}
