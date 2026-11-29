use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::tempdir;
use unscreen_app::coordinator::{
    CoordinatorError, LaunchOutcome, SessionCoordinator, ViewRoute, VisibleApps,
};
use unscreen_app::platform::DesktopMockPlatform;
use unscreen_app::NavCoordinatorHost;
use unscreen_core::{
    AppPolicy, DurationPreset, InstalledApp, JsonStore, LauncherConfig, LauncherNavEvent,
    PlatformError, PlatformServices, SessionRestoreResult, SessionState, SessionTickResult,
};

#[test]
fn test_ac_2_2_start_tick_restore_complete_idempotent() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let mut coordinator = SessionCoordinator::new(store.clone(), platform.clone());

    // 1. Start session (preset 20m, 1200s duration, start at 1000s epoch)
    let session = coordinator
        .start_session(DurationPreset::TwentyMinutes, 1_000_000)
        .expect("start session");
    assert_eq!(session.started_at_epoch_secs, 1000);
    assert_eq!(session.target_end_epoch_secs, 2200);
    assert_eq!(session.last_known_remaining_secs, 1200);

    // Verify alarm scheduled
    let alarms = platform.scheduled_alarms.lock().unwrap().clone();
    assert_eq!(alarms.len(), 1);
    assert_eq!(alarms[0], (1_000_000, 2200));
    assert_eq!(*platform.notification_cancel_count.lock().unwrap(), 1);

    // Concurrency check: starting another session while active returns AlreadyActive
    let err = coordinator.start_session(DurationPreset::TenMinutes, 1_000_000);
    assert!(matches!(err, Err(CoordinatorError::AlreadyActive)));

    // 2. Tick forward by 500s (at epoch 1500s)
    let tick = coordinator.tick(1500).expect("tick");
    match tick {
        Some(SessionTickResult::Running { remaining_secs }) => {
            assert_eq!(remaining_secs, 700);
        }
        other => panic!("expected running tick, got {:?}", other),
    }

    // 3. Simulate process death & launch restore at epoch 1600s
    let mut restarted_coordinator = SessionCoordinator::new(store.clone(), platform.clone());
    let restore = restarted_coordinator
        .restore_on_launch(1600)
        .expect("restore");
    match restore {
        SessionRestoreResult::Resumed(resumed) => {
            assert_eq!(resumed.last_known_remaining_secs, 600);
        }
        other => panic!("expected resumed session, got {:?}", other),
    }

    // Alarm should have been re-registered upon launch restore, but notification is NOT cancelled
    assert_eq!(platform.scheduled_alarms.lock().unwrap().len(), 2);
    assert_eq!(*platform.notification_cancel_count.lock().unwrap(), 1);

    // 4. Tick to completion at epoch 2200s (foreground completion)
    let comp_tick = restarted_coordinator.tick(2200).expect("completion tick");
    match comp_tick {
        Some(SessionTickResult::Completed(log)) => {
            assert_eq!(log.state, SessionState::Completed);
            assert_eq!(log.planned_secs, 1200);
            assert_eq!(log.elapsed_secs, 1200);
            assert_eq!(log.ended_at_epoch_secs, 2200);
        }
        other => panic!("expected completion tick, got {:?}", other),
    }

    assert!(restarted_coordinator.active_session().is_none());
    assert!(restarted_coordinator.completed_session().is_some());

    // Sensory cues fired because live tick was at 2200 <= 2200 + 2; notification remains untouched
    assert_eq!(*platform.haptic_count.lock().unwrap(), 1);
    assert_eq!(*platform.sound_count.lock().unwrap(), 1);
    assert_eq!(*platform.alarm_cancel_count.lock().unwrap(), 1);
    assert_eq!(*platform.notification_cancel_count.lock().unwrap(), 1);

    // Dismiss completion explicitly cancels notification
    restarted_coordinator
        .dismiss_completion()
        .expect("dismiss completion");
    assert_eq!(*platform.notification_cancel_count.lock().unwrap(), 2);

    // 5. Verify history and idempotency
    let history = restarted_coordinator.load_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].id, 1_000_000);

    // Active file should be cleared
    assert!(store.load_active().expect("load active").is_none());

    // Further restore_on_launch returns Idle and does not duplicate history
    let idle_restore = restarted_coordinator
        .restore_on_launch(2300)
        .expect("idle restore");
    assert_eq!(idle_restore, SessionRestoreResult::Idle);
    assert_eq!(
        restarted_coordinator.load_history().expect("history").len(),
        1
    );
}

#[test]
fn test_ac_2_3_stale_resume_sensory_suppression() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    // Case 1: Live foreground zero-crossing (current <= ended + 2) triggers cues
    {
        let mut coord = SessionCoordinator::new(store.clone(), platform.clone());
        coord
            .start_session(DurationPreset::TenMinutes, 100_000)
            .expect("start"); // start 100s, end 700s
        let res = coord.tick(701).expect("tick"); // 701 <= 700 + 2
        assert!(matches!(res, Some(SessionTickResult::Completed(_))));
        assert_eq!(*platform.haptic_count.lock().unwrap(), 1);
        assert_eq!(*platform.sound_count.lock().unwrap(), 1);
    }

    // Case 2: Stale resume tick (> 2s past target end) suppresses sensory cues
    {
        let mut coord = SessionCoordinator::new(store.clone(), platform.clone());
        coord
            .start_session(DurationPreset::TenMinutes, 200_000)
            .expect("start"); // start 200s, end 800s
        let res = coord.tick(810).expect("tick"); // 810 > 800 + 2 (10 seconds late)
        assert!(matches!(res, Some(SessionTickResult::Completed(_))));
        // Counters should NOT have increased
        assert_eq!(*platform.haptic_count.lock().unwrap(), 1);
        assert_eq!(*platform.sound_count.lock().unwrap(), 1);
    }
}

