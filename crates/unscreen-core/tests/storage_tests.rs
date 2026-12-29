//! Storage persistence tests for unscreen-core JsonStore.

use tempfile::tempdir;
use unscreen_core::{
    AppPolicy, CompletionAlarmMode, DurationPreset, FocusSession, JsonStore, LauncherConfig,
    SessionLog, SessionState, StorageError,
};

/// AC-1.5: JsonStore atomic persistence:
/// saving active session creates active_session.json;
/// loading after crash restores session;
/// clear_active is idempotent;
/// duplicate log.id is not appended twice;
/// missing files return Ok(None) and Ok(Vec::new()).
#[test]
fn test_ac_1_5_json_store_active_session_lifecycle() {
    let tmp = tempdir().expect("Failed to create tempdir");
    let store_dir = tmp.path().join("unscreen_storage");

    // Creates directory automatically if missing
    let store = JsonStore::new(&store_dir).expect("Failed to create JsonStore");
    assert!(store_dir.exists());

    // 1. Missing active session returns Ok(None)
    let initial_active = store.load_active().expect("Failed to load active");
    assert!(initial_active.is_none());

    // 2. Saving active session creates active_session.json
    let session = FocusSession::start(DurationPreset::TwentyMinutes, 1_700_000_000_000);
    store
        .save_active(&session)
        .expect("Failed to save active session");

    let active_path = store_dir.join("active_session.json");
    assert!(active_path.exists());

    // 3. Loading restores identical session state
    let loaded = store
        .load_active()
        .expect("Failed to reload active")
        .expect("Session missing");
    assert_eq!(loaded, session);

    // 4. Overwriting active session updates file atomically
    let mut updated_session = session.clone();
    updated_session.last_known_remaining_secs = 1000;
    store
        .save_active(&updated_session)
        .expect("Failed to update active session");

    let reloaded = store
        .load_active()
        .expect("Failed to reload active")
        .expect("Session missing");
    assert_eq!(reloaded.last_known_remaining_secs, 1000);

    // 5. clear_active removes active_session.json
    store
        .clear_active()
        .expect("Failed to clear active session");
    assert!(!active_path.exists());
    assert!(store.load_active().expect("Load failed").is_none());

    // 6. clear_active is idempotent (succeeds even if file is already deleted)
    store
        .clear_active()
        .expect("clear_active must be idempotent");
}

