use crate::harness::CoordinatorTestHarness;
use unscreen_app::coordinator::CoordinatorError;
use unscreen_core::{
    CompletionAlarmMode, DurationPreset, SessionRestoreResult, SessionState, SessionTickResult,
};

/// AC-2.2: Starting, ticking, restoring across restart, completing, dismissing,
/// and verifying idempotent history persistence.
#[test]
fn session_start_tick_restore_complete_is_idempotent() {
    let mut h = CoordinatorTestHarness::new();

    let session = h.start_session(DurationPreset::TwentyMinutes, 1_000_000);
    assert_eq!(session.started_at_epoch_secs, 1000);
    assert_eq!(session.target_end_epoch_secs, 2200);
    assert_eq!(session.last_known_remaining_secs, 1200);

    let alarms = h.platform.scheduled_alarms.lock().unwrap().clone();
    assert_eq!(alarms.len(), 1);
    assert_eq!(alarms[0], (1_000_000, 2200, CompletionAlarmMode::Gentle));
    assert_eq!(*h.platform.notification_cancel_count.lock().unwrap(), 1);

    let err = h.coord.start_session(DurationPreset::TenMinutes, 1_000_000);
    assert!(matches!(err, Err(CoordinatorError::AlreadyActive)));

    let tick = h.coord.tick(1500).expect("tick");
    match tick {
        Some(SessionTickResult::Running { remaining_secs }) => {
            assert_eq!(remaining_secs, 700);
        }
        other => panic!("expected running tick, got {:?}", other),
    }

    let mut restarted = h.restart();
    let restore = restarted.restore_on_launch(1600).expect("restore");
    match restore {
        SessionRestoreResult::Resumed(resumed) => {
            assert_eq!(resumed.last_known_remaining_secs, 600);
        }
        other => panic!("expected resumed session, got {:?}", other),
    }

    assert_eq!(h.platform.scheduled_alarms.lock().unwrap().len(), 2);
    assert_eq!(*h.platform.notification_cancel_count.lock().unwrap(), 1);

    let comp_tick = restarted.tick(2200).expect("completion tick");
    match comp_tick {
        Some(SessionTickResult::Completed(log)) => {
            assert_eq!(log.state, SessionState::Completed);
            assert_eq!(log.planned_secs, 1200);
            assert_eq!(log.elapsed_secs, 1200);
            assert_eq!(log.ended_at_epoch_secs, 2200);
        }
        other => panic!("expected completion tick, got {:?}", other),
    }

    assert!(restarted.active_session().is_none());
    assert!(restarted.completed_session().is_some());

    assert_eq!(*h.platform.haptic_count.lock().unwrap(), 1);
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 1);
    assert_eq!(*h.platform.notification_cancel_count.lock().unwrap(), 1);

    restarted.dismiss_completion().expect("dismiss completion");
    assert_eq!(*h.platform.notification_cancel_count.lock().unwrap(), 2);

    let history = restarted.load_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].id, 1_000_000);

    assert!(h.store.load_active().expect("load active").is_none());

    let idle_restore = restarted.restore_on_launch(2300).expect("idle restore");
    assert_eq!(idle_restore, SessionRestoreResult::Idle);
    assert_eq!(restarted.load_history().expect("history").len(), 1);
}

/// AC-2.3: Live zero-crossing within 2s fires sensory cues while stale resume ticks suppress them.
#[test]
fn stale_resume_suppresses_sensory_cues() {
    let mut h = CoordinatorTestHarness::new();

    let first = h.start_any_session(100_000);
    let live_res = h.coord.tick(first.target_end_epoch_secs + 1).expect("tick");
    assert!(matches!(live_res, Some(SessionTickResult::Completed(_))));
    assert_eq!(*h.platform.haptic_count.lock().unwrap(), 1);

    let second = h.start_any_session(200_000);
    let stale_res = h
        .coord
        .tick(second.target_end_epoch_secs + 10)
        .expect("tick");
    assert!(matches!(stale_res, Some(SessionTickResult::Completed(_))));
    assert_eq!(*h.platform.haptic_count.lock().unwrap(), 1);
}

/// AC-2.4: Gentle friction quit dialog keeps the active session intact until explicit abandon.
#[test]
fn gentle_friction_quit_lifecycle_and_abandon() {
    let mut h = CoordinatorTestHarness::new();
    h.start_session(DurationPreset::ThirtyMinutes, 1_000_000);

    assert!(h.coord.active_session().is_some());
    assert_eq!(
        h.coord.active_session().unwrap().last_known_remaining_secs,
        1800
    );

    let tick = h.coord.tick(1500).expect("tick");
    assert!(matches!(
        tick,
        Some(SessionTickResult::Running {
            remaining_secs: 1300
        })
    ));
    assert!(h.coord.active_session().is_some());

    let abandon_log = h.coord.abandon(1600).expect("abandon");
    assert!(abandon_log.is_some());
    let log = abandon_log.unwrap();
    assert_eq!(log.state, SessionState::Abandoned);
    assert_eq!(log.planned_secs, 1800);
    assert_eq!(log.elapsed_secs, 600);

    assert!(h.coord.active_session().is_none());
    assert!(h.store.load_active().expect("load active").is_none());
    assert_eq!(*h.platform.alarm_cancel_count.lock().unwrap(), 1);

    let history = h.coord.load_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].state, SessionState::Abandoned);
}