#[test]
fn test_ac_2_4_gentle_friction_quit_lifecycle() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let mut coord = SessionCoordinator::new(store.clone(), platform.clone());
    coord
        .start_session(DurationPreset::ThirtyMinutes, 1_000_000)
        .expect("start"); // 1000s to 2800s (1800s duration)

    // Simulating user opening Gentle Friction modal at 1500s:
    // Modal display is UI state; coordinator session MUST remain intact and active
    assert!(coord.active_session().is_some());
    assert_eq!(
        coord.active_session().unwrap().last_known_remaining_secs,
        1800
    );

    // Ticks continue while modal is visible
    let tick = coord.tick(1500).expect("tick");
    assert!(matches!(
        tick,
        Some(SessionTickResult::Running {
            remaining_secs: 1300
        })
    ));
    assert!(coord.active_session().is_some());

    // Operator taps "Keep Focusing" (cancels dialog): active session continues undisturbed
    assert!(coord.active_session().is_some());

    // Operator opens modal again and confirms "Give Up" / abandon at 1600s
    let abandon_log = coord.abandon(1600).expect("abandon");
    assert!(abandon_log.is_some());
    let log = abandon_log.unwrap();
    assert_eq!(log.state, SessionState::Abandoned);
    assert_eq!(log.planned_secs, 1800);
    assert_eq!(log.elapsed_secs, 600); // 1600 - 1000 = 600s

    // Session is now ended
    assert!(coord.active_session().is_none());
    assert!(store.load_active().expect("load active").is_none());

    // Alarm was cancelled
    assert_eq!(*platform.alarm_cancel_count.lock().unwrap(), 1);

    // History contains the abandoned session
    let history = coord.load_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].state, SessionState::Abandoned);
}

#[test]
fn test_background_tick_suspension_preserves_active_session() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let mut coordinator = SessionCoordinator::new(store.clone(), platform.clone());
    coordinator
        .start_session(DurationPreset::TwentyMinutes, 1_000_000)
        .expect("start session");

    // Session is active on disk and in memory
    assert!(store.load_active().expect("load active").is_some());
    assert!(coordinator.active_session().is_some());

    // Transition to background
    platform.set_foreground(false);
    assert!(!coordinator.is_foreground());

    // Tick past expiration while backgrounded (epoch 3000 > target 2200)
    let tick_res = coordinator.tick(3000).expect("background tick");
    assert_eq!(tick_res, None);

    // B-02: active_session.json is preserved on disk!
    let active_disk = store.load_active().expect("load active");
    assert!(active_disk.is_some());
    assert_eq!(active_disk.unwrap().id, 1_000_000);

    // No live sensory cues fired in background
    assert_eq!(*platform.haptic_count.lock().unwrap(), 0);
    assert_eq!(*platform.sound_count.lock().unwrap(), 0);

    // History is still empty
    assert!(coordinator.load_history().expect("history").is_empty());

    // Foreground return
    platform.set_foreground(true);
    assert!(coordinator.is_foreground());

    // First foreground tick reconciles completion
    let fg_tick = coordinator.tick(3001).expect("foreground tick");
    assert!(matches!(fg_tick, Some(SessionTickResult::Completed(_))));

    // Active session removed from disk, added to history
    assert!(store.load_active().expect("load active").is_none());
    assert_eq!(coordinator.load_history().expect("history").len(), 1);
    assert!(coordinator.completed_session().is_some());
}

#[test]
fn test_timezone_offset_affects_daily_summaries() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());
    let mut coordinator = SessionCoordinator::new(store.clone(), platform.clone());

    // Session 1: starts at epoch 1_000s (UTC day 0: 1000 / 86400 = 0), 10m preset (600s duration)
    coordinator
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start session 1");
    coordinator.tick(1600).expect("tick complete 1");
    coordinator
        .dismiss_completion()
        .expect("dismiss completion 1");

    // Session 2: starts at epoch 80_000s (UTC day 0: 80000 / 86400 = 0), 10m preset (600s duration)
    coordinator
        .start_session(DurationPreset::TenMinutes, 80_000_000)
        .expect("start session 2");
    coordinator.tick(80600).expect("tick complete 2");
    coordinator
        .dismiss_completion()
        .expect("dismiss completion 2");

    // 1. With UTC offset = 0, both sessions fall into the same UTC day bucket (day 0)
    platform.set_utc_offset_secs(0);
    let offset_utc = coordinator.local_timezone_offset_secs(0);
    assert_eq!(offset_utc, 0);
    let summaries_utc = coordinator
        .load_daily_summaries(offset_utc)
        .expect("load daily summaries UTC");
    assert_eq!(summaries_utc.len(), 1);
    assert_eq!(summaries_utc[0].date_epoch_day, 0);
    assert_eq!(summaries_utc[0].total_attempts, 2);
    assert_eq!(summaries_utc[0].total_completed_minutes, 20);

    // 2. With positive non-zero UTC offset (+28800s, UTC+8):
    // Session 1: local epoch = 1000 + 28800 = 29800 -> day 0 (29800 / 86400 = 0)
    // Session 2: local epoch = 80000 + 28800 = 108800 -> day 1 (108800 / 86400 = 1)
    // Completed sessions are partitioned into distinct local day buckets (Day 1 and Day 0)
    platform.set_utc_offset_secs(28800);
    let offset_plus_8 = coordinator.local_timezone_offset_secs(0);
    assert_eq!(offset_plus_8, 28800);
    let summaries_plus_8 = coordinator
        .load_daily_summaries(offset_plus_8)
        .expect("load daily summaries UTC+8");
    assert_eq!(summaries_plus_8.len(), 2);
    // Summaries are sorted chronologically descending by date_epoch_day
    assert_eq!(summaries_plus_8[0].date_epoch_day, 1);
    assert_eq!(summaries_plus_8[0].total_attempts, 1);
    assert_eq!(summaries_plus_8[0].total_completed_minutes, 10);
    assert_eq!(summaries_plus_8[1].date_epoch_day, 0);
    assert_eq!(summaries_plus_8[1].total_attempts, 1);
    assert_eq!(summaries_plus_8[1].total_completed_minutes, 10);

    // 3. With negative non-zero UTC offset (-7200s, UTC-2):
    // Session 1: local epoch = 1000 - 7200 = -6200 -> day -1 (-6200 div_euclid 86400 = -1)
    // Session 2: local epoch = 80000 - 7200 = 72800 -> day 0 (72800 / 86400 = 0)
    // Completed sessions are partitioned into distinct local day buckets (Day 0 and Day -1)
    platform.set_utc_offset_secs(-7200);
    let offset_minus_2 = coordinator.local_timezone_offset_secs(0);
    assert_eq!(offset_minus_2, -7200);
    let summaries_minus_2 = coordinator
        .load_daily_summaries(offset_minus_2)
        .expect("load daily summaries UTC-2");
    assert_eq!(summaries_minus_2.len(), 2);
    assert_eq!(summaries_minus_2[0].date_epoch_day, 0);
    assert_eq!(summaries_minus_2[0].total_attempts, 1);
    assert_eq!(summaries_minus_2[0].total_completed_minutes, 10);
    assert_eq!(summaries_minus_2[1].date_epoch_day, -1);
    assert_eq!(summaries_minus_2[1].total_attempts, 1);
    assert_eq!(summaries_minus_2[1].total_completed_minutes, 10);
}

