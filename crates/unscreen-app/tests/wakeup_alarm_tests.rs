use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::{tempdir, TempDir};
use unscreen_app::coordinator::{CoordinatorError, SessionCoordinator};
use unscreen_app::platform::DesktopMockPlatform;
use unscreen_core::{
    CompletionAlarmMode, DurationPreset, JsonStore, SessionRestoreResult, SessionState,
    SessionTickResult,
};

struct WakeUpTestFixture {
    _tmp: TempDir,
    store: JsonStore,
    platform: Arc<DesktopMockPlatform>,
    coord: SessionCoordinator,
}

impl WakeUpTestFixture {
    fn new() -> Self {
        let tmp = tempdir().expect("tempdir");
        let store = JsonStore::new(tmp.path().join("store")).expect("store");
        let platform = Arc::new(DesktopMockPlatform::new());
        let coord = SessionCoordinator::new(store.clone(), platform.clone());
        Self {
            _tmp: tmp,
            store,
            platform,
            coord,
        }
    }

    fn restart(&self) -> SessionCoordinator {
        SessionCoordinator::new(self.store.clone(), self.platform.clone())
    }
}

#[test]
fn test_w1_new_session_defaults_wake_up_off_after_prior_wakeup_session() {
    let mut fx = WakeUpTestFixture::new();

    // First session opts into Wake-Up and completes
    let first = fx
        .coord
        .start_session(DurationPreset::TwentyMinutes, 1_000_000)
        .expect("start first");
    assert!(!first.wake_up_alarm);

    fx.coord.set_wake_up_alarm(true).expect("enable wake-up");
    assert!(fx.coord.active_session().unwrap().wake_up_alarm);

    fx.coord.tick(2200).expect("complete first");
    fx.coord.dismiss_completion().expect("dismiss first");

    // Second session must still start with wake_up_alarm = false and Gentle OS alarm
    let second = fx
        .coord
        .start_session(DurationPreset::TenMinutes, 3_000_000)
        .expect("start second");
    assert!(!second.wake_up_alarm);
    assert_eq!(second.alarm_mode(), CompletionAlarmMode::Gentle);

    let scheduled = fx.platform.scheduled_alarms.lock().unwrap();
    assert_eq!(
        scheduled.last().copied(),
        Some((3_000_000, 3600, CompletionAlarmMode::Gentle))
    );
}

#[test]
fn test_w3_oc_w1_oc_w2_toggle_durability_and_lifecycle_preservation() {
    let mut fx = WakeUpTestFixture::new();

    // Idle error + idempotent no-op checks
    assert!(matches!(
        fx.coord.set_wake_up_alarm(true),
        Err(CoordinatorError::NoActiveSession)
    ));
    assert!(fx.platform.scheduled_alarms.lock().unwrap().is_empty());

    fx.coord
        .start_session(DurationPreset::TwentyMinutes, 1_000_000)
        .expect("start session");

    // Setting false while already false is an idempotent no-op
    fx.coord.set_wake_up_alarm(false).expect("noop false");
    assert_eq!(fx.platform.scheduled_alarms.lock().unwrap().len(), 1);

    // Toggle On -> schedules WakeUp and persists active_session.json
    fx.coord.set_wake_up_alarm(true).expect("enable wake-up");
    assert!(fx.coord.active_session().unwrap().wake_up_alarm);
    assert!(fx.store.load_active().unwrap().unwrap().wake_up_alarm);

    // Idempotent true no-op
    fx.coord.set_wake_up_alarm(true).expect("noop true");
    assert_eq!(fx.platform.scheduled_alarms.lock().unwrap().len(), 2);

    // Navigation & lifecycle events never reset wake_up_alarm
    fx.coord.on_pause_lifecycle();
    fx.coord.on_home_pressed();
    fx.coord.on_back_pressed();
    assert!(fx.coord.active_session().unwrap().wake_up_alarm);

    // Process restart before target_end preserves wake_up_alarm and reschedules WakeUp
    let mut restarted = fx.restart();
    match restarted.restore_on_launch(1500).expect("restore resumed") {
        SessionRestoreResult::Resumed(resumed) => {
            assert!(resumed.wake_up_alarm);
            assert_eq!(resumed.alarm_mode(), CompletionAlarmMode::WakeUp);
        }
        other => panic!("expected Resumed, got {other:?}"),
    }

    // Toggle back Off -> schedules Gentle and persists false
    restarted.set_wake_up_alarm(false).expect("disable wake-up");
    assert!(!restarted.active_session().unwrap().wake_up_alarm);
    assert!(!fx.store.load_active().unwrap().unwrap().wake_up_alarm);

    let scheduled = fx.platform.scheduled_alarms.lock().unwrap().clone();
    assert_eq!(
        scheduled,
        vec![
            (1_000_000, 2200, CompletionAlarmMode::Gentle),
            (1_000_000, 2200, CompletionAlarmMode::WakeUp),
            (1_000_000, 2200, CompletionAlarmMode::WakeUp),
            (1_000_000, 2200, CompletionAlarmMode::Gentle),
        ]
    );
}

