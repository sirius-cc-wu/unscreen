use crate::harness::{assert_nav_predicates, sample_app, CoordinatorTestHarness, SimpleHost};
use unscreen_app::coordinator::{CoordinatorError, ViewRoute, VisibleApps};
use unscreen_core::{
    AppPolicy, LauncherNavEvent, SessionRestoreResult, SessionState, SessionTickResult,
    UnlockResolution,
};

const ALL_POLICIES: [AppPolicy; 4] = [
    AppPolicy::Normal,
    AppPolicy::Work,
    AppPolicy::Occasional,
    AppPolicy::Distracting,
];

/// Exhaustive 4×4 `AppPolicy × AppPolicy` matrix proving `set_app_policy(from, to)`
/// returns `Err(UnlockWaitRequired)` iff `from == Distracting && to != Distracting`,
/// and persists every allowed transition across restart.
#[test]
fn set_app_policy_exhaustive_transition_matrix() {
    for from in ALL_POLICIES {
        for to in ALL_POLICIES {
            let mut h = CoordinatorTestHarness::new();
            let pkg = "com.example.matrix";
            h.coord
                .set_app_policy(pkg, from)
                .expect("seed initial policy");

            let result = h.coord.set_app_policy(pkg, to);
            let expects_wait = from == AppPolicy::Distracting && to != AppPolicy::Distracting;

            if expects_wait {
                assert!(
                    matches!(result, Err(CoordinatorError::UnlockWaitRequired)),
                    "expected UnlockWaitRequired for {from:?} -> {to:?}, got {result:?}"
                );
                assert_eq!(h.coord.app_policy(pkg), from);
                assert_eq!(h.restart().app_policy(pkg), from);
            } else {
                assert!(
                    result.is_ok(),
                    "expected Ok for {from:?} -> {to:?}, got {result:?}"
                );
                assert_eq!(h.coord.app_policy(pkg), to);
                assert_eq!(h.restart().app_policy(pkg), to);
            }
        }
    }
}

/// Verifies `set_app_policy` same-policy no-op guard, unlock-wait gate, storage fail-closed
/// rollback, invalid package rejection, and focus-session precedence.
#[test]
fn set_app_policy_precedence_and_noop_guard() {
    let mut h = CoordinatorTestHarness::new();
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    let maps = sample_app("com.example.maps", "Main", "Maps");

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

    {
        let _blocker = h.block_config_rename();
        assert!(matches!(
            h.coord
                .set_app_policy(&maps.package_name, AppPolicy::Occasional),
            Err(CoordinatorError::Storage(_))
        ));
        assert_eq!(h.coord.app_policy(&maps.package_name), AppPolicy::Normal);
    }

    h.start_any_session(2_000_000);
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

/// Verifies preconditions, monotonic backward-skew handling, fail-closed storage error,
/// and both temporary and permanent resolutions for unlock-wait flows.
#[test]
fn begin_and_confirm_unlock_wait_preconditions_and_resolutions() {
    let mut h = CoordinatorTestHarness::new();
    let camera = sample_app("com.example.camera", "Main", "Camera");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    let reddit = sample_app("com.reddit", "Main", "Reddit");
    let blank = sample_app("   ", "Main", "Blank");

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

    h.coord.tick(1029).expect("tick to 31s remaining");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(31)
    );
    h.coord.tick(1019).expect("backward skew at 31s");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(31)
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

    h.coord.tick(1030).expect("reach 30s staged threshold");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(30)
    );
    assert!(h
        .coord
        .active_unlock_wait()
        .expect("wait")
        .is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(!h
        .coord
        .active_unlock_wait()
        .expect("wait")
        .is_ready_for(UnlockResolution::PermanentNormal));

    h.coord.tick(1020).expect("backward skew at 30s");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(30)
    );
    assert!(h
        .coord
        .active_unlock_wait()
        .expect("wait")
        .is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(matches!(
        h.coord
            .confirm_unlock_wait(UnlockResolution::PermanentNormal),
        Err(CoordinatorError::UnlockWaitNotReady)
    ));

    h.coord.tick(1040).expect("advance to 20s remaining");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(20)
    );
    {
        let _blocker = h.block_config_rename();
        assert!(matches!(
            h.coord
                .confirm_unlock_wait(UnlockResolution::TemporaryOneSession),
            Err(CoordinatorError::Storage(_))
        ));
        assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
        assert_eq!(
            h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
            Some(20)
        );
    }

    h.coord.tick(1060).expect("reach zero while still open");
    assert!(h
        .coord
        .active_unlock_wait()
        .expect("wait")
        .is_ready_for(UnlockResolution::PermanentNormal));
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(0)
    );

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
    {
        let _blocker = h.block_config_rename();
        assert!(matches!(
            h.coord
                .confirm_unlock_wait(UnlockResolution::PermanentNormal),
            Err(CoordinatorError::Storage(_))
        ));
        assert_eq!(
            h.coord.app_policy(&reddit.package_name),
            AppPolicy::Distracting
        );
        assert_eq!(
            h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
            Some(0)
        );
    }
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

    h.start_any_session(2_000_000);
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