#[test]
fn test_daily_summaries_relative_date_formatting() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());
    let mut coordinator = SessionCoordinator::new(store.clone(), platform.clone());

    // Setup completed sessions across Day 0, Day -1, Day -2 using negative UTC offset (-172800 = -2 days)
    // Session on Day -2 (started at 1000s UTC -> local epoch: 1000 - 172800 = -171800 -> day -2)
    coordinator
        .start_session(DurationPreset::TenMinutes, 1000 * 1000)
        .expect("start session day -2");
    coordinator.tick(1600).expect("complete session day -2");
    coordinator
        .dismiss_completion()
        .expect("dismiss session day -2");

    // Session on Day -1 (started at 87400s UTC -> local epoch: 87400 - 172800 = -85400 -> day -1)
    coordinator
        .start_session(DurationPreset::TenMinutes, 87400 * 1000)
        .expect("start session day -1");
    coordinator.tick(88000).expect("complete session day -1");
    coordinator
        .dismiss_completion()
        .expect("dismiss session day -1");

    // Session on Day 0 (started at 173800s UTC -> local epoch: 173800 - 172800 = 1000 -> day 0)
    coordinator
        .start_session(DurationPreset::TenMinutes, 173800 * 1000)
        .expect("start session day 0");
    coordinator.tick(174400).expect("complete session day 0");
    coordinator
        .dismiss_completion()
        .expect("dismiss session day 0");

    let offset = -172800;
    platform.set_utc_offset_secs(offset);
    let current_offset = coordinator.local_timezone_offset_secs(173800);
    assert_eq!(current_offset, offset);

    let current_epoch_day = unscreen_core::epoch_secs_to_epoch_day(173800, current_offset);
    assert_eq!(current_epoch_day, 0);

    let summaries = coordinator
        .load_daily_summaries(current_offset)
        .expect("load daily summaries");
    assert_eq!(summaries.len(), 3);
    assert_eq!(summaries[0].date_epoch_day, 0);
    assert_eq!(summaries[1].date_epoch_day, -1);
    assert_eq!(summaries[2].date_epoch_day, -2);

    let labels: Vec<String> = summaries
        .iter()
        .map(|s| unscreen_core::format_relative_epoch_day(s.date_epoch_day, current_epoch_day))
        .collect();

    assert_eq!(labels, vec!["Today", "Yesterday", "1969-12-30"]);
}

fn sample_app(package_name: &str, activity_name: &str, label: &str) -> InstalledApp {
    InstalledApp {
        package_name: package_name.to_string(),
        activity_name: activity_name.to_string(),
        label: label.to_string(),
    }
}

#[test]
fn test_launcher_oc_l1_refresh_installed_apps_sorts_and_preserves_on_error() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    platform.set_installed_apps(vec![
        sample_app("com.youtube", "Main", "YouTube"),
        sample_app("com.unscreen", "MainActivity", "Unscreen"),
        sample_app("com.example.alpha", "Main", "alpha"),
        sample_app("com.example.camera", "Main", "Camera"),
    ]);

    let mut coord = SessionCoordinator::new(store, platform.clone());
    assert!(coord.installed_apps().is_empty());

    // query_sorted_installed_apps returns sorted apps without mutating coord.installed_apps()
    let sorted = coord.query_sorted_installed_apps().expect("query succeeds");
    assert!(coord.installed_apps().is_empty());
    assert_eq!(
        sorted
            .as_slice()
            .iter()
            .map(|a| a.label.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "Camera", "YouTube"]
    );

    coord.apply_sorted_installed_apps(sorted);

    let labels: Vec<&str> = coord
        .installed_apps()
        .iter()
        .map(|a| a.label.as_str())
        .collect();
    assert_eq!(labels, vec!["alpha", "Camera", "YouTube"]);

    // On platform error, previous installed_apps is preserved
    platform.set_fail_launcher(true);
    let err = coord.query_sorted_installed_apps();
    assert!(matches!(
        err,
        Err(CoordinatorError::Platform(PlatformError::Launcher(_)))
    ));
    let labels_after: Vec<&str> = coord
        .installed_apps()
        .iter()
        .map(|a| a.label.as_str())
        .collect();
    assert_eq!(labels_after, vec!["alpha", "Camera", "YouTube"]);
}