#[test]
fn test_aw6_oc_w1_fail_closed_rollback_on_alarm_and_storage_errors() {
    let mut fx = WakeUpTestFixture::new();
    fx.coord
        .start_session(DurationPreset::TwentyMinutes, 1_000_000)
        .expect("start session");

    // 1. schedule_completion_alarm(WakeUp) fails; best-effort rollback to Gentle succeeds
    fx.platform.set_fail_next_alarms(1);
    let err = fx.coord.set_wake_up_alarm(true);
    assert!(matches!(err, Err(CoordinatorError::Platform(_))));
    assert!(!fx.coord.active_session().unwrap().wake_up_alarm);
    assert!(!fx.store.load_active().unwrap().unwrap().wake_up_alarm);
    assert_eq!(
        fx.platform.scheduled_alarms.lock().unwrap().as_slice(),
        &[
            (1_000_000, 2200, CompletionAlarmMode::Gentle),
            (1_000_000, 2200, CompletionAlarmMode::Gentle),
        ]
    );

    // 2. Both new schedule and rollback fail -> still fails closed without mutating state
    fx.platform.set_fail_alarm(true);
    let err_both = fx.coord.set_wake_up_alarm(true);
    assert!(matches!(err_both, Err(CoordinatorError::Platform(_))));
    assert!(!fx.coord.active_session().unwrap().wake_up_alarm);
    fx.platform.set_fail_alarm(false);

    // 3. save_active fails -> rolls back OS alarm to Gentle and preserves in-memory false
    let store_path = fx.store.base_dir().to_path_buf();
    let hidden_path = fx._tmp.path().join("store_hidden");
    std::fs::rename(&store_path, &hidden_path).expect("rename store out of way");

    let storage_err = fx.coord.set_wake_up_alarm(true);
    std::fs::rename(&hidden_path, &store_path).expect("restore store");

    assert!(matches!(storage_err, Err(CoordinatorError::Storage(_))));
    assert!(!fx.coord.active_session().unwrap().wake_up_alarm);
    assert!(!fx.store.load_active().unwrap().unwrap().wake_up_alarm);
    assert_eq!(
        fx.platform.scheduled_alarms.lock().unwrap().as_slice(),
        &[
            (1_000_000, 2200, CompletionAlarmMode::Gentle),
            (1_000_000, 2200, CompletionAlarmMode::Gentle),
            (1_000_000, 2200, CompletionAlarmMode::WakeUp),
            (1_000_000, 2200, CompletionAlarmMode::Gentle),
        ]
    );
}