/// Verifies `revoke_temporary_unlock` is a zero-write no-op when absent, fails closed
/// on storage errors, and is blocked during active focus sessions.
#[test]
fn revoke_temporary_unlock_preconditions_and_fail_closed() {
    let mut h = CoordinatorTestHarness::new();
    let youtube = sample_app("com.youtube", "Main", "YouTube");

    h.coord
        .revoke_temporary_unlock(&youtube.package_name)
        .expect("revoking non-unlocked app is no-op");
    assert!(!h.config_path().exists());

    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("mark youtube distracting");
    h.grant_one_session_unlock(&youtube, 1000);
    assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));

    {
        let _blocker = h.block_config_rename();
        assert!(matches!(
            h.coord.revoke_temporary_unlock(&youtube.package_name),
            Err(CoordinatorError::Storage(_))
        ));
        assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
    }

    h.coord
        .revoke_temporary_unlock(&youtube.package_name)
        .expect("revoke succeeds");
    assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert_eq!(
        h.coord.app_policy(&youtube.package_name),
        AppPolicy::Distracting
    );

    h.grant_one_session_unlock(&youtube, 1200);
    h.start_any_session(2_000_000);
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

/// Verifies temporarily unlocked distracting apps appear and launch only during active
/// focus sessions while non-unlocked distracting apps stay hidden and blocked.
#[test]
fn temporarily_unlocked_visibility_and_launch_gating() {
    let mut h = CoordinatorTestHarness::new();
    let camera = sample_app("com.example.camera", "Main", "Camera");
    let reddit = sample_app("com.reddit", "Main", "Reddit");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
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

    h.start_any_session(2_000_000);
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

/// Verifies unlock-wait cancellation across nav, lifecycle, restore, session start,
/// and resume wakeup reconciliation.
#[test]
fn unlock_wait_cancellation_lifecycle_and_overflow_safe_resume() {
    let mut h = CoordinatorTestHarness::new();
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("mark youtube distracting");

    h.coord
        .navigate_to(ViewRoute::ManageApps)
        .expect("nav manage apps");
    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("begin wait");
    assert_nav_predicates(&h.coord, [true, true, true, true]);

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
    h.start_any_session(1_010_000);
    assert!(h.coord.active_unlock_wait().is_none());
    h.coord.abandon(1020).expect("abandon");

    h.coord
        .begin_unlock_wait(youtube.clone(), 1100)
        .expect("begin wait");
    h.coord.tick(1140).expect("advance to 20s left");
    assert_eq!(
        h.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(20)
    );
    h.platform.push_nav_event(LauncherNavEvent::Resume);
    let mut host = SimpleHost {
        coord: h.coord.clone(),
    };
    unscreen_app::reconcile_nav_wakeup(&mut host, 1160);
    assert!(host.coord.active_unlock_wait().is_none());
    host.coord
        .begin_unlock_wait(youtube, 1160)
        .expect("reopen fresh wait");
    assert_eq!(
        host.coord.active_unlock_wait().map(|w| w.remaining_secs()),
        Some(60)
    );
    assert!(!host
        .coord
        .active_unlock_wait()
        .expect("wait")
        .is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(!host
        .coord
        .active_unlock_wait()
        .expect("wait")
        .is_ready_for(UnlockResolution::PermanentNormal));
}

/// Verifies temporary unlocks automatically relock on foreground completion, abandon,
/// and launch restore after background completion.
#[test]
fn auto_relock_on_foreground_completion_restore_and_abandon() {
    let mut h = CoordinatorTestHarness::new();
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    let reddit = sample_app("com.reddit", "Main", "Reddit");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("youtube distracting");
    h.coord
        .set_app_policy(&reddit.package_name, AppPolicy::Distracting)
        .expect("reddit distracting");

    h.grant_one_session_unlock(&youtube, 1000);
    h.grant_one_session_unlock(&reddit, 1100);
    let first = h.start_any_session(2_000_000);
    let res = h
        .coord
        .tick(first.target_end_epoch_secs)
        .expect("complete session 1");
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
    let second = h.start_any_session(4_000_000);
    h.coord
        .abandon(second.started_at_epoch_secs + 100)
        .expect("abandon session 2");
    assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert!(!h.coord.is_temporarily_unlocked(&reddit.package_name));
    assert!(!h
        .store
        .load_launcher_config()
        .expect("load config after abandon")
        .has_temporary_unlocks());

    h.grant_one_session_unlock(&youtube, 5000);
    let third = h.start_any_session(6_000_000);
    let mut restarted = h.restart();
    let restore = restarted
        .restore_on_launch(third.target_end_epoch_secs + 100)
        .expect("background completion restore");
    assert!(matches!(restore, SessionRestoreResult::CompletedJustNow(_)));
    assert!(!restarted.is_temporarily_unlocked(&youtube.package_name));
    assert!(!h
        .store
        .load_launcher_config()
        .expect("load config after restore")
        .has_temporary_unlocks());
}

/// Verifies storage failures during auto-relock on tick completion and abandon leave
/// session state, history, unlocks, and platform counters untouched and retry cleanly.
#[test]
fn auto_relock_storage_failure_is_fail_closed_and_retries_cleanly() {
    let mut h = CoordinatorTestHarness::new();
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("youtube distracting");
    h.grant_one_session_unlock(&youtube, 1000);
    let session = h.start_any_session(2_000_000);
    let mid_tick = session.started_at_epoch_secs + 100;
    let expected_remaining = session.last_known_remaining_secs - 100;
    h.coord.tick(mid_tick).expect("tick 100s");
    assert_eq!(
        h.coord
            .active_session()
            .expect("active")
            .last_known_remaining_secs,
        expected_remaining
    );

    {
        let _blocker = h.block_config_rename();
        assert!(matches!(
            h.coord.tick(session.target_end_epoch_secs),
            Err(CoordinatorError::Storage(_))
        ));
        let active_after_tick_err = h.coord.active_session().expect("session remains active");
        assert_eq!(active_after_tick_err.state, SessionState::Active);
        assert_eq!(
            active_after_tick_err.last_known_remaining_secs,
            expected_remaining
        );
        assert!(h.coord.completed_session().is_none());
        assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
        assert!(h.store.load_active().expect("load active").is_some());
        assert!(h.coord.load_history().expect("history").is_empty());
        assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 0);
        assert_eq!(*h.platform.haptic_count.lock().unwrap(), 0);

        assert!(matches!(
            h.coord.abandon(mid_tick + 100),
            Err(CoordinatorError::Storage(_))
        ));
        assert!(h.coord.active_session().is_some());
        assert!(h.coord.is_temporarily_unlocked(&youtube.package_name));
        assert!(h.store.load_active().expect("load active").is_some());
        assert!(h.coord.load_history().expect("history").is_empty());
        assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 0);
    }

    let retried = h
        .coord
        .tick(session.target_end_epoch_secs)
        .expect("retry completion succeeds");
    assert!(matches!(retried, Some(SessionTickResult::Completed(_))));
    assert!(h.coord.active_session().is_none());
    assert!(!h.coord.is_temporarily_unlocked(&youtube.package_name));
    assert_eq!(h.coord.load_history().expect("history").len(), 1);
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 1);
}

