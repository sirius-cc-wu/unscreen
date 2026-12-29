//! Domain models and monotonic countdown math integration tests for unscreen-core.

use std::collections::VecDeque;
use unscreen_core::{
    aggregate_daily_totals, enqueue_nav_event, epoch_day_to_civil_date, epoch_secs_to_epoch_day,
    format_countdown, format_relative_epoch_day, format_remaining_duration, requeue_nav_event,
    sort_installed_apps, AppPolicy, CompletionAlarmMode, DailySummary, DurationPreset,
    FocusSession, InstalledApp, LauncherConfig, LauncherNavEvent, MockPlatformServices,
    PlatformError, PlatformServices, SessionLog, SessionRestoreResult, SessionState,
    SessionTickResult, UnlockResolution, UnlockWait, MAX_NAV_EVENTS, TEMPORARY_UNLOCK_WAIT_SECS,
    UNLOCK_WAIT_SECS,
};

/// AC-1.1: Initializing FocusSession::start(DurationPreset::ThirtyMinutes, 1_000_000)
/// sets started_at_epoch_secs = 1000, target_end_epoch_secs = 2800,
/// last_known_remaining_secs = 1800, state = SessionState::Active.
#[test]
fn test_ac_1_1_session_start() {
    let now_millis = 1_000_000;
    let session = FocusSession::start(DurationPreset::ThirtyMinutes, now_millis);

    assert_eq!(session.id, 1_000_000);
    assert_eq!(session.preset, DurationPreset::ThirtyMinutes);
    assert_eq!(session.started_at_epoch_secs, 1000);
    assert_eq!(session.target_end_epoch_secs, 2800);
    assert_eq!(session.last_known_remaining_secs, 1800);
    assert_eq!(session.state, SessionState::Active);
    assert!(!session.wake_up_alarm);
    assert_eq!(session.alarm_mode(), CompletionAlarmMode::Gentle);
}

/// AC-1.2: evaluate_tick(1100) yields SessionTickResult::Running { remaining_secs: 1700 };
/// simulated clock jump backward to 900 clamps to 1700 and does not rewind countdown.
#[test]
fn test_ac_1_2_monotonic_tick_and_backward_clock_jump() {
    let mut session = FocusSession::start(DurationPreset::ThirtyMinutes, 1_000_000);

    // Normal progression: 100 seconds elapsed
    let tick1 = session.evaluate_tick(1100);
    assert_eq!(
        tick1,
        SessionTickResult::Running {
            remaining_secs: 1700
        }
    );
    assert_eq!(session.last_known_remaining_secs, 1700);

    // System clock jumps backward by 200 seconds to 900
    let tick2 = session.evaluate_tick(900);
    assert_eq!(
        tick2,
        SessionTickResult::Running {
            remaining_secs: 1700
        },
        "Remaining time must be monotonically clamped and must not rewind"
    );
    assert_eq!(session.last_known_remaining_secs, 1700);

    // System clock jumps forward again to 1200
    let tick3 = session.evaluate_tick(1200);
    assert_eq!(
        tick3,
        SessionTickResult::Running {
            remaining_secs: 1600
        }
    );
    assert_eq!(session.last_known_remaining_secs, 1600);
}

/// AC-1.3: evaluate_tick(2800) and reconcile_or_resume(2900) transition to Completed,
/// returning SessionLog with state = Completed, elapsed_secs = 1800.
#[test]
fn test_ac_1_3_completion_and_reconcile() {
    // Sub-case 1: evaluate_tick exact boundary
    let mut session = FocusSession::start(DurationPreset::ThirtyMinutes, 1_000_000);
    let tick_result = session.evaluate_tick(2800);

    let expected_log = SessionLog {
        id: 1_000_000,
        preset: DurationPreset::ThirtyMinutes,
        started_at_epoch_secs: 1000,
        ended_at_epoch_secs: 2800,
        planned_secs: 1800,
        elapsed_secs: 1800,
        state: SessionState::Completed,
    };

    assert_eq!(
        tick_result,
        SessionTickResult::Completed(expected_log.clone())
    );
    assert_eq!(session.state, SessionState::Completed);
    assert_eq!(session.last_known_remaining_secs, 0);

    // Sub-case 2: reconcile_or_resume on expired session (e.g. phone slept through completion)
    let in_flight = FocusSession::start(DurationPreset::ThirtyMinutes, 1_000_000);
    let restore_result = in_flight.reconcile_or_resume(2900);

    assert_eq!(
        restore_result,
        SessionRestoreResult::CompletedJustNow(expected_log)
    );

    // Sub-case 3: reconcile_or_resume on in-flight session
    let in_flight2 = FocusSession::start(DurationPreset::ThirtyMinutes, 1_000_000);
    let restore_in_flight = in_flight2.reconcile_or_resume(1600);
    match restore_in_flight {
        SessionRestoreResult::Resumed(resumed) => {
            assert_eq!(resumed.state, SessionState::Active);
            assert_eq!(resumed.last_known_remaining_secs, 1200);
        }
        other => panic!("Expected SessionRestoreResult::Resumed, got {:?}", other),
    }
}