#[test]
fn test_w4_w5_w7_oc_w3_completion_routing_fallback_and_reconcile() {
    // 1. Wake-Up Off -> Gentle completion cues only
    {
        let mut fx = WakeUpTestFixture::new();
        fx.coord
            .start_session(DurationPreset::TenMinutes, 1_000_000)
            .expect("start gentle");
        let res = fx.coord.tick(1600).expect("complete gentle");
        assert!(matches!(res, Some(SessionTickResult::Completed(_))));
        assert!(fx.platform.wakeup_alarm_started.lock().unwrap().is_empty());
        assert_eq!(*fx.platform.haptic_count.lock().unwrap(), 1);
    }

    // 2. Wake-Up On -> start_wakeup_alarm once, zero gentle cues
    {
        let mut fx = WakeUpTestFixture::new();
        fx.coord
            .start_session(DurationPreset::TwentyMinutes, 2_000_000)
            .expect("start wakeup");
        fx.coord.set_wake_up_alarm(true).expect("enable wakeup");
        let res = fx.coord.tick(3200).expect("complete wakeup");
        assert!(matches!(res, Some(SessionTickResult::Completed(_))));
        assert_eq!(
            *fx.platform.wakeup_alarm_started.lock().unwrap(),
            vec![2_000_000]
        );
        assert_eq!(*fx.platform.haptic_count.lock().unwrap(), 0);
        assert_eq!(*fx.platform.alarm_cancel_count.lock().unwrap(), 1);
    }

    // 3. Wake-Up On when start_wakeup_alarm fails -> falls back to gentle cues
    {
        let mut fx = WakeUpTestFixture::new();
        fx.coord
            .start_session(DurationPreset::TenMinutes, 3_000_000)
            .expect("start fallback");
        fx.coord.set_wake_up_alarm(true).expect("enable wakeup");
        fx.platform.set_fail_wakeup_alarm(true);
        let res = fx.coord.tick(3600).expect("complete fallback");
        assert!(matches!(res, Some(SessionTickResult::Completed(_))));
        assert!(fx.platform.wakeup_alarm_started.lock().unwrap().is_empty());
        assert_eq!(*fx.platform.haptic_count.lock().unwrap(), 1);
    }

    // 4. Stale resume (> 2s) and restore_on_launch(CompletedJustNow) suppress both wakeup and gentle cues
    {
        let mut fx = WakeUpTestFixture::new();
        fx.coord
            .start_session(DurationPreset::TwentyMinutes, 4_000_000)
            .expect("start stale");
        fx.coord.set_wake_up_alarm(true).expect("enable wakeup");
        let res = fx.coord.tick(5205).expect("stale tick");
        assert!(matches!(res, Some(SessionTickResult::Completed(_))));
        assert!(fx.platform.wakeup_alarm_started.lock().unwrap().is_empty());
        assert_eq!(*fx.platform.haptic_count.lock().unwrap(), 0);

        // Background completion reconciled via restore_on_launch
        let mut fx2 = WakeUpTestFixture::new();
        fx2.coord
            .start_session(DurationPreset::TwentyMinutes, 5_000_000)
            .expect("start bg");
        fx2.coord.set_wake_up_alarm(true).expect("enable wakeup");
        let mut restarted = fx2.restart();
        let restored = restarted
            .restore_on_launch(6260)
            .expect("restore completed");
        match restored {
            SessionRestoreResult::CompletedJustNow(log) => {
                assert_eq!(log.elapsed_secs, 1200);
                assert_eq!(log.state, SessionState::Completed);
            }
            other => panic!("expected CompletedJustNow, got {other:?}"),
        }
        assert!(fx2.platform.wakeup_alarm_started.lock().unwrap().is_empty());
        assert_eq!(*fx2.platform.haptic_count.lock().unwrap(), 0);
        assert_eq!(restarted.load_history().unwrap().len(), 1);
        assert!(fx2.store.load_active().unwrap().is_none());
    }
}

#[test]
fn test_w6_oc_w4_abandon_and_dismiss_completion_cleanup() {
    let mut fx = WakeUpTestFixture::new();
    fx.coord
        .start_session(DurationPreset::TwentyMinutes, 1_000_000)
        .expect("start wakeup");
    fx.coord.set_wake_up_alarm(true).expect("enable wakeup");

    let log = fx
        .coord
        .abandon(1600)
        .expect("abandon")
        .expect("abandoned log");
    assert_eq!(log.state, SessionState::Abandoned);
    assert_eq!(*fx.platform.alarm_cancel_count.lock().unwrap(), 1);
    assert_eq!(*fx.platform.wakeup_alarm_stop_count.lock().unwrap(), 1);
    assert!(fx.platform.wakeup_alarm_started.lock().unwrap().is_empty());

    // Complete another session and dismiss CompletionView -> cancels notification & stops wakeup alarm
    fx.coord
        .start_session(DurationPreset::TenMinutes, 2_000_000)
        .expect("start second");
    fx.coord.set_wake_up_alarm(true).expect("enable wakeup 2");
    fx.coord.tick(2600).expect("complete second");
    fx.coord.dismiss_completion().expect("dismiss completion");

    assert_eq!(*fx.platform.notification_cancel_count.lock().unwrap(), 3);
    assert_eq!(*fx.platform.wakeup_alarm_stop_count.lock().unwrap(), 2);
}

