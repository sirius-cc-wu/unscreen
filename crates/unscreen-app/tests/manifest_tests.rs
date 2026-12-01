//! Slice S3: Automated host tests for Android manifest configuration and platform adapter.
//!
//! Validates:
//! - AC-3.1: Manifest permission declarations & component registrations
//! - AC-3.2: Manifest zero-network invariant (no INTERNET permission)
//! - AC-3.3: Platform interface alarm scheduling & cancellation via MockPlatformServices

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use unscreen_app::coordinator::SessionCoordinator;
use unscreen_app::platform::MockPlatformServices;
use unscreen_core::{CompletionAlarmMode, DurationPreset, JsonStore, PlatformServices};

fn get_manifest_content() -> String {
    let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("parent of unscreen-app")
        .parent()
        .expect("parent of crates")
        .join("android/app/src/main/AndroidManifest.xml");

    assert!(
        manifest_path.exists(),
        "AndroidManifest.xml does not exist at {:?}",
        manifest_path
    );

    fs::read_to_string(&manifest_path).expect("failed to read AndroidManifest.xml")
}

fn extract_component_block<'a>(content: &'a str, tag: &str, name_attr: &str) -> &'a str {
    let name_needle = format!("android:name=\"{name_attr}\"");
    let name_pos = content
        .find(&name_needle)
        .unwrap_or_else(|| panic!("Manifest must declare {name_needle}"));
    let open_tag = format!("<{tag}");
    let start = content[..name_pos]
        .rfind(&open_tag)
        .unwrap_or_else(|| panic!("Manifest missing opening <{tag} for {name_attr}"));
    let first_gt = content[start..]
        .find('>')
        .unwrap_or_else(|| panic!("Manifest missing '>' for <{tag} {name_attr}"));
    let end = if content[start..start + first_gt].ends_with('/') {
        start + first_gt + 1
    } else {
        let close_tag = format!("</{tag}>");
        let close_pos = content[start..]
            .find(&close_tag)
            .unwrap_or_else(|| panic!("Manifest missing closing </{tag}> for {name_attr}"));
        start + close_pos + close_tag.len()
    };
    &content[start..end]
}

#[test]
fn test_ac_3_1_manifest_permissions_and_components() {
    let content = get_manifest_content();

    // 1. Mandatory Permissions (ADR-001 INV-04)
    assert!(
        content.contains("android.permission.USE_EXACT_ALARM"),
        "Manifest must declare android.permission.USE_EXACT_ALARM"
    );

    assert!(
        content.contains("android.permission.SCHEDULE_EXACT_ALARM"),
        "Manifest must declare android.permission.SCHEDULE_EXACT_ALARM"
    );
    assert!(
        content.contains("android:maxSdkVersion=\"32\""),
        "SCHEDULE_EXACT_ALARM must specify android:maxSdkVersion=\"32\""
    );

    assert!(
        content.contains("android.permission.VIBRATE"),
        "Manifest must declare android.permission.VIBRATE"
    );

    assert!(
        content.contains("android.permission.WAKE_LOCK"),
        "Manifest must declare android.permission.WAKE_LOCK"
    );

    assert!(
        content.contains("android.permission.POST_NOTIFICATIONS"),
        "Manifest must declare android.permission.POST_NOTIFICATIONS"
    );

    // 2. Component Registrations (scoped per component element)
    let main_activity_block =
        extract_component_block(&content, "activity", "com.unscreen.MainActivity");
    assert!(
        main_activity_block.contains("android:theme=\"@style/AppTheme\""),
        "MainActivity must specify android:theme=\"@style/AppTheme\""
    );
    assert!(
        main_activity_block.contains("android:launchMode=\"singleTask\""),
        "MainActivity must specify android:launchMode=\"singleTask\""
    );
    assert!(
        !main_activity_block.contains("showWhenLocked")
            && !main_activity_block.contains("turnScreenOn"),
        "MainActivity must not declare lock-screen wakeup attributes"
    );

    let receiver_block = extract_component_block(&content, "receiver", ".CompletionAlarmReceiver");
    assert!(
        receiver_block.contains("android:exported=\"false\""),
        "CompletionAlarmReceiver must have android:exported=\"false\""
    );

    // 3. Wake-Up Alarm Permissions, Service, and Activity (AW3, W8)
    for perm in [
        "android.permission.FOREGROUND_SERVICE",
        "android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK",
        "android.permission.USE_FULL_SCREEN_INTENT",
    ] {
        assert!(content.contains(perm), "Manifest must declare {perm}");
    }

    let service_block = extract_component_block(&content, "service", ".WakeupAlarmService");
    assert!(
        service_block.contains("android:exported=\"false\""),
        "WakeupAlarmService must have android:exported=\"false\""
    );
    assert!(
        service_block.contains("android:foregroundServiceType=\"mediaPlayback\""),
        "WakeupAlarmService must declare foregroundServiceType=\"mediaPlayback\""
    );

    let wakeup_activity_block =
        extract_component_block(&content, "activity", ".WakeupAlarmActivity");
    assert!(
        wakeup_activity_block.contains("android:exported=\"false\""),
        "WakeupAlarmActivity must have android:exported=\"false\""
    );
    for attr in [
        "android:excludeFromRecents=\"true\"",
        "android:launchMode=\"singleTop\"",
        "android:showWhenLocked=\"true\"",
        "android:turnScreenOn=\"true\"",
        "android:taskAffinity=\"\"",
        "android:theme=\"@style/WakeupAlarmTheme\"",
    ] {
        assert!(
            wakeup_activity_block.contains(attr),
            "WakeupAlarmActivity must declare {attr}"
        );
    }
}