#[test]
fn test_launcher_oc_l2_and_oc_l3_policy_persistence_and_focus_filtering() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let camera = sample_app("com.example.camera", "Main", "Camera");
    let maps = sample_app("com.example.maps", "Main", "Maps");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    platform.set_installed_apps(vec![
        youtube.clone(),
        maps.clone(),
        camera.clone(),
        alpha.clone(),
    ]);

    let mut coord = SessionCoordinator::new(store.clone(), platform.clone());
    let sorted = coord.query_sorted_installed_apps().expect("refresh");
    coord.apply_sorted_installed_apps(sorted);

    // Empty / whitespace package names are rejected
    assert!(matches!(
        coord.set_app_policy("   ", AppPolicy::Work),
        Err(CoordinatorError::InvalidPackageName)
    ));

    // Set policies and verify persistence across restart & restore_on_launch(Idle)
    coord
        .set_app_policy("com.example.camera", AppPolicy::Work)
        .expect("mark camera work");
    coord
        .set_app_policy("com.example.maps", AppPolicy::Occasional)
        .expect("mark maps occasional");
    coord
        .set_app_policy("com.youtube", AppPolicy::Distracting)
        .expect("mark youtube distracting");

    assert_eq!(coord.app_policy("com.example.camera"), AppPolicy::Work);
    assert_eq!(coord.app_policy("com.example.maps"), AppPolicy::Occasional);
    assert_eq!(coord.app_policy("com.youtube"), AppPolicy::Distracting);
    assert_eq!(coord.app_policy("com.example.alpha"), AppPolicy::Normal);
    assert_eq!(coord.launcher_config().policies.len(), 3);

    // Idle visible_apps: work = [Camera], occasional = [Maps], all = [alpha, Camera, Maps, YouTube]
    assert_eq!(
        coord.visible_apps(),
        VisibleApps {
            work_apps: vec![camera.clone()],
            occasional_apps: vec![maps.clone()],
            all_apps: vec![alpha.clone(), camera.clone(), maps.clone(), youtube.clone()],
        }
    );

    // Restart coordinator and verify persisted config reloads on new() and restore_on_launch()
    let mut restarted = SessionCoordinator::new(store.clone(), platform.clone());
    assert_eq!(restarted.app_policy("com.example.camera"), AppPolicy::Work);
    assert_eq!(
        restarted.app_policy("com.example.maps"),
        AppPolicy::Occasional
    );
    assert_eq!(restarted.app_policy("com.youtube"), AppPolicy::Distracting);

    // Modify config on disk and verify restore_on_launch reloads even on Idle
    let mut disk_cfg = LauncherConfig::default();
    disk_cfg.set_policy("com.example.alpha", AppPolicy::Work);
    disk_cfg.set_policy("com.example.maps", AppPolicy::Occasional);
    disk_cfg.set_policy("com.youtube", AppPolicy::Distracting);
    store
        .save_launcher_config(&disk_cfg)
        .expect("save updated config");
    assert_eq!(
        restarted.restore_on_launch(1000).expect("restore idle"),
        SessionRestoreResult::Idle
    );
    assert_eq!(restarted.app_policy("com.example.alpha"), AppPolicy::Work);
    assert_eq!(
        restarted.app_policy("com.example.maps"),
        AppPolicy::Occasional
    );
    assert_eq!(
        restarted.app_policy("com.example.camera"),
        AppPolicy::Normal
    );

    // Start focus session: Distracting apps are hard-hidden & policy changes / ManageApps blocked
    let sorted = restarted.query_sorted_installed_apps().expect("refresh");
    restarted.apply_sorted_installed_apps(sorted);
    restarted
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start session");

    assert_eq!(
        restarted.visible_apps(),
        VisibleApps {
            work_apps: vec![alpha.clone()],
            occasional_apps: vec![maps.clone()],
            all_apps: vec![alpha, camera, maps],
        }
    );

    assert!(matches!(
        restarted.set_app_policy("com.youtube", AppPolicy::Normal),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
    assert_eq!(restarted.app_policy("com.youtube"), AppPolicy::Distracting);
    assert!(matches!(
        restarted.navigate_to(ViewRoute::ManageApps),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
}

#[test]
fn test_launcher_corrupt_config_boot_fallback() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    std::fs::write(
        tmp.path().join(JsonStore::LAUNCHER_CONFIG_FILE),
        b"{corrupt json",
    )
    .expect("write corrupt config");

    let mut coord = SessionCoordinator::new(store, platform);
    assert!(coord.launcher_config().policies.is_empty());
    assert_eq!(coord.app_policy("com.youtube"), AppPolicy::Normal);
    assert_eq!(
        coord.restore_on_launch(1000).expect("restore"),
        SessionRestoreResult::Idle
    );
    assert!(coord.launcher_config().policies.is_empty());
}

#[test]
fn test_launcher_oc_l4_l5_deliberate_pause_and_saturating_duration() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let camera = sample_app("com.example.camera", "CameraMain", "Camera");
    let maps = sample_app("com.example.maps", "MapsMain", "Maps");
    let youtube = sample_app("com.youtube", "YouTubeMain", "YouTube");

    let mut coord = SessionCoordinator::new(store, platform.clone());
    coord
        .set_app_policy("com.example.camera", AppPolicy::Work)
        .expect("mark camera work");
    coord
        .set_app_policy("com.example.maps", AppPolicy::Occasional)
        .expect("mark maps occasional");
    coord
        .set_app_policy("com.youtube", AppPolicy::Distracting)
        .expect("mark youtube distracting");

    // 1. Work and Occasional apps launch immediately, reset route to Home, and collapse drawer
    coord.navigate_to(ViewRoute::AllApps).expect("nav all apps");
    let t0 = Instant::now();
    let outcome = coord
        .request_app_launch(camera, t0)
        .expect("launch work app");
    assert_eq!(outcome, LaunchOutcome::Launched);
    assert_eq!(coord.current_route(), ViewRoute::Home);
    assert_eq!(
        *platform.launched_apps.lock().unwrap(),
        vec![("com.example.camera".into(), "CameraMain".into())]
    );

    coord.set_occasional_drawer_open(true);
    let occasional_outcome = coord
        .request_app_launch(maps, t0)
        .expect("launch occasional app");
    assert_eq!(occasional_outcome, LaunchOutcome::Launched);
    assert_eq!(coord.current_route(), ViewRoute::Home);
    assert!(!coord.occasional_drawer_open());
    assert_eq!(platform.launched_apps.lock().unwrap().len(), 2);

    // 2. Confirming with no pending pause returns NoPendingPause
    assert!(matches!(
        coord.confirm_deliberate_pause(t0),
        Err(CoordinatorError::NoPendingPause)
    ));
    assert_eq!(coord.pause_remaining_secs(t0), None);

    // 3. Distracting app outside focus initiates 5s DeliberatePause
    coord.navigate_to(ViewRoute::AllApps).expect("nav all apps");
    let started_at = t0 + Duration::from_secs(10);
    let outcome = coord
        .request_app_launch(youtube.clone(), started_at)
        .expect("trigger pause");
    assert_eq!(outcome, LaunchOutcome::PendingPause);
    assert_eq!(coord.current_route(), ViewRoute::DeliberatePause);
    assert_eq!(coord.pending_pause().map(|p| &p.app), Some(&youtube));

    // Backward Instant / earlier timestamp saturates via saturating_duration_since
    assert_eq!(coord.pause_remaining_secs(t0), Some(5));
    assert!(matches!(
        coord.confirm_deliberate_pause(t0),
        Err(CoordinatorError::PauseNotElapsed)
    ));

    // At +4s, still 1s remaining and PauseNotElapsed
    let t_4s = started_at + Duration::from_secs(4);
    assert_eq!(coord.pause_remaining_secs(t_4s), Some(1));
    assert!(matches!(
        coord.confirm_deliberate_pause(t_4s),
        Err(CoordinatorError::PauseNotElapsed)
    ));
    assert_eq!(platform.launched_apps.lock().unwrap().len(), 2);

    // At +5s, remaining is 0 and confirm launches YouTube and resets route to Home
    let t_5s = started_at + Duration::from_secs(5);
    assert_eq!(coord.pause_remaining_secs(t_5s), Some(0));
    coord
        .confirm_deliberate_pause(t_5s)
        .expect("confirm after 5s");
    assert!(coord.pending_pause().is_none());
    assert_eq!(coord.current_route(), ViewRoute::Home);
    assert_eq!(platform.launched_apps.lock().unwrap().len(), 3);
    assert_eq!(
        platform.launched_apps.lock().unwrap()[2],
        ("com.youtube".into(), "YouTubeMain".into())
    );

    // 4. During active focus session, Distracting app launch is BlockedDuringFocus
    coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start session");
    assert!(matches!(
        coord.request_app_launch(youtube, t_5s),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
    assert!(coord.pending_pause().is_none());
}

#[test]
fn test_launcher_oc_l5b_l6_l7_l8_navigation_and_lifecycle_reconciliation() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let youtube = sample_app("com.youtube", "YouTubeMain", "YouTube");
    let mut coord = SessionCoordinator::new(store.clone(), platform.clone());
    coord
        .set_app_policy("com.youtube", AppPolicy::Distracting)
        .expect("mark distracting");

    // poll_nav_event delegates to platform
    platform.push_nav_event(LauncherNavEvent::Home);
    assert_eq!(coord.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(coord.poll_nav_event(), None);

    // Cancel deliberate pause returns to AllApps
    let t0 = Instant::now();
    coord.navigate_to(ViewRoute::AllApps).expect("nav all apps");
    coord
        .request_app_launch(youtube.clone(), t0)
        .expect("start pause");
    assert_eq!(coord.current_route(), ViewRoute::DeliberatePause);
    coord.cancel_deliberate_pause();
    assert!(coord.pending_pause().is_none());
    assert_eq!(coord.current_route(), ViewRoute::AllApps);

    // on_pause_lifecycle aborts active deliberate pause
    coord
        .request_app_launch(youtube.clone(), t0)
        .expect("start pause");
    coord.on_pause_lifecycle();
    assert!(coord.pending_pause().is_none());
    assert_eq!(coord.current_route(), ViewRoute::AllApps);

    // on_back_pressed from DeliberatePause -> AllApps -> Home -> no-op on Home
    coord
        .request_app_launch(youtube.clone(), t0)
        .expect("start pause");
    coord.on_back_pressed();
    assert_eq!(coord.current_route(), ViewRoute::AllApps);
    coord.on_back_pressed();
    assert_eq!(coord.current_route(), ViewRoute::Home);
    coord.on_back_pressed();
    assert_eq!(coord.current_route(), ViewRoute::Home);

    // Back from ManageApps and History returns to Home
    coord
        .navigate_to(ViewRoute::ManageApps)
        .expect("nav manage apps");
    coord.on_back_pressed();
    assert_eq!(coord.current_route(), ViewRoute::Home);

    coord.navigate_to(ViewRoute::History).expect("nav history");
    coord.on_back_pressed();
    assert_eq!(coord.current_route(), ViewRoute::Home);

    // on_home_pressed clears pending_pause and friction_dialog_open, returns to Home
    coord.request_app_launch(youtube, t0).expect("start pause");
    coord.set_friction_dialog_open(true);
    coord.on_home_pressed();
    assert!(coord.pending_pause().is_none());
    assert!(!coord.friction_dialog_open());
    assert_eq!(coord.current_route(), ViewRoute::Home);

    // During active session: friction dialog closes first on Back before route changes
    coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start session");
    coord.navigate_to(ViewRoute::AllApps).expect("nav all apps");
    coord.set_friction_dialog_open(true);
    coord.on_back_pressed();
    assert!(!coord.friction_dialog_open());
    assert_eq!(coord.current_route(), ViewRoute::AllApps);
    coord.on_back_pressed();
    assert_eq!(coord.current_route(), ViewRoute::Home);

    // Tick to completion resets route from AllApps to Home, and Back dismisses completion
    coord.navigate_to(ViewRoute::AllApps).expect("nav all apps");
    coord.tick(1600).expect("complete session");
    assert_eq!(coord.current_route(), ViewRoute::Home);
    assert!(coord.completed_session().is_some());
    coord.on_back_pressed();
    assert!(coord.completed_session().is_none());
    assert_eq!(coord.current_route(), ViewRoute::Home);

    // Abandon resets route from AllApps to Home
    coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start session 2");
    coord.navigate_to(ViewRoute::AllApps).expect("nav all apps");
    coord.abandon(2100).expect("abandon");
    assert_eq!(coord.current_route(), ViewRoute::Home);

    // restore_on_launch Resumed resets route to Home
    coord
        .start_session(DurationPreset::TenMinutes, 3_000_000)
        .expect("start session 3");
    let mut restored = SessionCoordinator::new(store, platform);
    restored
        .navigate_to(ViewRoute::History)
        .expect("nav history");
    let res = restored.restore_on_launch(3100).expect("restore");
    assert!(matches!(res, SessionRestoreResult::Resumed(_)));
    assert_eq!(restored.current_route(), ViewRoute::Home);
}

#[test]
fn test_should_apply_nav_event_noop_and_active_transitions() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());
    let youtube = sample_app("com.youtube", "YouTubeMain", "YouTube");

    let mut coord = SessionCoordinator::new(store, platform);
    coord
        .set_app_policy("com.youtube", AppPolicy::Distracting)
        .expect("mark distracting");

    // On Home route with no pending pause, no friction dialog, no active/completed session:
    assert_eq!(coord.current_route(), ViewRoute::Home);
    assert!(coord.pending_pause().is_none());
    assert!(!coord.friction_dialog_open());
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Home));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Back));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Pause));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Resume));

    // Completed session on Home: Back returns true (to dismiss), Home returns false
    coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start");
    coord.tick(1600).expect("complete");
    assert!(coord.completed_session().is_some());
    assert_eq!(coord.current_route(), ViewRoute::Home);
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Home));
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Back));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Pause));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Resume));

    coord.dismiss_completion().expect("dismiss");

    // Modal open: both Home and Back return true; Pause and Resume return false
    coord.set_friction_dialog_open(true);
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Home));
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Back));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Pause));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Resume));
    coord.set_friction_dialog_open(false);

    // Sub-route navigation: Home and Back return true; Pause and Resume return false
    for route in [
        ViewRoute::AllApps,
        ViewRoute::ManageApps,
        ViewRoute::History,
    ] {
        coord.navigate_to(route).expect("nav subroute");
        assert!(coord.should_apply_nav_event(LauncherNavEvent::Home));
        assert!(coord.should_apply_nav_event(LauncherNavEvent::Back));
        assert!(!coord.should_apply_nav_event(LauncherNavEvent::Pause));
        assert!(!coord.should_apply_nav_event(LauncherNavEvent::Resume));
    }

    // Deliberate pause: Pause, Home, Back return true; Resume returns false
    coord
        .request_app_launch(youtube, Instant::now())
        .expect("launch");
    assert_eq!(coord.current_route(), ViewRoute::DeliberatePause);
    assert!(coord.pending_pause().is_some());
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Pause));
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Home));
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Back));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Resume));
}