/// AC-1.4: abandon(1600) yields SessionLog with state = Abandoned,
/// monotonic elapsed_secs = 600, ended_at_epoch_secs = 1600.
#[test]
fn test_ac_1_4_abandonment_monotonic_elapsed() {
    let mut session = FocusSession::start(DurationPreset::ThirtyMinutes, 1_000_000);
    session.evaluate_tick(1200); // 200s elapsed, remaining = 1600
    assert_eq!(session.last_known_remaining_secs, 1600);

    // Abandon at 1600 (started at 1000, so 600s elapsed)
    let log = session.abandon(1600);

    assert_eq!(log.id, 1_000_000);
    assert_eq!(log.preset, DurationPreset::ThirtyMinutes);
    assert_eq!(log.started_at_epoch_secs, 1000);
    assert_eq!(log.ended_at_epoch_secs, 1600);
    assert_eq!(log.planned_secs, 1800);
    assert_eq!(log.elapsed_secs, 600);
    assert_eq!(log.state, SessionState::Abandoned);
}

/// AC-1.4 Edge Case: Abandonment with backward clock jump enforces monotonic clamping
#[test]
fn test_ac_1_4_abandonment_backward_clock_jump() {
    let mut session = FocusSession::start(DurationPreset::ThirtyMinutes, 1_000_000);
    session.evaluate_tick(1600); // remaining is now 1200 (600s elapsed)
    assert_eq!(session.last_known_remaining_secs, 1200);

    // System clock jumped backward to 1100 (which would naively indicate only 100s elapsed)
    let log = session.abandon(1100);

    // Monotonic clamping ensures remaining does not jump back to 1700; it stays 1200,
    // so elapsed is preserved at 600 seconds!
    assert_eq!(log.elapsed_secs, 600);
    assert_eq!(log.state, SessionState::Abandoned);
}

/// AC-1.6: aggregate_daily_totals correctly calculates completed minutes and attempts
/// using Euclidean day grouping.
#[test]
fn test_ac_1_6_aggregate_daily_totals() {
    let offset_utc_plus_8 = 8 * 3600; // +28800s

    let logs = vec![
        // Session 1: Completed 20m on Day 100
        SessionLog {
            id: 1,
            preset: DurationPreset::TwentyMinutes,
            started_at_epoch_secs: 100 * 86400 + 1000 - 28800,
            ended_at_epoch_secs: 100 * 86400 + 2200 - 28800,
            planned_secs: 1200,
            elapsed_secs: 1200,
            state: SessionState::Completed,
        },
        // Session 2: Completed 45m on Day 100
        SessionLog {
            id: 2,
            preset: DurationPreset::FortyFiveMinutes,
            started_at_epoch_secs: 100 * 86400 + 5000 - 28800,
            ended_at_epoch_secs: 100 * 86400 + 7700 - 28800,
            planned_secs: 2700,
            elapsed_secs: 2700,
            state: SessionState::Completed,
        },
        // Session 3: Completed 60m on Day 100
        SessionLog {
            id: 3,
            preset: DurationPreset::SixtyMinutes,
            started_at_epoch_secs: 100 * 86400 + 10000 - 28800,
            ended_at_epoch_secs: 100 * 86400 + 13600 - 28800,
            planned_secs: 3600,
            elapsed_secs: 3600,
            state: SessionState::Completed,
        },
        // Session 4: Abandoned on Day 100 after 10m
        SessionLog {
            id: 4,
            preset: DurationPreset::ThirtyMinutes,
            started_at_epoch_secs: 100 * 86400 + 20000 - 28800,
            ended_at_epoch_secs: 100 * 86400 + 20600 - 28800,
            planned_secs: 1800,
            elapsed_secs: 600,
            state: SessionState::Abandoned,
        },
        // Session 5: Completed 30m on previous Day 99
        SessionLog {
            id: 5,
            preset: DurationPreset::ThirtyMinutes,
            started_at_epoch_secs: 99 * 86400 + 3000 - 28800,
            ended_at_epoch_secs: 99 * 86400 + 4800 - 28800,
            planned_secs: 1800,
            elapsed_secs: 1800,
            state: SessionState::Completed,
        },
    ];

    let summaries = aggregate_daily_totals(&logs, offset_utc_plus_8);

    assert_eq!(summaries.len(), 2);

    // Day 100 (most recent, first in descending order)
    assert_eq!(
        summaries[0],
        DailySummary {
            date_epoch_day: 100,
            total_completed_minutes: 125, // 20 + 45 + 60 = 125
            total_attempts: 4,            // 3 completed + 1 abandoned
        }
    );

    // Day 99
    assert_eq!(
        summaries[1],
        DailySummary {
            date_epoch_day: 99,
            total_completed_minutes: 30,
            total_attempts: 1,
        }
    );
}