#[test]
fn test_ac_3_2_manifest_zero_network_boundary() {
    let content = get_manifest_content();

    // Invariant INV-03: Zero Network Boundary
    assert!(
        !content.contains("android.permission.INTERNET"),
        "Violation of ADR-001 INV-03: AndroidManifest.xml must strictly contain NO android.permission.INTERNET"
    );
    assert!(
        !content.contains("ACCESS_NETWORK_STATE"),
        "Violation of ADR-001 INV-03: AndroidManifest.xml must not contain ACCESS_NETWORK_STATE"
    );
    assert!(
        !content.contains("ACCESS_WIFI_STATE"),
        "Violation of ADR-001 INV-03: AndroidManifest.xml must not contain ACCESS_WIFI_STATE"
    );
}

#[test]
fn test_ac_3_3_platform_alarm_scheduling_and_cancellation() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let store = JsonStore::new(temp_dir.path()).expect("json store");
    let mock_platform = Arc::new(MockPlatformServices::new());
    let mut coordinator = SessionCoordinator::new(store, mock_platform.clone());

    // 1. Direct platform dispatch verification
    let session_id = 123456789;
    let target_epoch_secs = 10001800;
    assert!(mock_platform
        .schedule_completion_alarm(session_id, target_epoch_secs, CompletionAlarmMode::Gentle)
        .is_ok());
    assert!(mock_platform
        .schedule_completion_alarm(session_id, target_epoch_secs, CompletionAlarmMode::WakeUp)
        .is_ok());
    {
        let scheduled = mock_platform.scheduled_alarms.lock().unwrap();
        assert_eq!(scheduled.len(), 2);
        assert_eq!(
            scheduled[0],
            (session_id, target_epoch_secs, CompletionAlarmMode::Gentle)
        );
        assert_eq!(
            scheduled[1],
            (session_id, target_epoch_secs, CompletionAlarmMode::WakeUp)
        );
    }

    assert!(mock_platform.start_wakeup_alarm(session_id).is_ok());
    assert_eq!(
        *mock_platform.wakeup_alarm_started.lock().unwrap(),
        vec![session_id]
    );
    assert!(mock_platform.stop_wakeup_alarm().is_ok());
    assert_eq!(*mock_platform.wakeup_alarm_stop_count.lock().unwrap(), 1);

    assert!(mock_platform.cancel_completion_alarm().is_ok());
    assert_eq!(*mock_platform.alarm_cancel_count.lock().unwrap(), 1);

    assert!(mock_platform.trigger_haptic().is_ok());
    assert_eq!(*mock_platform.haptic_count.lock().unwrap(), 1);

    assert!(mock_platform.play_completion_sound().is_ok());
    assert_eq!(*mock_platform.sound_count.lock().unwrap(), 1);

    assert!(mock_platform.cancel_notification().is_ok());
    assert_eq!(*mock_platform.notification_cancel_count.lock().unwrap(), 1);

    // 2. Coordinator-driven lifecycle alarm dispatch verification
    let start_now_millis = 1_000_000_000;
    let start_now_secs = 1_000_000;
    let session = coordinator
        .start_session(DurationPreset::TwentyMinutes, start_now_millis)
        .expect("start session");

    // Check alarm was scheduled via coordinator
    {
        let scheduled = mock_platform.scheduled_alarms.lock().unwrap();
        assert_eq!(scheduled.len(), 3);
        assert_eq!(
            scheduled[2],
            (
                session.id,
                start_now_secs + 1200,
                CompletionAlarmMode::Gentle
            )
        );
    }

    // Abandon cancels alarm
    let _ = coordinator.abandon(start_now_secs + 300);
    assert_eq!(*mock_platform.alarm_cancel_count.lock().unwrap(), 2);

    // 3. Rollback on platform failure (INV-05)
    mock_platform.set_fail_alarm(true);
    let fail_result =
        coordinator.start_session(DurationPreset::TenMinutes, start_now_millis + 1000);
    assert!(
        fail_result.is_err(),
        "Session start must fail if alarm scheduling fails (INV-05)"
    );
    assert!(coordinator.active_session().is_none());
}