#[test]
fn test_w9_seven_hours_sleep_session_and_hour_boundary() {
    let mut fx = WakeUpTestFixture::new();
    let session = fx
        .coord
        .start_session(DurationPreset::SevenHours, 1_000_000_000)
        .expect("start 7h session");
    assert_eq!(session.started_at_epoch_secs, 1_000_000);
    assert_eq!(session.target_end_epoch_secs, 1_025_200);
    assert_eq!(session.last_known_remaining_secs, 25_200);

    fx.coord.set_wake_up_alarm(true).expect("enable wakeup");

    // Cross hour boundary: 3600s -> 3599s
    let at_one_hour = fx.coord.tick(1_021_600).expect("tick 1h").unwrap();
    assert_eq!(
        at_one_hour,
        SessionTickResult::Running {
            remaining_secs: 3600
        }
    );
    let below_one_hour = fx.coord.tick(1_021_601).expect("tick 59m59s").unwrap();
    assert_eq!(
        below_one_hour,
        SessionTickResult::Running {
            remaining_secs: 3599
        }
    );

    // Complete at +25200s
    let completed = fx.coord.tick(1_025_200).expect("complete 7h").unwrap();
    match completed {
        SessionTickResult::Completed(log) => {
            assert_eq!(log.preset, DurationPreset::SevenHours);
            assert_eq!(log.planned_secs, 25_200);
            assert_eq!(log.elapsed_secs, 25_200);
            assert_eq!(log.state, SessionState::Completed);
        }
        other => panic!("expected Completed, got {other:?}"),
    }
    assert_eq!(
        *fx.platform.wakeup_alarm_started.lock().unwrap(),
        vec![1_000_000_000]
    );
}

#[test]
fn test_aw4_oc_w1_full_screen_intent_permission_prompt_gating() {
    let mut fx = WakeUpTestFixture::new();
    fx.coord
        .start_session(DurationPreset::TwentyMinutes, 1_000_000)
        .expect("start session");
    assert_eq!(
        *fx.platform.full_screen_intent_prompt_count.lock().unwrap(),
        0
    );

    // Idempotent false no-op must not prompt
    fx.coord.set_wake_up_alarm(false).expect("noop false");
    assert_eq!(
        *fx.platform.full_screen_intent_prompt_count.lock().unwrap(),
        0
    );

    // Failed schedule_completion_alarm rollback must not prompt
    fx.platform.set_fail_next_alarms(1);
    let schedule_err = fx.coord.set_wake_up_alarm(true);
    assert!(matches!(schedule_err, Err(CoordinatorError::Platform(_))));
    assert_eq!(
        *fx.platform.full_screen_intent_prompt_count.lock().unwrap(),
        0
    );

    // Failed save_active rollback must not prompt
    let store_path = fx.store.base_dir().to_path_buf();
    let hidden_path = fx._tmp.path().join("store_hidden_prompt_test");
    std::fs::rename(&store_path, &hidden_path).expect("rename store out of way");
    let storage_err = fx.coord.set_wake_up_alarm(true);
    std::fs::rename(&hidden_path, &store_path).expect("restore store");
    assert!(matches!(storage_err, Err(CoordinatorError::Storage(_))));
    assert_eq!(
        *fx.platform.full_screen_intent_prompt_count.lock().unwrap(),
        0
    );

    // Successful false -> true transition prompts exactly once
    fx.coord.set_wake_up_alarm(true).expect("enable wake-up");
    assert_eq!(
        *fx.platform.full_screen_intent_prompt_count.lock().unwrap(),
        1
    );

    // Idempotent true -> true no-op must not prompt again
    fx.coord.set_wake_up_alarm(true).expect("noop true");
    assert_eq!(
        *fx.platform.full_screen_intent_prompt_count.lock().unwrap(),
        1
    );

    // restore_on_launch restoring wake_up_alarm == true must not prompt
    let mut restarted = fx.restart();
    match restarted.restore_on_launch(1500).expect("restore resumed") {
        SessionRestoreResult::Resumed(resumed) => assert!(resumed.wake_up_alarm),
        other => panic!("expected Resumed, got {other:?}"),
    }
    assert_eq!(
        *fx.platform.full_screen_intent_prompt_count.lock().unwrap(),
        1
    );

    // Disabling wake-up (true -> false) must not prompt
    restarted.set_wake_up_alarm(false).expect("disable wake-up");
    assert_eq!(
        *fx.platform.full_screen_intent_prompt_count.lock().unwrap(),
        1
    );
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("parent of unscreen-app")
        .parent()
        .expect("parent of crates")
        .to_path_buf()
}

