use std::sync::Arc;
use tempfile::tempdir;
use unscreen_app::coordinator::{CoordinatorError, SessionCoordinator};
use unscreen_app::platform::DesktopMockPlatform;
use unscreen_core::{
    DurationPreset, JsonStore, SessionRestoreResult, SessionState, SessionTickResult,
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