#[test]
fn test_backgrounded_poll_nav_event_gating() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());
    let coord = SessionCoordinator::new(store, platform.clone());

    // Initially foregrounded
    assert!(coord.is_foreground());

    // Transition to background
    platform.set_foreground(false);
    assert!(!coord.is_foreground());

    // Queue events while backgrounded
    platform.push_nav_event(LauncherNavEvent::Pause);
    platform.push_nav_event(LauncherNavEvent::Home);

    // Backgrounded poll returns None even though events are queued
    assert_eq!(coord.poll_nav_event(), None);
    assert_eq!(coord.poll_nav_event(), None);

    // Transition back to foreground
    platform.set_foreground(true);
    assert!(coord.is_foreground());

    // Now events are drained in FIFO order
    assert_eq!(coord.poll_nav_event(), Some(LauncherNavEvent::Pause));
    assert_eq!(coord.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(coord.poll_nav_event(), None);

    // Requeuing an unhandled event pushes it ahead of other events
    platform.push_nav_event(LauncherNavEvent::Home);
    coord.requeue_nav_event(LauncherNavEvent::Back);
    assert_eq!(coord.poll_nav_event(), Some(LauncherNavEvent::Back));
    assert_eq!(coord.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(coord.poll_nav_event(), None);
}

#[test]
fn test_foreground_continuity_and_epoch_in_confirm_deliberate_pause() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());
    let youtube = sample_app("com.youtube", "YouTubeMain", "YouTube");

    let mut coord = SessionCoordinator::new(store.clone(), platform.clone());
    coord
        .set_app_policy("com.youtube", AppPolicy::Distracting)
        .expect("mark distracting");

    // 1. Returns BlockedDuringFocus when active_session is running
    coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start");
    let err = coord.confirm_deliberate_pause(Instant::now());
    assert!(matches!(err, Err(CoordinatorError::BlockedDuringFocus)));
    coord.abandon(1050).expect("abandon");

    // 2. Returns NoPendingPause and clears pending_pause when platform is backgrounded
    let t0 = Instant::now();
    coord
        .request_app_launch(youtube.clone(), t0)
        .expect("pause");
    assert_eq!(coord.current_route(), ViewRoute::DeliberatePause);
    assert!(coord.pending_pause().is_some());

    platform.set_foreground(false);
    assert_eq!(
        coord.pause_remaining_secs(t0 + Duration::from_secs(6)),
        None
    );
    let bg_err = coord.confirm_deliberate_pause(t0 + Duration::from_secs(6));
    assert!(matches!(bg_err, Err(CoordinatorError::NoPendingPause)));
    assert!(coord.pending_pause().is_none());
    assert_eq!(coord.current_route(), ViewRoute::AllApps);

    // 3. Invalidation across background -> foreground cycle via foreground_epoch
    // (without polling or draining nav events)
    platform.set_foreground(true);
    let t1 = Instant::now();
    coord
        .request_app_launch(youtube.clone(), t1)
        .expect("pause 2");
    assert_eq!(coord.current_route(), ViewRoute::DeliberatePause);
    assert!(coord.pending_pause().is_some());
    assert_eq!(coord.pause_remaining_secs(t1), Some(5));

    // Background and restore foreground: increments foreground_epoch twice
    platform.set_foreground(false);
    platform.set_foreground(true);

    // Even though now is past 5s, epoch mismatch causes pause_remaining_secs to return None
    assert_eq!(
        coord.pause_remaining_secs(t1 + Duration::from_secs(6)),
        None
    );

    // confirm_deliberate_pause returns NoPendingPause and aborts the pause
    let stale_err = coord.confirm_deliberate_pause(t1 + Duration::from_secs(6));
    assert!(matches!(stale_err, Err(CoordinatorError::NoPendingPause)));
    assert!(coord.pending_pause().is_none());
    assert_eq!(coord.current_route(), ViewRoute::AllApps);

    // 4. Calling set_foreground(true) when already foregrounded leaves epoch unchanged
    // and preserves active deliberate pause countdown and confirmation
    let t2 = Instant::now();
    coord.request_app_launch(youtube, t2).expect("pause 3");
    assert_eq!(coord.current_route(), ViewRoute::DeliberatePause);
    let epoch_before = platform.foreground_epoch();
    platform.set_foreground(true);
    assert_eq!(platform.foreground_epoch(), epoch_before);
    assert_eq!(coord.pause_remaining_secs(t2), Some(5));
    let ok = coord.confirm_deliberate_pause(t2 + Duration::from_secs(5));
    assert!(ok.is_ok());
    assert_eq!(coord.current_route(), ViewRoute::Home);
}

