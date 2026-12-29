use crate::harness::{assert_nav_predicates, sample_app, CoordinatorTestHarness, SimpleHost};
use unscreen_app::coordinator::{ActiveOverlay, CoordinatorError, ViewRoute, VisibleApps};
use unscreen_core::{
    AppPolicy, LauncherConfig, LauncherNavEvent, PlatformError, SessionRestoreResult,
};

/// OC-L1: Querying installed apps sorts them without mutating state until applied,
/// and preserves previous apps on platform errors.
#[test]
fn refresh_installed_apps_sorts_and_preserves_on_error() {
    let mut h = CoordinatorTestHarness::new();

    h.platform.set_installed_apps(vec![
        sample_app("com.youtube", "Main", "YouTube"),
        sample_app("com.unscreen", "MainActivity", "Unscreen"),
        sample_app("com.example.alpha", "Main", "alpha"),
        sample_app("com.example.camera", "Main", "Camera"),
    ]);

    assert!(h.coord.installed_apps().is_empty());

    let sorted = h
        .coord
        .query_sorted_installed_apps()
        .expect("query succeeds");
    assert!(h.coord.installed_apps().is_empty());
    assert_eq!(
        sorted
            .as_slice()
            .iter()
            .map(|a| a.label.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "Camera", "YouTube"]
    );

    h.coord.apply_sorted_installed_apps(sorted);

    let labels: Vec<&str> = h
        .coord
        .installed_apps()
        .iter()
        .map(|a| a.label.as_str())
        .collect();
    assert_eq!(labels, vec!["alpha", "Camera", "YouTube"]);

    h.platform.set_fail_launcher(true);
    let err = h.coord.query_sorted_installed_apps();
    assert!(matches!(
        err,
        Err(CoordinatorError::Platform(PlatformError::Launcher(_)))
    ));
    let labels_after: Vec<&str> = h
        .coord
        .installed_apps()
        .iter()
        .map(|a| a.label.as_str())
        .collect();
    assert_eq!(labels_after, vec!["alpha", "Camera", "YouTube"]);
}

