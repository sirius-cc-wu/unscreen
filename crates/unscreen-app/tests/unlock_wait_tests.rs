use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::{tempdir, TempDir};
use unscreen_app::coordinator::{CoordinatorError, SessionCoordinator, ViewRoute, VisibleApps};
use unscreen_app::platform::DesktopMockPlatform;
use unscreen_app::NavCoordinatorHost;
use unscreen_core::{
    AppPolicy, DurationPreset, InstalledApp, JsonStore, LauncherNavEvent, SessionRestoreResult,
    SessionState, SessionTickResult, UnlockResolution,
};

struct UnlockWaitHarness {
    tmp: TempDir,
    store: JsonStore,
    platform: Arc<DesktopMockPlatform>,
    coord: SessionCoordinator,
    base_dir_locked: bool,
    config_replaced_with_dir: bool,
}

impl UnlockWaitHarness {
    fn new() -> Self {
        let tmp = tempdir().expect("tempdir");
        let store = JsonStore::new(tmp.path()).expect("store");
        let platform = Arc::new(DesktopMockPlatform::new());
        let coord = SessionCoordinator::new(store.clone(), platform.clone());
        Self {
            tmp,
            store,
            platform,
            coord,
            base_dir_locked: false,
            config_replaced_with_dir: false,
        }
    }

    fn app(package_name: &str, activity_name: &str, label: &str) -> InstalledApp {
        InstalledApp {
            package_name: package_name.to_string(),
            activity_name: activity_name.to_string(),
            label: label.to_string(),
        }
    }

    fn config_path(&self) -> PathBuf {
        self.tmp.path().join(JsonStore::LAUNCHER_CONFIG_FILE)
    }

    fn seed_apps(&mut self, apps: Vec<InstalledApp>) {
        self.platform.set_installed_apps(apps);
        let sorted = self
            .coord
            .query_sorted_installed_apps()
            .expect("query apps");
        self.coord.apply_sorted_installed_apps(sorted);
    }

    fn grant_one_session_unlock(&mut self, app: &InstalledApp, start_secs: u64) {
        self.coord
            .begin_unlock_wait(app.clone(), start_secs)
            .expect("begin unlock wait");
        self.coord.tick(start_secs + 60).expect("advance to zero");
        self.coord
            .confirm_unlock_wait(UnlockResolution::TemporaryOneSession)
            .expect("confirm temporary unlock");
    }

    fn block_config_rename_with_dir(&mut self) -> Option<Vec<u8>> {
        let path = self.config_path();
        let backup = std::fs::read(&path).ok();
        if path.exists() {
            std::fs::remove_file(&path).expect("remove config file");
        }
        std::fs::create_dir(&path).expect("create blocking config dir");
        self.config_replaced_with_dir = true;
        backup
    }

    fn restore_config_file(&mut self, backup: Option<Vec<u8>>) {
        if self.config_replaced_with_dir {
            let path = self.config_path();
            let _ = std::fs::remove_dir(&path);
            if let Some(bytes) = backup {
                std::fs::write(&path, bytes).expect("restore config bytes");
            }
            self.config_replaced_with_dir = false;
        }
    }

    fn set_base_dir_readonly(&mut self, readonly: bool) {
        let mode = if readonly { 0o555 } else { 0o755 };
        let perms = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(self.tmp.path(), perms).expect("set dir permissions");
        self.base_dir_locked = readonly;
    }

    fn restart(&self) -> SessionCoordinator {
        SessionCoordinator::new(self.store.clone(), self.platform.clone())
    }
}

impl Drop for UnlockWaitHarness {
    fn drop(&mut self) {
        if self.base_dir_locked {
            let perms = std::fs::Permissions::from_mode(0o755);
            let _ = std::fs::set_permissions(self.tmp.path(), perms);
        }
        if self.config_replaced_with_dir {
            let _ = std::fs::remove_dir(self.config_path());
        }
    }
}

struct SimpleHost {
    coord: SessionCoordinator,
}

impl NavCoordinatorHost for SimpleHost {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R {
        f(&self.coord)
    }

    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R {
        f(&mut self.coord)
    }
}