#[test]
fn test_should_tick_edge_detection_and_foreground_guard() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let mut coord = SessionCoordinator::new(store, platform.clone());

    // 1. Returns false when no active session exists
    assert!(!coord.should_tick(1000));

    // 2. Start 10-minute session at epoch 1000 (ends at 1600)
    coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start");

    // 3. Returns false when backgrounded, even if tick would complete or decrement
    platform.set_foreground(false);
    assert!(!coord.should_tick(1001));
    assert!(!coord.should_tick(1600));

    platform.set_foreground(true);

    // 4. Returns false if remaining seconds would not change
    coord.tick(1000).expect("tick");
    assert!(!coord.should_tick(1000));

    // 5. Returns true when foregrounded and remaining seconds will change
    assert!(coord.should_tick(1001));

    // 6. Returns true when session completes
    assert!(coord.should_tick(1600));
}

type PeekCoordHook = Box<dyn Fn(usize, &SessionCoordinator)>;

struct ObservableHost {
    coord: SessionCoordinator,
    write_count: usize,
    peek_count: Cell<usize>,
    on_peek: Option<Box<dyn Fn(usize)>>,
    on_peek_coord: Option<PeekCoordHook>,
}

impl ObservableHost {
    fn new(coord: SessionCoordinator) -> Self {
        Self {
            coord,
            write_count: 0,
            peek_count: Cell::new(0),
            on_peek: None,
            on_peek_coord: None,
        }
    }