#[test]
fn test_s5_manifest_launcher_categories_and_queries() {
    let content = get_manifest_content();

    // MainActivity launcher categories (ADR-004)
    let main_activity_block =
        extract_component_block(&content, "activity", "com.unscreen.MainActivity");
    assert!(
        main_activity_block.contains("android.intent.category.HOME"),
        "MainActivity must declare android.intent.category.HOME"
    );
    assert!(
        main_activity_block.contains("android.intent.category.DEFAULT"),
        "MainActivity must declare android.intent.category.DEFAULT"
    );

    // Package visibility <queries> block for launchable apps (API 30+)
    let queries_start = content
        .find("<queries>")
        .expect("Manifest must contain <queries> block");
    let queries_end = content[queries_start..]
        .find("</queries>")
        .expect("Manifest must close </queries> block")
        + queries_start;
    let queries_block = &content[queries_start..queries_end];
    assert!(
        queries_block.contains("android.intent.action.MAIN"),
        "<queries> must declare android.intent.action.MAIN"
    );
    assert!(
        queries_block.contains("android.intent.category.LAUNCHER"),
        "<queries> must declare android.intent.category.LAUNCHER"
    );

    // Zero-network compliance (INV-03) and no broad QUERY_ALL_PACKAGES
    assert!(
        !content.contains("android.permission.INTERNET"),
        "INV-03 violation: INTERNET permission forbidden"
    );
    assert!(
        !content.contains("ACCESS_NETWORK_STATE"),
        "INV-03 violation: ACCESS_NETWORK_STATE forbidden"
    );
    assert!(
        !content.contains("ACCESS_WIFI_STATE"),
        "INV-03 violation: ACCESS_WIFI_STATE forbidden"
    );
    assert!(
        !content.contains("QUERY_ALL_PACKAGES"),
        "ADR-004: Manifest must use <queries> instead of QUERY_ALL_PACKAGES"
    );
}

#[cfg(not(target_os = "android"))]
#[test]
fn test_s5_desktop_platform_sample_apps() {
    let desktop = unscreen_app::platform::DesktopPlatformServices::new();
    let apps = desktop
        .list_installed_apps()
        .expect("desktop list_installed_apps");
    let labels: Vec<&str> = apps.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["Camera", "Maps", "Messages", "Notes", "Threads", "X", "YouTube"]
    );
    assert!(desktop
        .launch_app(&apps[0].package_name, &apps[0].activity_name)
        .is_ok());
}