/// Verifies storage failure during launch-restore completion leaves persisted state intact
/// and succeeds cleanly once the store directory becomes writable again.
#[test]
fn restore_completion_storage_failure_is_fail_closed() {
    let mut h = CoordinatorTestHarness::new();
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("youtube distracting");
    h.grant_one_session_unlock(&youtube, 1000);
    let session = h.start_any_session(2_000_000);
    let after_end = session.target_end_epoch_secs + 100;

    let mut restarted = h.restart();
    {
        let _dir_guard = h.lock_base_dir();
        let result = restarted.restore_on_launch(after_end);
        assert!(matches!(result, Err(CoordinatorError::Storage(_))));
        assert!(restarted.active_session().is_none());
        assert!(restarted.completed_session().is_none());
        assert!(restarted.is_temporarily_unlocked(&youtube.package_name));
        assert!(h.store.load_active().expect("load active").is_some());
        assert!(restarted.load_history().expect("history").is_empty());
        assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 0);
    }

    let retried = restarted
        .restore_on_launch(after_end)
        .expect("retry restore succeeds");
    assert!(matches!(retried, SessionRestoreResult::CompletedJustNow(_)));
    assert!(!restarted.is_temporarily_unlocked(&youtube.package_name));
    assert_eq!(restarted.load_history().expect("history").len(), 1);
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 1);
}