#[test]
fn test_all_presets_configuration() {
    assert_eq!(DurationPreset::FiveMinutes.as_seconds(), 300);
    assert_eq!(DurationPreset::TenMinutes.as_seconds(), 600);
    assert_eq!(DurationPreset::TwentyMinutes.as_seconds(), 1200);
    assert_eq!(DurationPreset::ThirtyMinutes.as_seconds(), 1800);
    assert_eq!(DurationPreset::FortyFiveMinutes.as_seconds(), 2700);
    assert_eq!(DurationPreset::SixtyMinutes.as_seconds(), 3600);
    assert_eq!(DurationPreset::NinetyMinutes.as_seconds(), 5400);
    assert_eq!(DurationPreset::OneHundredTwentyMinutes.as_seconds(), 7200);
    assert_eq!(DurationPreset::SevenHours.as_seconds(), 25_200);

    assert_eq!(DurationPreset::FiveMinutes.as_str(), "5m");
    assert_eq!(DurationPreset::TenMinutes.as_str(), "10m");
    assert_eq!(DurationPreset::TwentyMinutes.as_str(), "20m");
    assert_eq!(DurationPreset::ThirtyMinutes.as_str(), "30m");
    assert_eq!(DurationPreset::FortyFiveMinutes.as_str(), "45m");
    assert_eq!(DurationPreset::SixtyMinutes.as_str(), "60m");
    assert_eq!(DurationPreset::NinetyMinutes.as_str(), "90m");
    assert_eq!(DurationPreset::OneHundredTwentyMinutes.as_str(), "120m");
    assert_eq!(DurationPreset::SevenHours.as_str(), "7h");

    assert_eq!(DurationPreset::ALL.len(), 8);
    assert_eq!(DurationPreset::ALL[0], DurationPreset::FiveMinutes);
    assert!(!DurationPreset::ALL.contains(&DurationPreset::TenMinutes));
    assert_eq!(
        DurationPreset::ALL.last(),
        Some(&DurationPreset::SevenHours)
    );
}

#[test]
fn test_w9_countdown_and_remaining_duration_formatting() {
    let countdown_cases = [
        (0, "00:00"),
        (59, "00:59"),
        (600, "10:00"),
        (3599, "59:59"),
        (3600, "1:00:00"),
        (25_199, "6:59:59"),
        (25_200, "7:00:00"),
    ];
    for (secs, expected) in countdown_cases {
        assert_eq!(format_countdown(secs), expected, "countdown for {secs}s");
    }

    let duration_cases = [
        (0, "0m 00s"),
        (900, "15m 00s"),
        (3599, "59m 59s"),
        (3600, "1h 00m 00s"),
        (24_300, "6h 45m 00s"),
        (25_200, "7h 00m 00s"),
    ];
    for (secs, expected) in duration_cases {
        assert_eq!(
            format_remaining_duration(secs),
            expected,
            "remaining duration for {secs}s"
        );
    }
}

#[test]
fn test_focus_session_alarm_mode_derivation() {
    let mut session = FocusSession::start(DurationPreset::SevenHours, 1_000_000_000);
    assert!(!session.wake_up_alarm);
    assert_eq!(session.alarm_mode(), CompletionAlarmMode::Gentle);
    assert_eq!(session.target_end_epoch_secs, 1_025_200);

    session.wake_up_alarm = true;
    assert_eq!(session.alarm_mode(), CompletionAlarmMode::WakeUp);
}