#[test]
fn test_ac_1_5_json_store_history_lifecycle_and_deduplication() {
    let tmp = tempdir().expect("Failed to create tempdir");
    let store = JsonStore::new(tmp.path()).expect("Failed to initialize store");

    // 1. Missing history file returns empty vector
    let history = store.get_session_history().expect("Failed to load history");
    assert!(history.is_empty());

    let log1 = SessionLog {
        id: 100,
        preset: DurationPreset::ThirtyMinutes,
        started_at_epoch_secs: 1000,
        ended_at_epoch_secs: 2800,
        planned_secs: 1800,
        elapsed_secs: 1800,
        state: SessionState::Completed,
    };

    let log2 = SessionLog {
        id: 200,
        preset: DurationPreset::SixtyMinutes,
        started_at_epoch_secs: 5000, // Later in time
        ended_at_epoch_secs: 8600,
        planned_secs: 3600,
        elapsed_secs: 3600,
        state: SessionState::Completed,
    };

    // 2. Append log1
    store.append_log(&log1).expect("Failed to append log1");
    let history = store.get_session_history().expect("Failed to load history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0], log1);

    // 3. Append log1 again (duplicate ID) -> deduplicated, length remains 1
    store
        .append_log(&log1)
        .expect("Failed to append duplicate log1");
    let history = store.get_session_history().expect("Failed to load history");
    assert_eq!(history.len(), 1, "Duplicate log ID must not be appended");

    // 4. Append log2 (started later) -> both present, sorted chronologically descending
    store.append_log(&log2).expect("Failed to append log2");
    let history = store.get_session_history().expect("Failed to load history");
    assert_eq!(history.len(), 2);
    assert_eq!(history[0], log2, "Most recent session must be first");
    assert_eq!(history[1], log1);

    // Verify history file exists
    assert!(tmp.path().join("session_history.json").exists());
}

#[test]
fn test_no_leftover_temporary_files() {
    let tmp = tempdir().expect("Failed to create tempdir");
    let store = JsonStore::new(tmp.path()).expect("Failed to init store");

    let session = FocusSession::start(DurationPreset::TenMinutes, 10_000);
    store.save_active(&session).expect("Failed to save active");

    let log = session.abandon(15);
    store.append_log(&log).expect("Failed to append log");

    // Verify no temporary .tmp files remain in store directory
    let entries = std::fs::read_dir(tmp.path()).expect("read_dir failed");
    for entry in entries {
        let entry = entry.expect("valid entry");
        let name = entry.file_name().to_string_lossy().to_string();
        assert!(
            !name.ends_with(".tmp"),
            "Leftover temporary file found: {}",
            name
        );
    }
}

#[test]
fn test_launcher_config_persistence_lifecycle() {
    let tmp = tempdir().expect("Failed to create tempdir");
    let store = JsonStore::new(tmp.path()).expect("Failed to initialize store");

    // 1. Missing launcher_config.json returns default
    let initial = store
        .load_launcher_config()
        .expect("Failed to load missing config");
    assert_eq!(initial, LauncherConfig::default());

    // 2. Whitespace-only launcher_config.json returns default
    let config_path = tmp.path().join(JsonStore::LAUNCHER_CONFIG_FILE);
    std::fs::write(&config_path, b"   \n\t  ").expect("Failed to write whitespace");
    let whitespace_loaded = store
        .load_launcher_config()
        .expect("Failed to load whitespace config");
    assert_eq!(whitespace_loaded, LauncherConfig::default());

    // 3. Save and reload policies atomically
    let mut config = LauncherConfig::default();
    config.set_policy("com.example.camera", AppPolicy::Work);
    config.set_policy("com.example.maps", AppPolicy::Occasional);
    config.set_policy("com.youtube", AppPolicy::Distracting);
    store
        .save_launcher_config(&config)
        .expect("Failed to save launcher config");
    assert!(config_path.exists());

    let reloaded = store
        .load_launcher_config()
        .expect("Failed to reload launcher config");
    assert_eq!(reloaded, config);

    // 3b. Legacy "Pinned" entry on disk migrates seamlessly to AppPolicy::Work
    std::fs::write(
        &config_path,
        br#"{"policies":{"com.example.camera":"Pinned"}}"#,
    )
    .expect("Failed to write legacy config");
    let migrated = store
        .load_launcher_config()
        .expect("Failed to load legacy config");
    assert_eq!(migrated.policy_for("com.example.camera"), AppPolicy::Work);

    // Verify no temporary .tmp files remain
    for entry in std::fs::read_dir(tmp.path()).expect("read_dir failed") {
        let name = entry
            .expect("valid entry")
            .file_name()
            .to_string_lossy()
            .to_string();
        assert!(
            !name.ends_with(".tmp"),
            "Leftover temporary file found: {}",
            name
        );
    }

    // 4. Corrupt JSON returns StorageError::Serialization
    std::fs::write(&config_path, b"{not valid json").expect("Failed to write corrupt json");
    let err = store.load_launcher_config();
    assert!(matches!(err, Err(StorageError::Serialization(_))));
}

#[test]
fn test_w3_legacy_active_session_without_wake_up_alarm_defaults_false() {
    let tmp = tempdir().expect("Failed to create tempdir");
    let store = JsonStore::new(tmp.path()).expect("Failed to initialize store");
    let active_path = tmp.path().join(JsonStore::ACTIVE_SESSION_FILE);

    let legacy_json = r#"{
        "id": 1700000000000,
        "preset": "TwentyMinutes",
        "started_at_epoch_secs": 1700000000,
        "target_end_epoch_secs": 1700001200,
        "last_known_remaining_secs": 900,
        "state": "Active"
    }"#;
    std::fs::write(&active_path, legacy_json).expect("Failed to write legacy active_session.json");

    let loaded = store
        .load_active()
        .expect("Legacy active_session.json must deserialize")
        .expect("Expected Some(FocusSession)");
    assert!(!loaded.wake_up_alarm);
    assert_eq!(loaded.alarm_mode(), CompletionAlarmMode::Gentle);

    let mut enabled = loaded;
    enabled.wake_up_alarm = true;
    store.save_active(&enabled).expect("save active");

    let reloaded = store
        .load_active()
        .expect("reload active")
        .expect("Expected Some(FocusSession)");
    assert!(reloaded.wake_up_alarm);
    assert_eq!(reloaded.alarm_mode(), CompletionAlarmMode::WakeUp);
}