/// Verifies session completion and abandonment avoid touching launcher config when no
/// temporary unlocks exist.
#[test]
fn zero_write_guard_when_no_temporary_unlocks_exist() {
    let mut h = CoordinatorTestHarness::new();
    std::fs::write(h.config_path(), b"{unreadable").expect("write unreadable config");
    let first = h.start_any_session(1_000_000);
    h.coord
        .tick(first.target_end_epoch_secs)
        .expect("complete without writing config");
    assert_eq!(
        std::fs::read_to_string(h.config_path()).expect("read config"),
        "{unreadable"
    );

    h.coord.dismiss_completion().expect("dismiss");
    let second = h.start_any_session(2_000_000);
    h.coord
        .abandon(second.started_at_epoch_secs + 100)
        .expect("abandon without writing config");
    assert_eq!(
        std::fs::read_to_string(h.config_path()).expect("read config"),
        "{unreadable"
    );
}

/// Verifies direct Policy Picker transitions, no-op same policy, cancel, strict error precedence,
/// mutual exclusion with `UnlockWait`, empty-picker rejection, and fail-closed storage handling.
#[test]
fn policy_picker_direct_switch_precedence_and_fail_closed() {
    let mut h = CoordinatorTestHarness::new();
    let maps = sample_app("com.example.maps", "Main", "Maps");
    let camera = sample_app("com.example.camera", "Main", "Camera");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    let blank = sample_app("   ", "Main", "Blank");

    h.coord
        .set_app_policy(&maps.package_name, AppPolicy::Occasional)
        .expect("seed maps occasional");
    h.coord
        .set_app_policy(&youtube.package_name, AppPolicy::Distracting)
        .expect("seed youtube distracting");

    assert!(matches!(
        h.coord.select_policy_from_picker(AppPolicy::Work),
        Err(CoordinatorError::PolicyPickerNotAllowed)
    ));
    assert!(matches!(
        h.coord.open_policy_picker(youtube.clone()),
        Err(CoordinatorError::PolicyPickerNotAllowed)
    ));
    assert!(h.coord.active_policy_picker().is_none());

    h.coord
        .open_policy_picker(maps.clone())
        .expect("open policy picker for maps");
    assert_eq!(h.coord.active_policy_picker(), Some(&maps));

    assert!(matches!(
        h.coord.open_policy_picker(camera.clone()),
        Err(CoordinatorError::PolicyPickerNotAllowed)
    ));
    assert!(matches!(
        h.coord.begin_unlock_wait(youtube.clone(), 1000),
        Err(CoordinatorError::UnlockWaitNotAllowed)
    ));
    assert_eq!(h.coord.active_policy_picker(), Some(&maps));

    h.coord.dismiss_policy_picker();
    assert!(h.coord.active_policy_picker().is_none());
    assert_eq!(
        h.coord.app_policy(&maps.package_name),
        AppPolicy::Occasional
    );

    h.coord
        .open_policy_picker(maps.clone())
        .expect("reopen policy picker for maps");
    let before_bytes = std::fs::read(h.config_path()).expect("read config");
    h.coord
        .select_policy_from_picker(AppPolicy::Occasional)
        .expect("same-policy selection succeeds");
    assert!(h.coord.active_policy_picker().is_none());
    assert_eq!(
        std::fs::read(h.config_path()).expect("read config"),
        before_bytes
    );

    h.coord
        .open_policy_picker(maps.clone())
        .expect("open policy picker for maps again");
    {
        let _blocker = h.block_config_rename();
        assert!(matches!(
            h.coord.select_policy_from_picker(AppPolicy::Work),
            Err(CoordinatorError::Storage(_))
        ));
        assert_eq!(
            h.coord.app_policy(&maps.package_name),
            AppPolicy::Occasional
        );
        assert_eq!(h.coord.active_policy_picker(), Some(&maps));
    }

    h.coord
        .select_policy_from_picker(AppPolicy::Work)
        .expect("direct Occasional -> Work succeeds");
    assert!(h.coord.active_policy_picker().is_none());
    assert!(h.coord.active_unlock_wait().is_none());
    assert_eq!(h.coord.app_policy(&maps.package_name), AppPolicy::Work);
    assert_eq!(h.restart().app_policy(&maps.package_name), AppPolicy::Work);

    h.coord
        .begin_unlock_wait(youtube.clone(), 1000)
        .expect("open unlock wait for youtube");
    assert!(matches!(
        h.coord.open_policy_picker(camera),
        Err(CoordinatorError::PolicyPickerNotAllowed)
    ));
    h.coord.cancel_unlock_wait();

    h.start_any_session(2_000_000);
    assert!(matches!(
        h.coord.open_policy_picker(blank),
        Err(CoordinatorError::InvalidPackageName)
    ));
    assert!(matches!(
        h.coord.open_policy_picker(youtube),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
    assert!(matches!(
        h.coord.select_policy_from_picker(AppPolicy::Work),
        Err(CoordinatorError::BlockedDuringFocus)
    ));
}