fn read_repo_file(relative_path: &str) -> String {
    let path = repo_root().join(relative_path);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|e| panic!("failed to read dir {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn test_aw7_gentle_completion_receiver_contract() {
    let receiver =
        read_repo_file("android/app/src/main/java/com/unscreen/CompletionAlarmReceiver.java");

    assert!(receiver.contains("CHANNEL_ID = \"unscreen_completion_channel_v3\""));
    assert!(receiver.contains("public static void ensureCompletionChannel(NotificationManager"));
    assert!(receiver.contains("deleteNotificationChannel(\"unscreen_completion_channel\")"));
    assert!(receiver.contains("deleteNotificationChannel(\"unscreen_completion_channel_v2\")"));
    assert!(receiver.contains("channel.setSound(null, null)"));
    assert!(receiver.contains("channel.enableVibration(false)"));
    assert!(receiver.contains("NotificationManager.IMPORTANCE_HIGH"));
    assert!(receiver.contains("NotificationCompat.Builder"));
    assert!(receiver.contains("ensureCompletionChannel(notificationManager)"));
    assert!(!receiver.contains(".setSilent(true)"));
    assert!(!receiver.contains("playNotificationSound"));
    assert!(!receiver.contains("RingtoneManager"));

    assert!(receiver.contains("{0L, 350L, 150L, 350L, 150L, 500L}"));
    assert!(receiver.contains("VibrationEffect.createWaveform(pattern, -1)"));
    assert!(receiver.contains("USAGE_ALARM"));
    assert!(receiver.contains("VIBRATOR_MANAGER_SERVICE"));
    assert!(receiver.contains("VIBRATOR_SERVICE"));
    assert!(receiver.contains("hasVibrator()"));
    assert!(receiver.contains("VibrationAttributes"));
    assert!(receiver.contains("AudioAttributes"));

    let vib_call_pos = receiver
        .find("triggerVibration(context);")
        .expect("onReceive must call triggerVibration(context)");
    let notif_gate_pos = receiver
        .find("areNotificationsEnabled()")
        .expect("onReceive must gate notification posting on areNotificationsEnabled()");
    assert!(vib_call_pos < notif_gate_pos);
}

#[test]
fn test_aw7_wakeup_service_delegates_completion_channel() {
    let service = read_repo_file("android/app/src/main/kotlin/com/unscreen/WakeupAlarmService.kt");
    let fn_start = service
        .find("private fun postSilentFallbackCompletionNotification()")
        .expect("postSilentFallbackCompletionNotification must exist");
    let body = &service[fn_start..];

    assert!(body.contains("CompletionAlarmReceiver.ensureCompletionChannel(notificationManager)"));
    assert!(body.contains(".setSilent(true)"));
    assert!(!body.contains("enableVibration(true)"));
}

#[test]
fn test_aw7_android_rs_haptic_contract_and_no_audio_port_residuals() {
    let android_rs = read_repo_file("crates/unscreen-app/src/platform/android.rs");
    assert!(!android_rs.contains("RingtoneManager"));
    assert!(!android_rs.contains("find_class(\"com/unscreen/"));
    assert!(android_rs.contains("android/os/Build$VERSION"));
    assert!(android_rs.contains("vibrator_manager"));
    assert!(android_rs.contains("getDefaultVibrator"));
    assert!(android_rs.contains("hasVibrator"));
    assert!(android_rs.contains("android/os/VibrationEffect"));
    assert!(android_rs.contains("createWaveform"));
    assert!(android_rs.contains("[0, 350, 150, 350, 150, 500]"));
    assert!(android_rs.contains("android/os/VibrationAttributes"));
    assert!(android_rs.contains("android/media/AudioAttributes"));
    assert!(android_rs.contains("USAGE_ALARM"));
    assert!(android_rs.contains("CONTENT_TYPE_SONIFICATION"));

    let forbidden = [
        concat!("play_completion", "_sound"),
        concat!("PlatformError", "::Audio"),
        concat!("sound", "_count"),
    ];
    let mut rs_files = Vec::new();
    collect_rs_files(&repo_root().join("crates"), &mut rs_files);
    assert!(!rs_files.is_empty());

    for file in rs_files {
        let content = fs::read_to_string(&file).expect("read rs file");
        for needle in forbidden {
            assert!(
                !content.contains(needle),
                "unexpected residual `{needle}` in {}",
                file.display()
            );
        }
    }
}