#[test]
fn test_set_app_policy_precedence_and_noop_guard() {
    let mut h = UnlockWaitHarness::new();
    let youtube = UnlockWaitHarness::app("com.youtube", "Main", "YouTube");
    let maps = UnlockWaitHarness::app("com.example.maps", "Main", "Maps");

    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("mark youtube distracting");
    h.grant_one_session_unlock(&youtube, 1000);
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));

    let before_bytes = std::fs::read(h.config_path()).expect("read config");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("same-policy no-op");
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert_eq!(
        std::fs::read(h.config_path()).expect("read config"),
        before_bytes
    );

    for target in [AppPolicy::Normal, AppPolicy::Work, AppPolicy::Occasional] {
        let err = h.coord.set_app_policy(&youtube.package_name, target);
        assert!(matches!(err, Err(CoordinatorError::UnlockWaitRequired)));
        assert_eq!(
            h.coord.app_policy(&youtube.package_name),
            AppPolicy::Distracting
        );
        assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
    }

    let backup = h.block_config_rename_with_dir();
    assert!(matches!(
        h.coord
            .set_app_policy(&maps.package_name, AppPolicy::Occasional),
        Err(CoordinatorError::Storage(_))
    ));
    assert_eq!(h.coord.app_policy(&maps.package_name), AppPolicy::Normal);
    h.restore_config_file(backup);

    h.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session");
    assert!(matches!(
        h.coord.set_app_policy("  ", AppPolicy::Work),
        Err(CoordinatorError::InvalidPackageName)
    ));
    assert!(matches!(
        h.coord
            .set_app_policy(&youtube.package_name, AppPolicy::Normal),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
}

#[test]
fn test_begin_and_confirm_unlock_wait_preconditions_and_resolutions() {
    let mut h = UnlockWaitHarness::new();
    let camera = UnlockWaitHarness::app("com.example.camera", "Main", "Camera");
    let youtube = UnlockWaitHarness::app("com.youtube", "Main", "YouTube");
    let reddit = UnlockWaitHarness::app("com.reddit", "Main", "Reddit");
    let blank = UnlockWaitHarness::app("   ", "Main", "Blank");

    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("mark youtube distracting");
    h.coord
        .set_app_policy(&reddit.package_name, AppPolicy::Distracting)
        .expect("mark reddit distracting");

    assert!(matches!(
        h.coord
            .confirm_unlock_wait(UnlockResolution::TemporaryOneSession),
        Err(CoordinatorError::UnlockWaitNotReady)
    ));
    assert!(matches!(
        h.coord.begin_unlock_wait(camera.clone(), 1000),
        Err(CoordinatorError::UnlockWaitNotAllowed)
    ));
    assert!(h.coord.active_unlock_wait().is_none());

    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("begin youtube wait");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(60)
    );
    assert!(matches!(
        h.coord.begin_unlock_wait(reddit.clone(), 1005),
        Err(CoordinatorError::UnlockWaitNotAllowed)
    ));
    assert_eq!(
        h.coord
            .active_unlock_wait()
            .map(|w| w.app.package_name.as_str()),
        Some("com.youtube")
    );

    h.coord.tick(1018).expect("tick 18s");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(42)
    );
    h.coord.tick(1008).expect("backward skew");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(42)
    );
    assert!(matches!(
        h.coord
            .confirm_unlock_wait(UnlockResolution::TemporaryOneSession),
        Err(CoordinatorError::UnlockWaitNotReady)
    ));
    assert!(matches!(
        h.coord
            .confirm_unlock_wait(UnlockResolution::PermanentNormal),
        Err(CoordinatorError::UnlockWaitNotReady)
    ));

    h.coord.tick(1060).expect("reach zero");
    assert!(h.coord.active_unlock_wait().expect("wait").is_ready());

    let backup = h.block_config_rename_with_dir();
    assert!(matches!(
        h.coord
            .confirm_unlock_wait(UnlockResolution::TemporaryOneSession),
        Err(CoordinatorError::Storage(_))
    ));
    assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(0)
    );
    h.restore_config_file(backup);

    h.coord
        .confirm_unlock_wait(UnlockResolution::TemporaryOneSession)
        .expect("confirm temporary unlock");
    assert!(h.coord.active_unlock_wait().is_none());
    assert_eq!(
        h.coord.app_policy(&youtube.package_name),
        AppPolicy::Distracting
    );
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));

    assert!(matches!(
        h.coord.begin_unlock_wait(youtube.clone(), 1100),
        Err(CoordinatorError::UnlockWaitNotAllowed)
    ));

    h.coord
        .begin_unlock_wait(reddit.clone(), 1100)
        .expect("begin reddit wait");
    h.coord.tick(1160).expect("reach zero");
    h.coord
        .confirm_unlock_wait(UnlockResolution::PermanentNormal)
        .expect("confirm normal");
    assert!(h.coord.active_unlock_wait().is_none());
    assert_eq!(h.coord.app_policy(&reddit.package_name), AppPolicy::Normal);
    assert!(!h.coord.is_temporarily_unlocked(&reddit.package_name));
    assert!(!h
        .coord
        .launcher_config()
        .policies
        .contains_key(&reddit.package_name));

    h.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session");
    assert!(matches!(
        h.coord.begin_unlock_wait(blank, 2000),
        Err(CoordinatorError::InvalidPackageName)
    ));
    assert!(matches!(
        h.coord.begin_unlock_wait(camera, 2000),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
    assert!(matches!(
        h.coord
            .confirm_unlock_wait(UnlockResolution::TemporaryOneSession),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
}

#[test]
fn test_revoke_temporary_unlock_preconditions_and_fail_closed() {
    let mut h = UnlockWaitHarness::new();
    let youtube = UnlockWaitHarness::app("com.youtube", "Main", "YouTube");

    h.coord
        .revoke_temporary_unlock(&youtube.package_name)
        .expect("revoking non-unlocked app is no-op");
    assert!(!h.config_path().exists());

    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("mark youtube distracting");
    h.grant_one_session_unlock(&youtube, 1000);
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));

    let backup = h.block_config_rename_with_dir();
    assert!(matches!(
        h.coord.revoke_temporary_unlock(&youtube.package_name),
        Err(CoordinatorError::Storage(_))
    ));
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
    h.restore_config_file(backup);

    h.coord
        .revoke_temporary_unlock(&youtube.package_name)
        .expect("revoke succeeds");
    assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert_eq!(
        h.coord.app_policy(&youtube.package_name),
        AppPolicy::Distracting
    );

    h.grant_one_session_unlock(&youtube, 1200);
    h.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session");
    assert!(matches!(
        h.coord.revoke_temporary_unlock("  "),
        Err(CoordinatorError::InvalidPackageName)
    ));
    assert!(matches!(
        h.coord.revoke_temporary_unlock(&youtube.package_name),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
}

#[test]
fn test_temporarily_unlocked_visibility_and_launch_gating() {
    let mut h = UnlockWaitHarness::new();
    let camera = UnlockWaitHarness::app("com.example.camera", "Main", "Camera");
    let reddit = UnlockWaitHarness::app("com.reddit", "Main", "Reddit");
    let youtube = UnlockWaitHarness::app("com.youtube", "Main", "YouTube");
    h.seed_apps(vec![camera.clone(), reddit.clone(), youtube.clone()]);

    h.coord
        .set_app_policy(&camera.package_name, AppPolicy::Work)
        .expect("camera work");
    h.coord
        .set_app_policy(&reddit.package_name, AppPolicy::Distracting)
        .expect("reddit distracting");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("youtube distracting");
    h.grant_one_session_unlock(&reddit, 1000);

    assert_eq!(h.coord.visible_apps(), VisibleApps::default());
    assert!(matches!(
        h.coord.request_app_launch(reddit.clone()),
        Err(CoordinatorError::NoActiveSession)
    ));
    assert!(matches!(
        h.coord.request_app_launch(youtube.clone()),
        Err(CoordinatorError::NoActiveSession)
    ));
    assert!(h.platform.launched_apps.lock().unwrap().is_empty());

    let restarted = h.restart();
    assert!(restarted.is_temporarily_unlocked(&reddit.package_name));
    assert!(!restarted.is_temporarily_unlocked(&youtube.package_name));

    h.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session");
    assert_eq!(
        h.coord.visible_apps(),
        VisibleApps {
            work_apps: vec![camera.clone()],
            occasional_apps: Vec::new(),
            all_apps: vec![camera, reddit.clone()],
        }
    );

    assert!(matches!(
        h.coord.request_app_launch(youtube),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
    h.coord
        .request_app_launch(reddit.clone())
        .expect("launch temporarily unlocked app");
    assert_eq!(
        *h.platform.launched_apps.lock().unwrap(),
        vec![(reddit.package_name, reddit.activity_name)]
    );
}

#[test]
fn test_unlock_wait_cancellation_lifecycle_and_overflow_safe_resume() {
    let mut h = UnlockWaitHarness::new();
    let youtube = UnlockWaitHarness::app("com.youtube", "Main", "YouTube");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("mark youtube distracting");

    h.coord
        .navigate_to(ViewRoute::ManageApps)
        .expect("nav manage apps");
    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("begin wait");
    assert!(h.coord.should_apply_nav_event(LauncherNavEvent::Back));
    assert!(h.coord.should_apply_nav_event(LauncherNavEvent::Home));
    assert!(h.coord.should_apply_nav_event(LauncherNavEvent::Pause));
    assert!(h.coord.should_apply_nav_event(LauncherNavEvent::Resume));

    h.coord.on_back_pressed();
    assert!(h.coord.active_unlock_wait().is_none());
    assert_eq!(h.coord.current_route(), ViewRoute::ManageApps);
    h.coord.on_back_pressed();
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    h.coord
        .navigate_to(ViewRoute::ManageApps)
        .expect("nav manage apps");
    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("begin wait");
    h.coord.on_home_pressed();
    assert!(h.coord.active_unlock_wait().is_none());
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    h.coord
        .navigate_to(ViewRoute::ManageApps)
        .expect("nav manage apps");
    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("begin wait");
    h.coord.on_pause_lifecycle();
    assert!(h.coord.active_unlock_wait().is_none());

    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("begin wait");
    h.coord
        .navigate_to(ViewRoute::History)
        .expect("nav history");
    assert!(h.coord.active_unlock_wait().is_none());

    h.coord
        .navigate_to(ViewRoute::ManageApps)
        .expect("nav manage apps");
    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("begin wait");
    h.platform.set_foreground(false);
    assert!(!h.coord.should_tick(1010));
    h.coord.tick(1010).expect("background tick");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(60)
    );
    h.platform.set_foreground(true);
    assert!(h.coord.should_tick(1010));

    h.coord
        .restore_on_launch(1010)
        .expect("idle restore clears wait");
    assert!(h.coord.active_unlock_wait().is_none());

    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("begin wait");
    h.coord
        .start_session(DurationPreset::TenMinutes, 1_010_000)
        .expect("start session cancels wait");
    assert!(h.coord.active_unlock_wait().is_none());
    h.coord.abandon(1020).expect("abandon");

    h.coord
        .begin_unlock_wait(youtube, 1100)
        .expect("begin wait");
    h.coord.tick(1145).expect("advance to 15s left");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(15)
    );
    h.platform.push_nav_event(LauncherNavEvent::Resume);
    let mut host = SimpleHost {
        coord: h.coord.clone(),
    };
    unscreen_app::reconcile_nav_wakeup(&mut host, 1160);
    assert!(host.coord.active_unlock_wait().is_none());
}

#[test]
fn test_auto_relock_on_foreground_completion_restore_and_abandon() {
    let mut h = UnlockWaitHarness::new();
    let youtube = UnlockWaitHarness::app("com.youtube", "Main", "YouTube");
    let reddit = UnlockWaitHarness::app("com.reddit", "Main", "Reddit");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("youtube distracting");
    h.coord
        .set_app_policy(&reddit.package_name, AppPolicy::Distracting)
        .expect("reddit distracting");

    h.grant_one_session_unlock(&youtube, 1000);
    h.grant_one_session_unlock(&reddit, 1100);
    h.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session 1");
    let res = h.coord.tick(2600).expect("complete session 1");
    assert!(matches!(res, Some(SessionTickResult::Completed(_))));
    assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert!(!h.coord.is_temporarily_unlocked(&reddit.package_name));
    let disk_after_complete = h
        .store
        .load_launcher_config()
        .expect("load config after complete");
    assert!(!disk_after_complete.has_temporary_unlocks());

    h.coord.dismiss_completion().expect("dismiss");
    h.grant_one_session_unlock(&youtube, 3000);
    h.grant_one_session_unlock(&reddit, 3100);
    h.coord
        .start_session(DurationPreset::TenMinutes, 4_000_000)
        .expect("start session 2");
    h.coord.abandon(4100).expect("abandon session 2");
    assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert!(!h.coord.is_temporarily_unlocked(&reddit.package_name));
    assert!(!h
        .store
        .load_launcher_config()
        .expect("load config after abandon")
        .has_temporary_unlocks());

    h.grant_one_session_unlock(&youtube, 5000);
    h.coord
        .start_session(DurationPreset::TenMinutes, 6_000_000)
        .expect("start session 3");
    let mut restarted = h.restart();
    let restore = restarted
        .restore_on_launch(6700)
        .expect("background completion restore");
    assert!(matches!(restore, SessionRestoreResult::CompletedJustNow(_)));
    assert!(!restarted.is_temporarily_unlocked(&youtube.package_name));
    assert!(!h
        .store
        .load_launcher_config()
        .expect("load config after restore")
        .has_temporary_unlocks());
}

#[test]
fn test_auto_relock_storage_failure_is_fail_closed_and_retries_cleanly() {
    let mut h = UnlockWaitHarness::new();
    let youtube = UnlockWaitHarness::app("com.youtube", "Main", "YouTube");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("youtube distracting");
    h.grant_one_session_unlock(&youtube, 1000);
    h.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session");
    h.coord.tick(2100).expect("tick 100s");
    assert_eq!(
        h.coord
            .active_session()
            .expect("active")
            .last_known_remaining_secs,
        500
    );

    let backup = h.block_config_rename_with_dir();
    assert!(matches!(
        h.coord.tick(2600),
        Err(CoordinatorError::Storage(_))
    ));
    let active_after_tick_err = h.coord.active_session().expect("session remains active");
    assert_eq!(active_after_tick_err.state, SessionState::Active);
    assert_eq!(active_after_tick_err.last_known_remaining_secs, 500);
    assert!(h.coord.completed_session().is_none());
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert!(h.store.load_active().expect("load active").is_some());
    assert!(h.coord.load_history().expect("history").is_empty());
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 0);
    assert_eq!(*h.platform.haptic_count.lock().unwrap(), 0);
    assert_eq!(*h.platform.sound_count.lock().unwrap(), 0);

    assert!(matches!(
        h.coord.abandon(2200),
        Err(CoordinatorError::Storage(_))
    ));
    assert!(h.coord.active_session().is_some());
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert!(h.store.load_active().expect("load active").is_some());
    assert!(h.coord.load_history().expect("history").is_empty());
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 0);

    h.restore_config_file(backup);
    let retried = h.coord.tick(2600).expect("retry completion succeeds");
    assert!(matches!(retried, Some(SessionTickResult::Completed(_))));
    assert!(h.coord.active_session().is_none());
    assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert_eq!(h.coord.load_history().expect("history").len(), 1);
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 1);
}