    fn with_peek_hook(mut self, hook: impl Fn(usize) + 'static) -> Self {
        self.on_peek = Some(Box::new(hook));
        self
    }

    fn with_peek_coord_hook(mut self, hook: impl Fn(usize, &SessionCoordinator) + 'static) -> Self {
        self.on_peek_coord = Some(Box::new(hook));
        self
    }
}

impl NavCoordinatorHost for ObservableHost {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R {
        let count = self.peek_count.get() + 1;
        self.peek_count.set(count);
        if let Some(hook) = &self.on_peek {
            hook(count);
        }
        if let Some(hook) = &self.on_peek_coord {
            hook(count, &self.coord);
        }
        f(&self.coord)
    }

    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R {
        self.write_count += 1;
        f(&mut self.coord)
    }
}

#[test]
fn test_oc_l9_coalesced_resume_refresh_observable_writes() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());
    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let camera = sample_app("com.example.camera", "Main", "Camera");
    platform.set_installed_apps(vec![alpha.clone(), camera.clone()]);

    let mut coord = SessionCoordinator::new(store, platform.clone());
    let sorted = coord.query_sorted_installed_apps().expect("query");
    coord.apply_sorted_installed_apps(sorted);

    let mut host = ObservableHost::new(coord);

    // Case a.1: Multiple Resume events with unchanged app list trigger 0 writes
    platform.push_nav_event(LauncherNavEvent::Resume);
    platform.push_nav_event(LauncherNavEvent::Resume);
    platform.push_nav_event(LauncherNavEvent::Resume);

    unscreen_app::reconcile_nav_wakeup(&mut host, 1000);
    assert_eq!(
        host.write_count, 0,
        "No writes should occur when app list did not change"
    );

    // Case a.2: Multiple Resume events with new app list trigger exactly 1 write
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    platform.set_installed_apps(vec![alpha, camera, youtube]);
    platform.push_nav_event(LauncherNavEvent::Resume);
    platform.push_nav_event(LauncherNavEvent::Resume);

    host.write_count = 0;
    unscreen_app::reconcile_nav_wakeup(&mut host, 1000);
    assert_eq!(
        host.write_count, 1,
        "Exactly 1 write should occur across multiple Resume events"
    );
    assert_eq!(host.coord.installed_apps().len(), 3);
}

#[test]
fn test_oc_l9_mid_drain_backgrounding_requeues_and_breaks_with_zero_writes() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    platform.set_installed_apps(vec![alpha.clone()]);

    let mut coord = SessionCoordinator::new(store, platform.clone());
    let sorted = coord.query_sorted_installed_apps().expect("query");
    coord.apply_sorted_installed_apps(sorted);
    coord.navigate_to(ViewRoute::AllApps).expect("nav all apps");

    // Modify installed apps on mock platform so Resume would write if not guarded
    platform.set_installed_apps(vec![alpha.clone(), youtube]);

    // Queue [Resume, Home]. Peek sequence inside reconcile_nav_wakeup:
    // 1: reconcile_nav_wakeup entry is_foreground -> true
    // 2: drain_nav_events poll_nav_event -> Some(Resume)
    // 3: handle_nav_event(Resume) should_apply_nav_event -> false
    // 4: drain_nav_events loop is_foreground -> true
    // 5: drain_nav_events poll_nav_event -> Some(Home)
    // 6: handle_nav_event(Home) should_apply_nav_event -> true
    // 7: handle_nav_event(Home) is_foreground -> flip to false right before check!
    // 8: handle_nav_event(Home) requeue_nav_event(Home)
    // 9: drain_nav_events loop is_foreground -> false (breaks)
    // 10: reconcile_nav_wakeup post-drain is_foreground && should_tick -> false
    // 11: refresh_installed_apps_if_changed entry is_foreground -> false (skips despite saw_resume)
    let hook_platform = platform.clone();
    let mut host = ObservableHost::new(coord).with_peek_hook(move |peek_idx| {
        if peek_idx == 7 {
            hook_platform.set_foreground(false);
        }
    });

    platform.push_nav_event(LauncherNavEvent::Resume);
    platform.push_nav_event(LauncherNavEvent::Home);

    unscreen_app::reconcile_nav_wakeup(&mut host, 1000);

    assert_eq!(
        host.write_count, 0,
        "Zero writes should occur after mid-drain backgrounding"
    );
    assert_eq!(
        host.coord.current_route(),
        ViewRoute::AllApps,
        "Route must remain AllApps when Home is requeued on backgrounding"
    );
    assert_eq!(
        host.coord.installed_apps(),
        &[alpha],
        "refresh_installed_apps_if_changed must not write despite saw_resume == true"
    );
    assert_eq!(host.peek_count.get(), 11);

    // Restore foreground and verify Home was requeued to the front rather than dropped
    platform.set_foreground(true);
    assert_eq!(host.coord.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(host.coord.poll_nav_event(), None);
}