/// Background ticks must preserve the active session on disk and defer completion until foreground return.
#[test]
fn background_tick_suspension_preserves_active_session() {
    let mut h = CoordinatorTestHarness::new();
    let session = h.start_any_session(1_000_000);

    assert!(h.store.load_active().expect("load active").is_some());
    assert!(h.coord.active_session().is_some());

    h.platform.set_foreground(false);
    assert!(!h.coord.is_foreground());

    let past_end = session.target_end_epoch_secs + 800;
    let tick_res = h.coord.tick(past_end).expect("background tick");
    assert_eq!(tick_res, None);

    let active_disk = h.store.load_active().expect("load active");
    assert!(active_disk.is_some());
    assert_eq!(active_disk.unwrap().id, 1_000_000);

    assert_eq!(*h.platform.haptic_count.lock().unwrap(), 0);
    assert!(h.coord.load_history().expect("history").is_empty());

    h.platform.set_foreground(true);
    assert!(h.coord.is_foreground());

    let fg_tick = h.coord.tick(past_end + 1).expect("foreground tick");
    assert!(matches!(fg_tick, Some(SessionTickResult::Completed(_))));

    assert!(h.store.load_active().expect("load active").is_none());
    assert_eq!(h.coord.load_history().expect("history").len(), 1);
    assert!(h.coord.completed_session().is_some());
}

/// Positive, zero, and negative UTC offsets partition completed sessions into distinct local day buckets.
#[test]
fn timezone_offset_partitions_daily_summaries() {
    let mut h = CoordinatorTestHarness::new();

    h.start_session(DurationPreset::TenMinutes, 1_000_000);
    h.coord.tick(1600).expect("tick complete 1");
    h.coord.dismiss_completion().expect("dismiss completion 1");

    h.start_session(DurationPreset::TenMinutes, 80_000_000);
    h.coord.tick(80600).expect("tick complete 2");
    h.coord.dismiss_completion().expect("dismiss completion 2");

    h.platform.set_utc_offset_secs(0);
    let offset_utc = h.coord.local_timezone_offset_secs(0);
    assert_eq!(offset_utc, 0);
    let summaries_utc = h
        .coord
        .load_daily_summaries(offset_utc)
        .expect("load daily summaries UTC");
    assert_eq!(summaries_utc.len(), 1);
    assert_eq!(summaries_utc[0].date_epoch_day, 0);
    assert_eq!(summaries_utc[0].total_attempts, 2);
    assert_eq!(summaries_utc[0].total_completed_minutes, 20);

    h.platform.set_utc_offset_secs(28800);
    let offset_plus_8 = h.coord.local_timezone_offset_secs(0);
    assert_eq!(offset_plus_8, 28800);
    let summaries_plus_8 = h
        .coord
        .load_daily_summaries(offset_plus_8)
        .expect("load daily summaries UTC+8");
    assert_eq!(summaries_plus_8.len(), 2);
    assert_eq!(summaries_plus_8[0].date_epoch_day, 1);
    assert_eq!(summaries_plus_8[0].total_attempts, 1);
    assert_eq!(summaries_plus_8[0].total_completed_minutes, 10);
    assert_eq!(summaries_plus_8[1].date_epoch_day, 0);
    assert_eq!(summaries_plus_8[1].total_attempts, 1);
    assert_eq!(summaries_plus_8[1].total_completed_minutes, 10);

    h.platform.set_utc_offset_secs(-7200);
    let offset_minus_2 = h.coord.local_timezone_offset_secs(0);
    assert_eq!(offset_minus_2, -7200);
    let summaries_minus_2 = h
        .coord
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

/// Relative day formatting maps local epoch days across Today, Yesterday, and ISO fallback dates.
#[test]
fn daily_summaries_format_relative_epoch_days() {
    let mut h = CoordinatorTestHarness::new();

    for start_secs in [1000_u64, 87400_u64, 173800_u64] {
        let session = h.start_any_session(start_secs * 1000);
        h.coord
            .tick(session.target_end_epoch_secs)
            .expect("complete session");
        h.coord.dismiss_completion().expect("dismiss session");
    }

    let offset = -172800;
    h.platform.set_utc_offset_secs(offset);
    let current_offset = h.coord.local_timezone_offset_secs(173800);
    assert_eq!(current_offset, offset);

    let current_epoch_day = unscreen_core::epoch_secs_to_epoch_day(173800, current_offset);
    assert_eq!(current_epoch_day, 0);

    let summaries = h
        .coord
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