#[test]
fn test_restore_completion_storage_failure_is_fail_closed() {
    let mut h = UnlockWaitHarness::new();
    let youtube = UnlockWaitHarness::app("com.youtube", "Main", "YouTube");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("youtube distracting");
    h.grant_one_session_unlock(&youtube, 1000);
    h.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session");

    let mut restarted = h.restart();
    h.set_base_dir_readonly(true);
    let result = restarted.restore_on_launch(2700);
    assert!(matches!(result, Err(CoordinatorError::Storage(_))));
    assert!(restarted.active_session().is_none());
    assert!(restarted.completed_session().is_none());
    assert!(restarted.is_temporarily_unlocked(&youtube.package_name));
    assert!(h.store.load_active().expect("load active").is_some());
    assert!(restarted.load_history().expect("history").is_empty());
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 0);

    h.set_base_dir_readonly(false);
    let retried = restarted
        .restore_on_launch(2700)
        .expect("retry restore succeeds");
    assert!(matches!(retried, SessionRestoreResult::CompletedJustNow(_)));
    assert!(!restarted.is_temporarily_unlocked(&youtube.package_name));
    assert_eq!(restarted.load_history().expect("history").len(), 1);
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 1);
}

#[test]
fn test_zero_write_guard_when_no_temporary_unlocks_exist() {
    let mut h = UnlockWaitHarness::new();
    std::fs::write(h.config_path(), b"{unreadable").expect("write unreadable config");
    h.coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start session");
    h.coord.tick(1600).expect("complete without writing config");
    assert_eq!(
        std::fs::read_to_string(h.config_path()).expect("read config"),
        "{unreadable"
    );

    h.coord.dismiss_completion().expect("dismiss");
    h.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session 2");
    h.coord
        .abandon(2100)
        .expect("abandon without writing config");
    assert_eq!(
        std::fs::read_to_string(h.config_path()).expect("read config"),
        "{unreadable"
    );
}
