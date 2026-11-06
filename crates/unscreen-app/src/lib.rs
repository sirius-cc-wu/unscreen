//! Unscreen Dioxus application library and presentation views.

#[cfg(all(feature = "desktop", feature = "mobile"))]
compile_error!("Features 'desktop' and 'mobile' cannot be active simultaneously.");

pub mod components;
pub mod coordinator;
pub mod platform;
pub mod views;

pub use components::FrictionDialog;
pub use coordinator::{CoordinatorError, SessionCoordinator};
pub use platform::DesktopMockPlatform;
pub use views::{ActiveSessionView, CompletionView, HistoryView, PresetPickerView};

use dioxus::prelude::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use unscreen_core::JsonStore;

/// Default storage directory for local durable JSON storage.
pub fn default_storage_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        if let Ok(dir) = crate::platform::android::get_files_dir() {
            return dir;
        }
    }
    if let Some(proj_dirs) = directories::ProjectDirs::from("com", "unscreen", "unscreen") {
        proj_dirs.data_local_dir().to_path_buf()
    } else {
        PathBuf::from(".unscreen_data")
    }
}

/// Navigation routes for idle presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewRoute {
    #[default]
    PresetPicker,
    History,
}

/// Top-level application component routing between views based on coordinator state.
#[component]
pub fn App() -> Element {
    let mut current_route = use_signal(ViewRoute::default);
    let mut coordinator = use_signal(|| {
        let store = JsonStore::new(default_storage_dir()).expect("failed to initialize JsonStore");
        #[cfg(target_os = "android")]
        let platform: Arc<dyn unscreen_core::PlatformServices> =
            Arc::new(crate::platform::android::AndroidPlatformServices::new());
        #[cfg(not(target_os = "android"))]
        let platform: Arc<dyn unscreen_core::PlatformServices> =
            Arc::new(crate::platform::mock::DesktopMockPlatform::new());
        let mut coord = SessionCoordinator::new(store, platform);
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = coord.restore_on_launch(now_secs);
        coord
    });

    // 1Hz tick loop driving countdown and completion evaluation
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let mut coord = coordinator.write();
            if coord.active_session().is_some() {
                let _ = coord.tick(now_secs);
            }
        }
    });

    let coord_read = coordinator.read();
    if let Some(active) = coord_read.active_session() {
        let remaining_secs = active.last_known_remaining_secs;
        let preset = active.preset;
        drop(coord_read);

        rsx! {
            ActiveSessionView {
                remaining_secs: remaining_secs,
                preset: preset,
                on_abandon: move |_| {
                    let now_secs = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let _ = coordinator.write().abandon(now_secs);
                },
            }
        }
    } else if let Some(completed) = coord_read.completed_session() {
        let log = completed.clone();
        drop(coord_read);

        rsx! {
            CompletionView {
                log: log,
                on_dismiss: move |_| {
                    let _ = coordinator.write().dismiss_completion();
                },
            }
        }
    } else {
        match *current_route.read() {
            ViewRoute::PresetPicker => {
                drop(coord_read);
                rsx! {
                    PresetPickerView {
                        on_select: move |preset| {
                            let now_millis = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map(|d| d.as_millis() as u64)
                                .unwrap_or(0);
                            let _ = coordinator.write().start_session(preset, now_millis);
                        },
                        on_open_history: move |_| {
                            current_route.set(ViewRoute::History);
                        },
                    }
                }
            }
            ViewRoute::History => {
                let summaries = coord_read.load_daily_summaries(0).unwrap_or_default();
                let history = coord_read.load_history().unwrap_or_default();
                drop(coord_read);
                rsx! {
                    HistoryView {
                        summaries: summaries,
                        history: history,
                        on_back: move |_| {
                            current_route.set(ViewRoute::PresetPicker);
                        },
                    }
                }
            }
        }
    }
}

/// Unmangled entrypoint for Android target.
#[cfg(all(target_os = "android", not(test)))]
#[no_mangle]
pub extern "C" fn main() {
    dioxus::mobile::launch(App);
}