/// OC-L2 and OC-L3: App policies persist across restarts, idle launch reloads config,
/// and active focus sessions filter distracting apps and block policy edits.
#[test]
fn policy_persistence_and_focus_filtering() {
    let mut h = CoordinatorTestHarness::new();

    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let camera = sample_app("com.example.camera", "Main", "Camera");
    let maps = sample_app("com.example.maps", "Main", "Maps");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    h.seed_apps(vec![
        youtube.clone(),
        maps.clone(),
        camera.clone(),
        alpha.clone(),
    ]);

    assert!(matches!(
        h.coord.set_app_policy("   ", AppPolicy::Work),
        Err(CoordinatorError::InvalidPackageName)
    ));

    h.coord
        .set_app_policy("com.example.camera", AppPolicy::Work)
        .expect("mark camera work");
    h.coord
        .set_app_policy("com.example.maps", AppPolicy::Occasional)
        .expect("mark maps occasional");
    h.coord
        .set_app_policy("com.youtube", AppPolicy::Distracting)
        .expect("mark youtube distracting");

    assert_eq!(h.coord.app_policy("com.example.camera"), AppPolicy::Work);
    assert_eq!(
        h.coord.app_policy("com.example.maps"),
        AppPolicy::Occasional
    );
    assert_eq!(h.coord.app_policy("com.youtube"), AppPolicy::Distracting);
    assert_eq!(h.coord.app_policy("com.example.alpha"), AppPolicy::Normal);
    assert_eq!(h.coord.launcher_config().policies.len(), 3);

    assert_eq!(h.coord.visible_apps(), VisibleApps::default());
    assert!(matches!(
        h.coord.navigate_to(ViewRoute::AllApps),
        Err(CoordinatorError::NoActiveSession)
    ));
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    let mut restarted = h.restart();
    assert_eq!(restarted.app_policy("com.example.camera"), AppPolicy::Work);
    assert_eq!(
        restarted.app_policy("com.example.maps"),
        AppPolicy::Occasional
    );
    assert_eq!(restarted.app_policy("com.youtube"), AppPolicy::Distracting);

    let mut disk_cfg = LauncherConfig::default();
    disk_cfg.set_policy("com.example.alpha", AppPolicy::Work);
    disk_cfg.set_policy("com.example.maps", AppPolicy::Occasional);
    disk_cfg.set_policy("com.youtube", AppPolicy::Distracting);
    h.store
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

    h.coord = restarted;
    let sorted = h.coord.query_sorted_installed_apps().expect("refresh");
    h.coord.apply_sorted_installed_apps(sorted);
    h.start_any_session(1_000_000);

    assert_eq!(
        h.coord.visible_apps(),
        VisibleApps {
            work_apps: vec![alpha.clone()],
            occasional_apps: vec![maps.clone()],
            all_apps: vec![alpha, camera, maps],
        }
    );

    assert!(matches!(
        h.coord.set_app_policy("com.youtube", AppPolicy::Normal),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
    assert_eq!(h.coord.app_policy("com.youtube"), AppPolicy::Distracting);
    assert!(matches!(
        h.coord.navigate_to(ViewRoute::ManageApps),
        Err(CoordinatorError::BlockedDuringFocus)
    ));

    h.coord.abandon(1100).expect("abandon session");
    assert!(matches!(
        h.coord.set_app_policy("com.youtube", AppPolicy::Normal),
        Err(CoordinatorError::UnlockWaitRequired)
    ));
    assert_eq!(h.coord.app_policy("com.youtube"), AppPolicy::Distracting);
}

/// Corrupt launcher configuration falls back to empty defaults on boot and idle restore.
#[test]
fn corrupt_config_falls_back_to_defaults_on_boot() {
    let h = CoordinatorTestHarness::new();
    std::fs::write(h.config_path(), b"{corrupt json").expect("write corrupt config");

    let mut coord = h.restart();
    assert!(coord.launcher_config().policies.is_empty());
    assert_eq!(coord.app_policy("com.youtube"), AppPolicy::Normal);
    assert_eq!(
        coord.restore_on_launch(1000).expect("restore"),
        SessionRestoreResult::Idle
    );
    assert!(coord.launcher_config().policies.is_empty());
}

/// OC-L4: App launches are rejected while idle and block distracting apps during focus.
#[test]
fn session_gated_app_launch_blocks_distracting_apps() {
    let mut h = CoordinatorTestHarness::new();

    let camera = sample_app("com.example.camera", "CameraMain", "Camera");
    let maps = sample_app("com.example.maps", "MapsMain", "Maps");
    let notes = sample_app("com.example.notes", "NotesMain", "Notes");
    let youtube = sample_app("com.youtube", "YouTubeMain", "YouTube");

    h.coord
        .set_app_policy("com.example.camera", AppPolicy::Work)
        .expect("mark camera work");
    h.coord
        .set_app_policy("com.example.maps", AppPolicy::Occasional)
        .expect("mark maps occasional");
    h.coord
        .set_app_policy("com.youtube", AppPolicy::Distracting)
        .expect("mark youtube distracting");

    for app in [&camera, &maps, &notes, &youtube] {
        assert!(matches!(
            h.coord.request_app_launch(app.clone()),
            Err(CoordinatorError::NoActiveSession)
        ));
    }
    assert!(h.platform.launched_apps.lock().unwrap().is_empty());

    h.start_any_session(1_000_000);
    assert!(matches!(
        h.coord.request_app_launch(youtube),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
    assert!(h.platform.launched_apps.lock().unwrap().is_empty());

    let mut expected_launches = Vec::new();
    for app in [camera, maps, notes] {
        h.coord
            .navigate_to(ViewRoute::AllApps)
            .expect("nav all apps");
        h.coord.set_occasional_drawer_open(true);
        h.coord
            .request_app_launch(app.clone())
            .expect("launch allowed app during focus");
        assert_eq!(h.coord.current_route(), ViewRoute::Home);
        assert!(!h.coord.occasional_drawer_open());
        expected_launches.push((app.package_name, app.activity_name));
    }
    assert_eq!(*h.platform.launched_apps.lock().unwrap(), expected_launches);
}

/// OC-L6, OC-L7, and OC-L8: Navigation events, modal dismissal precedence,
/// and route resets across completion, abandon, and launch restore.
#[test]
fn navigation_and_lifecycle_reconciliation() {
    let mut h = CoordinatorTestHarness::new();

    h.platform.push_nav_event(LauncherNavEvent::Home);
    assert_eq!(h.coord.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(h.coord.poll_nav_event(), None);

    h.coord.on_back_pressed();
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    h.coord
        .navigate_to(ViewRoute::ManageApps)
        .expect("nav manage apps");
    h.coord.on_back_pressed();
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    h.coord
        .navigate_to(ViewRoute::History)
        .expect("nav history");
    h.coord.on_back_pressed();
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    h.coord
        .navigate_to(ViewRoute::History)
        .expect("nav history");
    h.coord.set_occasional_drawer_open(true);
    h.coord.on_home_pressed();
    assert!(!h.coord.friction_dialog_open());
    assert!(!h.coord.occasional_drawer_open());
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    let first = h.start_any_session(1_000_000);
    h.coord.set_friction_dialog_open(true);
    assert!(h.coord.friction_dialog_open());
    h.coord.on_home_pressed();
    assert!(!h.coord.friction_dialog_open());
    h.coord
        .navigate_to(ViewRoute::AllApps)
        .expect("nav all apps");
    h.coord.set_friction_dialog_open(true);
    h.coord.on_back_pressed();
    assert!(!h.coord.friction_dialog_open());
    assert_eq!(h.coord.current_route(), ViewRoute::AllApps);
    h.coord.on_back_pressed();
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    h.coord
        .navigate_to(ViewRoute::AllApps)
        .expect("nav all apps");
    h.coord
        .tick(first.target_end_epoch_secs)
        .expect("complete session");
    assert_eq!(h.coord.current_route(), ViewRoute::Home);
    assert!(h.coord.completed_session().is_some());
    h.coord.on_back_pressed();
    assert!(h.coord.completed_session().is_none());
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    let second = h.start_any_session(2_000_000);
    h.coord
        .navigate_to(ViewRoute::AllApps)
        .expect("nav all apps");
    h.coord
        .abandon(second.started_at_epoch_secs + 100)
        .expect("abandon");
    assert_eq!(h.coord.current_route(), ViewRoute::Home);

    let third = h.start_any_session(3_000_000);
    let mut restored = h.restart();
    restored
        .navigate_to(ViewRoute::History)
        .expect("nav history");
    let res = restored
        .restore_on_launch(third.started_at_epoch_secs + 100)
        .expect("restore");
    assert!(matches!(res, SessionRestoreResult::Resumed(_)));
    assert_eq!(restored.current_route(), ViewRoute::Home);
}

/// `should_apply_nav_event` distinguishes no-op Home state from completion, modal, and sub-route states.
#[test]
fn should_apply_nav_event_noop_and_active_transitions() {
    let mut h = CoordinatorTestHarness::new();

    assert_eq!(h.coord.current_route(), ViewRoute::Home);
    assert!(!h.coord.friction_dialog_open());
    assert_nav_predicates(&h.coord, [false, false, false, false]);

    let first = h.start_any_session(1_000_000);
    h.coord.tick(first.target_end_epoch_secs).expect("complete");
    assert!(h.coord.completed_session().is_some());
    assert_eq!(h.coord.current_route(), ViewRoute::Home);
    assert_nav_predicates(&h.coord, [false, true, false, false]);

    h.coord.dismiss_completion().expect("dismiss");

    h.coord.set_friction_dialog_open(true);
    assert!(!h.coord.friction_dialog_open());
    assert_nav_predicates(&h.coord, [false, false, false, false]);

    for route in [ViewRoute::ManageApps, ViewRoute::History] {
        h.coord.navigate_to(route).expect("nav idle subroute");
        assert_nav_predicates(&h.coord, [true, true, false, false]);
    }
    h.coord.navigate_to(ViewRoute::Home).expect("return home");

    h.start_any_session(2_000_000);
    h.coord.set_friction_dialog_open(true);
    assert!(h.coord.friction_dialog_open());
    assert_nav_predicates(&h.coord, [true, true, false, false]);
    h.coord.set_friction_dialog_open(false);
    assert!(!h.coord.friction_dialog_open());
    for route in [ViewRoute::AllApps, ViewRoute::History] {
        h.coord.navigate_to(route).expect("nav active subroute");
        assert_nav_predicates(&h.coord, [true, true, false, false]);
    }
}

/// Backgrounded `poll_nav_event` suppresses queued events until foreground return,
/// and `requeue_nav_event` prepends unhandled events ahead of newer ones.
#[test]
fn backgrounded_poll_nav_event_gating() {
    let h = CoordinatorTestHarness::new();

    assert!(h.coord.is_foreground());

    h.platform.set_foreground(false);
    assert!(!h.coord.is_foreground());

    h.platform.push_nav_event(LauncherNavEvent::Pause);
    h.platform.push_nav_event(LauncherNavEvent::Home);

    assert_eq!(h.coord.poll_nav_event(), None);
    assert_eq!(h.coord.poll_nav_event(), None);

    h.platform.set_foreground(true);
    assert!(h.coord.is_foreground());

    assert_eq!(h.coord.poll_nav_event(), Some(LauncherNavEvent::Pause));
    assert_eq!(h.coord.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(h.coord.poll_nav_event(), None);

    h.platform.push_nav_event(LauncherNavEvent::Home);
    h.coord.requeue_nav_event(LauncherNavEvent::Back);
    assert_eq!(h.coord.poll_nav_event(), Some(LauncherNavEvent::Back));
    assert_eq!(h.coord.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(h.coord.poll_nav_event(), None);
}

/// `should_tick` returns true only while foregrounded when remaining seconds decrease or complete.
#[test]
fn should_tick_edge_detection_and_foreground_guard() {
    let mut h = CoordinatorTestHarness::new();

    assert!(!h.coord.should_tick(1000));

    let session = h.start_any_session(1_000_000);
    let start = session.started_at_epoch_secs;
    let end = session.target_end_epoch_secs;

    h.platform.set_foreground(false);
    assert!(!h.coord.should_tick(start + 1));
    assert!(!h.coord.should_tick(end));

    h.platform.set_foreground(true);

    h.coord.tick(start).expect("tick");
    assert!(!h.coord.should_tick(start));

    assert!(h.coord.should_tick(start + 1));
    assert!(h.coord.should_tick(end));
}

/// Expanding the occasional drawer enables Home/Back/Pause predicates and auto-collapses
/// on Back, Home, Pause lifecycle, and navigation away from Home.
#[test]
fn occasional_drawer_auto_collapse_and_nav_events() {
    let mut h = CoordinatorTestHarness::new();

    assert!(!h.coord.occasional_drawer_open());

    h.coord.set_occasional_drawer_open(true);
    assert_nav_predicates(&h.coord, [true, true, true, false]);

    h.coord.on_back_pressed();
    assert!(!h.coord.occasional_drawer_open());

    h.coord.set_occasional_drawer_open(true);
    h.coord.on_home_pressed();
    assert!(!h.coord.occasional_drawer_open());

    h.coord.set_occasional_drawer_open(true);
    h.coord.on_pause_lifecycle();
    assert!(!h.coord.occasional_drawer_open());

    h.start_any_session(1_000_000);
    h.coord.set_occasional_drawer_open(true);
    h.coord
        .navigate_to(ViewRoute::AllApps)
        .expect("navigate to AllApps");
    assert!(!h.coord.occasional_drawer_open());
}

#[derive(Clone, Copy, Debug)]
enum OverlayKind {
    FrictionDialog,
    UnlockWait,
    PolicyPicker,
}

#[derive(Clone, Copy, Debug)]
enum DismissalTrigger {
    Back,
    Home,
    Pause,
    Resume,
    NavigateHistory,
    RestoreIdle,
}

/// Table-driven matrix verifying dismissal/preservation rules for every `ActiveOverlay` variant
/// and confirming `set_friction_dialog_open(true)` never opens while idle or overwrites another modal.
#[test]
fn active_overlay_dismissal_matrix_and_friction_guard() {
    let maps = sample_app("com.example.maps", "Main", "Maps");
    let youtube = sample_app("com.youtube", "Main", "YouTube");

    let cases = [
        (
            OverlayKind::FrictionDialog,
            DismissalTrigger::Back,
            false,
            ViewRoute::Home,
        ),
        (
            OverlayKind::FrictionDialog,
            DismissalTrigger::Home,
            false,
            ViewRoute::Home,
        ),
        (
            OverlayKind::FrictionDialog,
            DismissalTrigger::Pause,
            true,
            ViewRoute::Home,
        ),
        (
            OverlayKind::FrictionDialog,
            DismissalTrigger::Resume,
            true,
            ViewRoute::Home,
        ),
        (
            OverlayKind::FrictionDialog,
            DismissalTrigger::NavigateHistory,
            true,
            ViewRoute::History,
        ),
        (
            OverlayKind::FrictionDialog,
            DismissalTrigger::RestoreIdle,
            false,
            ViewRoute::Home,
        ),
        (
            OverlayKind::UnlockWait,
            DismissalTrigger::Back,
            false,
            ViewRoute::ManageApps,
        ),
        (
            OverlayKind::UnlockWait,
            DismissalTrigger::Home,
            false,
            ViewRoute::Home,
        ),
        (
            OverlayKind::UnlockWait,
            DismissalTrigger::Pause,
            false,
            ViewRoute::ManageApps,
        ),
        (
            OverlayKind::UnlockWait,
            DismissalTrigger::Resume,
            false,
            ViewRoute::ManageApps,
        ),
        (
            OverlayKind::UnlockWait,
            DismissalTrigger::NavigateHistory,
            false,
            ViewRoute::History,
        ),
        (
            OverlayKind::UnlockWait,
            DismissalTrigger::RestoreIdle,
            false,
            ViewRoute::ManageApps,
        ),
        (
            OverlayKind::PolicyPicker,
            DismissalTrigger::Back,
            false,
            ViewRoute::ManageApps,
        ),
        (
            OverlayKind::PolicyPicker,
            DismissalTrigger::Home,
            false,
            ViewRoute::Home,
        ),
        (
            OverlayKind::PolicyPicker,
            DismissalTrigger::Pause,
            false,
            ViewRoute::ManageApps,
        ),
        (
            OverlayKind::PolicyPicker,
            DismissalTrigger::Resume,
            false,
            ViewRoute::ManageApps,
        ),
        (
            OverlayKind::PolicyPicker,
            DismissalTrigger::NavigateHistory,
            false,
            ViewRoute::History,
        ),
        (
            OverlayKind::PolicyPicker,
            DismissalTrigger::RestoreIdle,
            false,
            ViewRoute::ManageApps,
        ),
    ];

    for (kind, trigger, expect_present, expect_route) in cases {
        let mut h = CoordinatorTestHarness::new();
        h.coord
            .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
            .expect("youtube distracting");

        match kind {
            OverlayKind::FrictionDialog => {
                if !matches!(trigger, DismissalTrigger::RestoreIdle) {
                    h.start_any_session(1_000_000);
                    h.coord.set_friction_dialog_open(true);
                    assert!(matches!(
                        h.coord.active_overlay(),
                        Some(ActiveOverlay::FrictionDialog)
                    ));
                    assert_nav_predicates(&h.coord, [true, true, false, false]);
                } else {
                    h.start_any_session(1_000_000);
                    h.coord.set_friction_dialog_open(true);
                    h.store
                        .clear_active()
                        .expect("clear active snapshot for idle restore");
                }
            }
            OverlayKind::UnlockWait => {
                h.coord
                    .navigate_to(ViewRoute::ManageApps)
                    .expect("nav manage apps");
                h.coord
                    .begin_unlock_wait(youtube.clone(), 1000)
                    .expect("begin wait");
                h.coord.set_friction_dialog_open(true);
                assert!(matches!(
                    h.coord.active_overlay(),
                    Some(ActiveOverlay::UnlockWait(_))
                ));
                assert_nav_predicates(&h.coord, [true, true, true, true]);
            }
            OverlayKind::PolicyPicker => {
                h.coord
                    .navigate_to(ViewRoute::ManageApps)
                    .expect("nav manage apps");
                h.coord
                    .open_policy_picker(maps.clone())
                    .expect("open policy picker");
                h.coord.set_friction_dialog_open(true);
                assert!(matches!(
                    h.coord.active_overlay(),
                    Some(ActiveOverlay::PolicyPicker(_))
                ));
                assert_nav_predicates(&h.coord, [true, true, true, true]);
            }
        }

        match trigger {
            DismissalTrigger::Back => h.coord.on_back_pressed(),
            DismissalTrigger::Home => h.coord.on_home_pressed(),
            DismissalTrigger::Pause => h.coord.on_pause_lifecycle(),
            DismissalTrigger::Resume => {
                h.platform.push_nav_event(LauncherNavEvent::Resume);
                let mut host = SimpleHost {
                    coord: h.coord.clone(),
                };
                unscreen_app::reconcile_nav_wakeup(&mut host, 1010);
                h.coord = host.coord;
            }
            DismissalTrigger::NavigateHistory => {
                h.coord
                    .navigate_to(ViewRoute::History)
                    .expect("navigate history");
            }
            DismissalTrigger::RestoreIdle => {
                assert_eq!(
                    h.coord.restore_on_launch(1010).expect("restore idle"),
                    SessionRestoreResult::Idle
                );
            }
        }

        assert_eq!(
            h.coord.active_overlay().is_some(),
            expect_present,
            "overlay mismatch for ({kind:?}, {trigger:?})"
        );
        assert_eq!(
            h.coord.current_route(),
            expect_route,
            "route mismatch for ({kind:?}, {trigger:?})"
        );
    }

    let mut h = CoordinatorTestHarness::new();
    h.coord.set_friction_dialog_open(true);
    assert!(h.coord.active_overlay().is_none());

    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("youtube distracting");
    h.coord
        .open_policy_picker(maps)
        .expect("open policy picker");
    h.coord.set_friction_dialog_open(false);
    assert!(h.coord.active_policy_picker().is_some());
    h.coord.cancel_unlock_wait();
    assert!(h.coord.active_policy_picker().is_some());
    h.coord.dismiss_policy_picker();
    assert!(h.coord.active_overlay().is_none());

    h.coord
        .begin_unlock_wait(youtube, 1000)
        .expect("begin wait");
    h.coord.set_friction_dialog_open(false);
    assert!(h.coord.active_unlock_wait().is_some());
    h.coord.dismiss_policy_picker();
    assert!(h.coord.active_unlock_wait().is_some());
    h.coord.cancel_unlock_wait();
    assert!(h.coord.active_overlay().is_none());
}