#[test]
fn test_oc_l9_mid_refresh_backgrounding_after_query_performs_zero_writes() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    platform.set_installed_apps(vec![alpha.clone()]);

    let mut coord = SessionCoordinator::new(store, platform.clone());
    let sorted = coord.query_sorted_installed_apps().expect("query");
    coord.apply_sorted_installed_apps(sorted);

    // Update platform app list so query_sorted_installed_apps returns a changed list
    platform.set_installed_apps(vec![alpha.clone(), youtube]);

    // Peek sequence inside refresh_installed_apps_if_changed:
    // 1: entry is_foreground -> true
    // 2: query_sorted_installed_apps -> returns changed list
    // 3: post-query guard (c.is_foreground() && new_apps != c.installed_apps()) -> flip to false!
    let hook_platform = platform.clone();
    let mut host = ObservableHost::new(coord).with_peek_hook(move |peek_idx| {
        if peek_idx == 3 {
            hook_platform.set_foreground(false);
        }
    });

    unscreen_app::refresh_installed_apps_if_changed(&mut host);

    assert_eq!(
        host.write_count, 0,
        "Zero writes should occur when backgrounded after query_sorted_installed_apps"
    );
    assert_eq!(host.coord.installed_apps(), &[alpha]);
    assert_eq!(host.peek_count.get(), 3);
}

#[test]
fn test_oc_l9_resume_back_tick_coalescing_preserves_completion_view() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let mut coord = SessionCoordinator::new(store, platform.clone());
    coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start session"); // target_end = 1600

    let mut host = ObservableHost::new(coord);

    // Batch [Resume, Back] arriving right at session expiration (1600s).
    // Because Back is drained before post-drain tick completes the session,
    // Back does NOT dismiss the completion screen, preserving CompletionView.
    platform.push_nav_event(LauncherNavEvent::Resume);
    platform.push_nav_event(LauncherNavEvent::Back);

    unscreen_app::reconcile_nav_wakeup(&mut host, 1600);

    assert!(
        host.coord.completed_session().is_some(),
        "CompletionView must be preserved"
    );
    assert_eq!(host.coord.current_route(), ViewRoute::Home);
}

#[test]
fn test_oc_l9_reconcile_nav_wakeup_ticks_before_resume_app_refresh() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());

    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    platform.set_installed_apps(vec![alpha.clone()]);

    let mut coord = SessionCoordinator::new(store, platform.clone());
    let sorted = coord.query_sorted_installed_apps().expect("query");
    coord.apply_sorted_installed_apps(sorted);
    coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start session"); // target_end = 1600, initial remaining = 600

    assert!(coord.should_tick(1005));

    // Modify installed apps so refresh_installed_apps_if_changed queries and writes
    platform.set_installed_apps(vec![alpha, youtube]);
    platform.push_nav_event(LauncherNavEvent::Resume);

    // Peek sequence:
    // 1: reconcile_nav_wakeup entry is_foreground -> true
    // 2: drain_nav_events poll_nav_event -> Some(Resume)
    // 3: handle_nav_event(Resume) should_apply_nav_event -> false
    // 4: drain_nav_events loop is_foreground -> true
    // 5: drain_nav_events poll_nav_event -> None
    // 6: reconcile_nav_wakeup post-drain is_foreground && should_tick(1005) -> true (then ticks!)
    // 7: refresh_installed_apps_if_changed entry is_foreground -> true (must see remaining == 595)
    let remaining_at_refresh_entry = std::rc::Rc::new(Cell::new(None));
    let remaining_clone = remaining_at_refresh_entry.clone();
    let mut host = ObservableHost::new(coord).with_peek_coord_hook(move |peek_idx, c| {
        if peek_idx == 7 {
            remaining_clone.set(c.active_session().map(|s| s.last_known_remaining_secs));
        }
    });

    unscreen_app::reconcile_nav_wakeup(&mut host, 1005);

    assert_eq!(
        remaining_at_refresh_entry.get(),
        Some(595),
        "tick(1005) must run before refresh_installed_apps_if_changed peeks"
    );
    assert_eq!(host.write_count, 2);
    assert_eq!(host.coord.installed_apps().len(), 2);
    assert_eq!(
        host.coord
            .active_session()
            .expect("active session")
            .last_known_remaining_secs,
        595
    );
}

#[test]
fn test_occasional_drawer_auto_collapse_and_nav_events() {
    let tmp = tempdir().expect("tempdir");
    let store = JsonStore::new(tmp.path()).expect("store");
    let platform = Arc::new(DesktopMockPlatform::new());
    let mut coord = SessionCoordinator::new(store, platform);

    assert!(!coord.occasional_drawer_open());

    // Expanding drawer activates Home/Back/Pause nav predicates and collapses on Back
    coord.set_occasional_drawer_open(true);
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Home));
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Back));
    assert!(coord.should_apply_nav_event(LauncherNavEvent::Pause));
    assert!(!coord.should_apply_nav_event(LauncherNavEvent::Resume));

    coord.on_back_pressed();
    assert!(!coord.occasional_drawer_open());

    // Collapses on Home press
    coord.set_occasional_drawer_open(true);
    coord.on_home_pressed();
    assert!(!coord.occasional_drawer_open());

    // Collapses on activity pause lifecycle
    coord.set_occasional_drawer_open(true);
    coord.on_pause_lifecycle();
    assert!(!coord.occasional_drawer_open());

    // Collapses when navigating away from Home (e.g. AllApps)
    coord
        .start_session(DurationPreset::TenMinutes, 1_000_000)
        .expect("start session");
    coord.set_occasional_drawer_open(true);
    coord
        .navigate_to(ViewRoute::AllApps)
        .expect("navigate to AllApps");
    assert!(!coord.occasional_drawer_open());
}