/// Tests for Howard Hinnant's civil calendar algorithm, epoch day conversion, and relative date formatting.
#[test]
fn test_civil_calendar_and_relative_date_formatting() {
    // AC-1.1: epoch_day = 0 -> (1970, 1, 1)
    assert_eq!(epoch_day_to_civil_date(0), (1970, 1, 1));

    // AC-1.2: epoch_day = 20764 -> (2026, 11, 7)
    assert_eq!(epoch_day_to_civil_date(20764), (2026, 11, 7));

    // AC-1.3: epoch_day = -1 -> (1969, 12, 31)
    assert_eq!(epoch_day_to_civil_date(-1), (1969, 12, 31));

    // AC-1.4: Leap and century non-leap boundaries
    assert_eq!(epoch_day_to_civil_date(11015), (2000, 2, 28));
    assert_eq!(epoch_day_to_civil_date(11016), (2000, 2, 29)); // leap day
    assert_eq!(epoch_day_to_civil_date(11017), (2000, 3, 1));
    assert_eq!(epoch_day_to_civil_date(47540), (2100, 2, 28));
    assert_eq!(epoch_day_to_civil_date(47541), (2100, 3, 1)); // century non-leap

    // AC-1.5: Relative format Today
    assert_eq!(format_relative_epoch_day(20764, 20764), "Today");

    // AC-1.6: Relative format Yesterday
    assert_eq!(format_relative_epoch_day(20763, 20764), "Yesterday");

    // AC-1.7: Relative format past ISO date (current - 2)
    assert_eq!(format_relative_epoch_day(20762, 20764), "2026-11-05");

    // AC-1.8: Relative format future ISO date (current + 1)
    assert_eq!(format_relative_epoch_day(20765, 20764), "2026-11-08");

    // AC-1.9: epoch_secs_to_epoch_day with UTC+8 offset (+28800)
    assert_eq!(epoch_secs_to_epoch_day(1000, 28800), 0);
    assert_eq!(epoch_secs_to_epoch_day(80000, 28800), 1);
}

#[test]
fn test_launcher_config_policies() {
    let mut config = LauncherConfig::default();
    assert_eq!(config.policy_for("com.example.camera"), AppPolicy::Normal);

    config.set_policy("com.example.camera", AppPolicy::Work);
    config.set_policy("com.example.maps", AppPolicy::Occasional);
    config.set_policy("com.example.youtube", AppPolicy::Distracting);
    assert_eq!(config.policy_for("com.example.camera"), AppPolicy::Work);
    assert_eq!(config.policy_for("com.example.maps"), AppPolicy::Occasional);
    assert_eq!(
        config.policy_for("com.example.youtube"),
        AppPolicy::Distracting
    );
    assert_eq!(config.policies.len(), 3);

    // Setting back to Normal removes the map entry
    config.set_policy("com.example.youtube", AppPolicy::Normal);
    assert_eq!(config.policy_for("com.example.youtube"), AppPolicy::Normal);
    assert_eq!(config.policies.len(), 2);
    assert!(!config.policies.contains_key("com.example.youtube"));
}

#[test]
fn test_launcher_config_migrates_legacy_pinned_alias() {
    let legacy_json = r#"{"policies":{"com.example.camera":"Pinned","com.youtube":"Distracting"}}"#;
    let config: LauncherConfig =
        serde_json::from_str(legacy_json).expect("legacy Pinned policy must deserialize");
    assert_eq!(config.policy_for("com.example.camera"), AppPolicy::Work);
    assert_eq!(config.policy_for("com.youtube"), AppPolicy::Distracting);
}

#[test]
fn test_sort_installed_apps_excludes_unscreen_and_sorts_case_insensitively() {
    let apps = vec![
        InstalledApp {
            package_name: "com.youtube".into(),
            activity_name: "com.youtube.Main".into(),
            label: "YouTube".into(),
        },
        InstalledApp {
            package_name: "com.unscreen".into(),
            activity_name: "com.unscreen.MainActivity".into(),
            label: "Unscreen".into(),
        },
        InstalledApp {
            package_name: "com.example.b".into(),
            activity_name: "MainB".into(),
            label: "Notes".into(),
        },
        InstalledApp {
            package_name: "com.example.a".into(),
            activity_name: "Main2".into(),
            label: "notes".into(),
        },
        InstalledApp {
            package_name: "com.example.a".into(),
            activity_name: "Main1".into(),
            label: "notes".into(),
        },
        InstalledApp {
            package_name: "com.example.alpha".into(),
            activity_name: "Main".into(),
            label: "alpha".into(),
        },
    ];

    let sorted = sort_installed_apps(apps);
    let keys: Vec<(&str, &str, &str)> = sorted
        .iter()
        .map(|a| {
            (
                a.label.as_str(),
                a.package_name.as_str(),
                a.activity_name.as_str(),
            )
        })
        .collect();

    assert_eq!(
        keys,
        vec![
            ("alpha", "com.example.alpha", "Main"),
            ("Notes", "com.example.b", "MainB"),
            ("notes", "com.example.a", "Main1"),
            ("notes", "com.example.a", "Main2"),
            ("YouTube", "com.youtube", "com.youtube.Main"),
        ]
    );
}