#[test]
fn test_launcher_config_temporary_unlocks_persistence_and_pruning() {
    let tmp = tempdir().expect("Failed to create tempdir");
    let store = JsonStore::new(tmp.path()).expect("Failed to initialize store");
    let config_path = tmp.path().join(JsonStore::LAUNCHER_CONFIG_FILE);

    let mut config = LauncherConfig::default();
    config.set_policy("com.youtube", AppPolicy::Distracting);
    store
        .save_launcher_config(&config)
        .expect("Failed to save config without temporary unlocks");
    let raw_empty = std::fs::read_to_string(&config_path).expect("read raw empty");
    assert!(
        !raw_empty.contains("temporary_unlocks"),
        "Empty temporary_unlocks must be omitted from JSON"
    );

    std::fs::write(
        &config_path,
        br#"{"policies":{"com.youtube":"Distracting"}}"#,
    )
    .expect("Failed to write legacy config");
    let legacy = store
        .load_launcher_config()
        .expect("Legacy config without temporary_unlocks must load");
    assert_eq!(legacy.policy_for("com.youtube"), AppPolicy::Distracting);
    assert!(!legacy.has_temporary_unlocks());

    assert!(config.grant_temporary_unlock("com.youtube"));
    store
        .save_launcher_config(&config)
        .expect("Failed to save config with temporary unlock");
    let reloaded = store
        .load_launcher_config()
        .expect("Failed to reload config with temporary unlock");
    assert!(reloaded.is_temporarily_unlocked("com.youtube"));
    assert_eq!(reloaded.policy_for("com.youtube"), AppPolicy::Distracting);

    std::fs::write(
        &config_path,
        br#"{"policies":{"com.youtube":"Distracting","com.camera":"Work"},"temporary_unlocks":["com.youtube","com.camera","com.orphan"]}"#,
    )
    .expect("Failed to write config with orphaned unlocks");
    let normalized = store
        .load_launcher_config()
        .expect("Failed to load and normalize config");
    assert!(normalized.is_temporarily_unlocked("com.youtube"));
    assert!(!normalized.is_temporarily_unlocked("com.camera"));
    assert!(!normalized.is_temporarily_unlocked("com.orphan"));
    assert_eq!(normalized.temporary_unlocks.len(), 1);
}

#[test]
fn test_legacy_ten_minutes_preset_deserializes_alongside_five_minutes() {
    let tmp = tempdir().expect("Failed to create tempdir");
    let store = JsonStore::new(tmp.path()).expect("Failed to initialize store");
    let active_path = tmp.path().join(JsonStore::ACTIVE_SESSION_FILE);
    let history_path = tmp.path().join(JsonStore::SESSION_HISTORY_FILE);

    let legacy_active_json = r#"{
        "id": 1700000000000,
        "preset": "TenMinutes",
        "started_at_epoch_secs": 1700000000,
        "target_end_epoch_secs": 1700000600,
        "last_known_remaining_secs": 420,
        "state": "Active"
    }"#;
    std::fs::write(&active_path, legacy_active_json).expect("Failed to write active_session.json");

    let active = store
        .load_active()
        .expect("Legacy TenMinutes active_session.json must deserialize")
        .expect("Expected Some(FocusSession)");
    assert_eq!(active.preset, DurationPreset::TenMinutes);
    assert_eq!(active.preset.as_str(), "10m");
    assert_eq!(active.preset.as_seconds(), 600);
    assert_eq!(active.last_known_remaining_secs, 420);

    let history_json = r#"[
        {
            "id": 2000,
            "preset": "FiveMinutes",
            "started_at_epoch_secs": 1700002000,
            "ended_at_epoch_secs": 1700002300,
            "planned_secs": 300,
            "elapsed_secs": 300,
            "state": "Completed"
        },
        {
            "id": 1000,
            "preset": "TenMinutes",
            "started_at_epoch_secs": 1700001000,
            "ended_at_epoch_secs": 1700001600,
            "planned_secs": 600,
            "elapsed_secs": 600,
            "state": "Completed"
        }
    ]"#;
    std::fs::write(&history_path, history_json).expect("Failed to write session_history.json");

    let history = store
        .get_session_history()
        .expect("History with TenMinutes and FiveMinutes must deserialize");
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].preset, DurationPreset::FiveMinutes);
    assert_eq!(history[0].preset.as_str(), "5m");
    assert_eq!(history[0].preset.as_seconds(), 300);
    assert_eq!(history[1].preset, DurationPreset::TenMinutes);
    assert_eq!(history[1].preset.as_str(), "10m");
    assert_eq!(history[1].preset.as_seconds(), 600);
}