#[test]
fn test_mock_platform_launcher_methods() {
    let mock = MockPlatformServices::new();
    let app = InstalledApp {
        package_name: "com.example.camera".into(),
        activity_name: "com.example.camera.Main".into(),
        label: "Camera".into(),
    };
    mock.set_installed_apps(vec![app.clone()]);
    assert_eq!(mock.list_installed_apps().unwrap(), vec![app]);

    mock.launch_app("com.example.camera", "com.example.camera.Main")
        .unwrap();
    assert_eq!(
        *mock.launched_apps.lock().unwrap(),
        vec![(
            "com.example.camera".to_string(),
            "com.example.camera.Main".to_string()
        )]
    );

    mock.push_nav_event(LauncherNavEvent::Home);
    mock.push_nav_event(LauncherNavEvent::Back);
    assert_eq!(mock.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(mock.poll_nav_event(), Some(LauncherNavEvent::Back));
    assert_eq!(mock.poll_nav_event(), None);

    mock.set_fail_launcher(true);
    assert!(matches!(
        mock.list_installed_apps(),
        Err(PlatformError::Launcher(_))
    ));
    assert!(matches!(
        mock.launch_app("com.example.camera", "com.example.camera.Main"),
        Err(PlatformError::Launcher(_))
    ));
}

#[test]
fn test_nav_event_queue_bounds_drop_oldest_and_preserve_newer_tail() {
    assert_eq!(MAX_NAV_EVENTS, 64);

    // 1. enqueue_nav_event drops oldest front events when full
    let mut queue = VecDeque::new();
    for _ in 0..MAX_NAV_EVENTS {
        enqueue_nav_event(&mut queue, LauncherNavEvent::Home);
    }
    assert_eq!(queue.len(), MAX_NAV_EVENTS);

    enqueue_nav_event(&mut queue, LauncherNavEvent::Back);
    assert_eq!(queue.len(), MAX_NAV_EVENTS);
    assert_eq!(queue.back(), Some(&LauncherNavEvent::Back));
    assert_eq!(
        queue
            .iter()
            .filter(|&&e| e == LauncherNavEvent::Home)
            .count(),
        MAX_NAV_EVENTS - 1
    );

    // 2. Pre-populated queue > MAX_NAV_EVENTS shrinks down to MAX_NAV_EVENTS on enqueue
    let mut oversized = VecDeque::from(vec![LauncherNavEvent::Home; MAX_NAV_EVENTS + 5]);
    enqueue_nav_event(&mut oversized, LauncherNavEvent::Resume);
    assert_eq!(oversized.len(), MAX_NAV_EVENTS);
    assert_eq!(oversized.back(), Some(&LauncherNavEvent::Resume));

    // 3. requeue_nav_event pushes to front below capacity, drops incoming stale event when full
    let mut requeue_q = VecDeque::new();
    for _ in 0..(MAX_NAV_EVENTS - 2) {
        enqueue_nav_event(&mut requeue_q, LauncherNavEvent::Home);
    }
    enqueue_nav_event(&mut requeue_q, LauncherNavEvent::Pause);
    enqueue_nav_event(&mut requeue_q, LauncherNavEvent::Resume);
    assert_eq!(requeue_q.len(), MAX_NAV_EVENTS);

    // Full queue: incoming stale Back is dropped as a no-op; newer Pause/Resume at back remain intact
    requeue_nav_event(&mut requeue_q, LauncherNavEvent::Back);
    assert_eq!(requeue_q.len(), MAX_NAV_EVENTS);
    assert_eq!(requeue_q.front(), Some(&LauncherNavEvent::Home));
    assert_eq!(requeue_q[MAX_NAV_EVENTS - 2], LauncherNavEvent::Pause);
    assert_eq!(requeue_q[MAX_NAV_EVENTS - 1], LauncherNavEvent::Resume);

    // Below capacity: requeue pushes to front
    let popped = requeue_q.pop_front();
    assert_eq!(popped, Some(LauncherNavEvent::Home));
    requeue_nav_event(&mut requeue_q, LauncherNavEvent::Back);
    assert_eq!(requeue_q.len(), MAX_NAV_EVENTS);
    assert_eq!(requeue_q.front(), Some(&LauncherNavEvent::Back));

    // 4. MockPlatformServices wires push_nav_event and requeue_nav_event through the bounded helpers
    let mock = MockPlatformServices::new();
    for _ in 0..(MAX_NAV_EVENTS - 1) {
        mock.push_nav_event(LauncherNavEvent::Home);
    }
    mock.push_nav_event(LauncherNavEvent::Pause);
    mock.requeue_nav_event(LauncherNavEvent::Back);
    let drained: Vec<_> = std::iter::from_fn(|| mock.poll_nav_event()).collect();
    assert_eq!(drained.len(), MAX_NAV_EVENTS);
    assert_eq!(drained.first(), Some(&LauncherNavEvent::Home));
    assert_eq!(drained.last(), Some(&LauncherNavEvent::Pause));
}

#[test]
fn test_unlock_wait_monotonic_countdown_and_clock_skew() {
    let app = InstalledApp {
        package_name: "com.youtube".into(),
        activity_name: "com.youtube.Main".into(),
        label: "YouTube".into(),
    };
    let mut wait = UnlockWait::start(app.clone(), 1000);
    assert_eq!(TEMPORARY_UNLOCK_WAIT_SECS, 30);
    assert_eq!(UNLOCK_WAIT_SECS, 60);
    assert_eq!(
        UnlockResolution::TemporaryOneSession.required_wait_secs(),
        30
    );
    assert_eq!(UnlockResolution::PermanentNormal.required_wait_secs(), 60);
    assert_eq!(
        UnlockResolution::TemporaryOneSession.ready_at_remaining_secs(),
        30
    );
    assert_eq!(
        UnlockResolution::PermanentNormal.ready_at_remaining_secs(),
        0
    );
    assert_eq!(wait.app, app);
    assert_eq!(wait.started_at_epoch_secs, 1000);
    assert_eq!(wait.target_end_epoch_secs, 1060);
    assert_eq!(wait.remaining_secs(), 60);
    assert!(!wait.is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(!wait.is_ready_for(UnlockResolution::PermanentNormal));

    assert_eq!(wait.evaluate_tick(1029), 31);
    assert_eq!(wait.remaining_secs(), 31);
    assert!(!wait.is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(!wait.is_ready_for(UnlockResolution::PermanentNormal));

    assert_eq!(wait.evaluate_tick(1030), 30);
    assert_eq!(wait.remaining_secs(), 30);
    assert!(wait.is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(!wait.is_ready_for(UnlockResolution::PermanentNormal));

    assert_eq!(wait.evaluate_tick(1020), 30);
    assert_eq!(wait.remaining_secs(), 30);
    assert!(wait.is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(!wait.is_ready_for(UnlockResolution::PermanentNormal));

    assert_eq!(wait.evaluate_tick(1059), 1);
    assert!(wait.is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(!wait.is_ready_for(UnlockResolution::PermanentNormal));

    assert_eq!(wait.evaluate_tick(1060), 0);
    assert_eq!(wait.remaining_secs(), 0);
    assert!(wait.is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(wait.is_ready_for(UnlockResolution::PermanentNormal));

    assert_eq!(wait.evaluate_tick(1200), 0);
    assert!(wait.is_ready_for(UnlockResolution::TemporaryOneSession));
    assert!(wait.is_ready_for(UnlockResolution::PermanentNormal));
}

#[test]
fn test_launcher_config_temporary_unlocks_invariant_and_normalization() {
    let mut config = LauncherConfig::default();
    assert!(!config.has_temporary_unlocks());
    assert!(!config.grant_temporary_unlock("com.example.normal"));
    assert!(!config.is_temporarily_unlocked("com.example.normal"));

    config.set_policy("com.example.work", AppPolicy::Work);
    assert!(!config.grant_temporary_unlock("com.example.work"));

    config.set_policy("com.youtube", AppPolicy::Distracting);
    assert!(config.grant_temporary_unlock("com.youtube"));
    assert!(!config.grant_temporary_unlock("com.youtube"));
    assert!(config.has_temporary_unlocks());
    assert!(config.is_temporarily_unlocked("com.youtube"));

    config.set_policy("com.reddit", AppPolicy::Distracting);
    assert!(config.grant_temporary_unlock("com.reddit"));
    assert!(config.revoke_temporary_unlock("com.youtube"));
    assert!(!config.revoke_temporary_unlock("com.youtube"));
    assert!(!config.is_temporarily_unlocked("com.youtube"));
    assert!(config.is_temporarily_unlocked("com.reddit"));

    config.set_policy("com.reddit", AppPolicy::Normal);
    assert!(!config.is_temporarily_unlocked("com.reddit"));
    assert!(!config.has_temporary_unlocks());

    config.set_policy("com.youtube", AppPolicy::Distracting);
    assert!(config.grant_temporary_unlock("com.youtube"));
    config.set_policy("com.youtube", AppPolicy::Work);
    assert!(!config.is_temporarily_unlocked("com.youtube"));
    assert!(!config.has_temporary_unlocks());

    config.set_policy("com.youtube", AppPolicy::Distracting);
    assert!(config.grant_temporary_unlock("com.youtube"));
    config.temporary_unlocks.insert("com.orphan".into());
    assert!(!config.is_temporarily_unlocked("com.orphan"));
    config.normalize();
    assert!(config.temporary_unlocks.contains("com.youtube"));
    assert!(!config.temporary_unlocks.contains("com.orphan"));

    config.clear_temporary_unlocks();
    assert!(!config.has_temporary_unlocks());
    assert_eq!(config.policy_for("com.youtube"), AppPolicy::Distracting);
}

/// Deterministic xorshift64 PRNG helper for reproducible property tests.
fn next_u64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// Selects a deterministic timestamp exercising forward jumps, backward jumps,
/// duplicate ticks, and `u64::MAX` saturation.
fn next_timestamp(state: &mut u64, start_secs: u64, duration_secs: u64, prev: u64) -> u64 {
    match next_u64(state) % 6 {
        0 => prev,
        1 => start_secs.saturating_sub(next_u64(state) % 10_000),
        2 => prev.saturating_sub(next_u64(state) % duration_secs.saturating_add(60)),
        3 => start_secs
            .saturating_add(next_u64(state) % duration_secs.saturating_mul(2).saturating_add(1)),
        4 => u64::MAX.saturating_sub(next_u64(state) % 4),
        _ => prev.saturating_add(next_u64(state) % 120),
    }
}

/// Over 250 deterministic random timestamp sequences, proves monotonic non-increasing
/// countdowns within `[0, duration]` for `math::calculate_remaining_secs`,
/// `FocusSession::evaluate_tick`, and `UnlockWait::evaluate_tick`, and proves staged
/// `UnlockWait::is_ready_for()` thresholds never revert from `true` to `false`.
#[test]
fn monotonic_countdown_and_clock_skew_invariants() {
    let app = InstalledApp {
        package_name: "com.example.distract".into(),
        activity_name: "Main".into(),
        label: "Distract".into(),
    };
    let mut state = 0x5EED_CAFE_BABE_1234_u64;

    for seq in 0..250_usize {
        let preset = DurationPreset::ALL[seq % DurationPreset::ALL.len()];
        let preset_secs = preset.as_seconds();
        let math_start = if seq % 25 == 0 {
            u64::MAX.saturating_sub(next_u64(&mut state) % 120)
        } else {
            next_u64(&mut state) % (u64::MAX / 2_000)
        };
        let session_start_secs = math_start.min(u64::MAX / 1_000);
        let target_end = math_start.saturating_add(preset_secs as u64);

        let mut prev_math_rem = preset_secs;
        let mut session = FocusSession::start(preset, session_start_secs * 1_000);
        let mut prev_session_rem = preset_secs;
        let mut wait = UnlockWait::start(app.clone(), math_start);
        let mut prev_wait_rem = UNLOCK_WAIT_SECS;
        let mut seen_temp_ready = wait.is_ready_for(UnlockResolution::TemporaryOneSession);
        let mut seen_perm_ready = wait.is_ready_for(UnlockResolution::PermanentNormal);
        let mut prev_ts = math_start;

        for _ in 0..40 {
            let ts = next_timestamp(&mut state, math_start, preset_secs as u64, prev_ts);
            prev_ts = ts;

            let math_rem = unscreen_core::math::calculate_remaining_secs(
                target_end,
                ts,
                preset_secs,
                prev_math_rem,
            );
            assert!(math_rem <= prev_math_rem);
            assert!(math_rem <= preset_secs);
            prev_math_rem = math_rem;

            let session_rem = match session.evaluate_tick(ts) {
                SessionTickResult::Running { remaining_secs } => remaining_secs,
                SessionTickResult::Completed(_) => 0,
            };
            assert!(session_rem <= prev_session_rem);
            assert!(session_rem <= preset_secs);
            assert_eq!(session.last_known_remaining_secs, session_rem);
            prev_session_rem = session_rem;

            let wait_rem = wait.evaluate_tick(ts);
            assert!(wait_rem <= prev_wait_rem);
            assert!(wait_rem <= UNLOCK_WAIT_SECS);
            assert_eq!(wait.remaining_secs(), wait_rem);
            let temp_ready = wait.is_ready_for(UnlockResolution::TemporaryOneSession);
            let perm_ready = wait.is_ready_for(UnlockResolution::PermanentNormal);
            if seen_temp_ready {
                assert!(temp_ready);
            }
            if seen_perm_ready {
                assert!(perm_ready);
            }
            if perm_ready {
                assert!(temp_ready);
            }
            seen_temp_ready |= temp_ready;
            seen_perm_ready |= perm_ready;
            prev_wait_rem = wait_rem;
        }
    }
}

/// Asserts temporary unlocks stay a subset of Distracting packages, Normal is
/// omitted from both in-memory and serialized `policies`, and JSON roundtrips cleanly.
fn assert_launcher_config_invariants(config: &LauncherConfig, packages: &[&str]) {
    for (pkg, policy) in &config.policies {
        assert_ne!(
            *policy,
            AppPolicy::Normal,
            "Normal policy must never be stored for {pkg}"
        );
    }
    for pkg in &config.temporary_unlocks {
        assert_eq!(
            config.policy_for(pkg),
            AppPolicy::Distracting,
            "Temporarily unlocked package {pkg} must be Distracting"
        );
    }
    let json = serde_json::to_string(config).expect("serialize LauncherConfig");
    let value: serde_json::Value =
        serde_json::from_str(&json).expect("parse serialized LauncherConfig");
    if let Some(policies) = value.get("policies").and_then(|v| v.as_object()) {
        for (pkg, policy_val) in policies {
            assert_ne!(
                policy_val.as_str(),
                Some("Normal"),
                "Normal policy must never be serialized for {pkg}"
            );
        }
    }
    let roundtripped: LauncherConfig =
        serde_json::from_str(&json).expect("deserialize LauncherConfig");
    assert_eq!(roundtripped.policies, config.policies);
    assert_eq!(roundtripped.temporary_unlocks, config.temporary_unlocks);
    for pkg in packages {
        assert_eq!(roundtripped.policy_for(pkg), config.policy_for(pkg));
        assert_eq!(
            roundtripped.is_temporarily_unlocked(pkg),
            config.is_temporarily_unlocked(pkg)
        );
    }
}

/// Over 250 deterministic random operation sequences, proves `temporary_unlocks`
/// remains a subset of `Distracting` packages and `AppPolicy::Normal` is never
/// stored or serialized in `policies`.
#[test]
fn launcher_config_subset_and_sparse_normal_invariants() {
    let packages = [
        "com.example.alpha",
        "com.example.beta",
        "com.example.gamma",
        "com.example.delta",
        "com.example.epsilon",
    ];
    let policies = [
        AppPolicy::Normal,
        AppPolicy::Work,
        AppPolicy::Occasional,
        AppPolicy::Distracting,
    ];
    let mut state = 0xD00D_F00D_1234_5678_u64;

    for _ in 0..250 {
        let mut config = LauncherConfig::default();
        for _ in 0..30 {
            let pkg = packages[(next_u64(&mut state) as usize) % packages.len()];
            match next_u64(&mut state) % 6 {
                0 => {
                    let policy = policies[(next_u64(&mut state) as usize) % policies.len()];
                    config.set_policy(pkg, policy);
                }
                1 => {
                    config.grant_temporary_unlock(pkg);
                }
                2 => {
                    config.revoke_temporary_unlock(pkg);
                }
                3 => {
                    config.clear_temporary_unlocks();
                }
                4 => {
                    config.temporary_unlocks.insert(pkg.to_string());
                    config.normalize();
                }
                _ => {
                    let json = serde_json::to_string(&config).expect("serialize");
                    config = serde_json::from_str(&json).expect("deserialize");
                    config.normalize();
                }
            }
            assert_launcher_config_invariants(&config, &packages);
        }
    }
}
