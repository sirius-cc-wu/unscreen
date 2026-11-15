//! Unscreen Dioxus application library and presentation views.

#[cfg(all(feature = "desktop", feature = "mobile"))]
compile_error!("Features 'desktop' and 'mobile' cannot be active simultaneously.");

pub mod components;
pub mod coordinator;
pub mod platform;
pub mod views;

pub use components::FrictionDialog;
pub use coordinator::{
    CoordinatorError, LaunchOutcome, PendingDeliberatePause, SessionCoordinator, ViewRoute,
};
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

/// Top-level application component routing between views based on coordinator state.
#[component]
pub fn App() -> Element {
    let mut coordinator = use_signal(|| {
        let store = JsonStore::new(default_storage_dir()).expect("failed to initialize JsonStore");
        #[cfg(target_os = "android")]
        let platform: Arc<dyn unscreen_core::PlatformServices> =
            Arc::new(crate::platform::android::AndroidPlatformServices::new());
        #[cfg(not(target_os = "android"))]
        let platform: Arc<dyn unscreen_core::PlatformServices> =
            Arc::new(crate::platform::desktop::DesktopPlatformServices::new());
        let mut coord = SessionCoordinator::new(store, platform);
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = coord.restore_on_launch(now_secs);
        coord
    });

    use_context_provider(|| coordinator);

    // 1Hz tick loop driving countdown and completion evaluation
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if coordinator.peek().active_session().is_some() && coordinator.peek().is_foreground() {
                let _ = coordinator.write().tick(now_secs);
            }
        }
    });

    let coord_read = coordinator.read();
    if let Some(completed) = coord_read.completed_session() {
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
        match coord_read.current_route() {
            ViewRoute::Home => {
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
                } else {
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
                                let _ = coordinator.write().navigate_to(ViewRoute::History);
                            },
                        }
                    }
                }
            }
            ViewRoute::History => {
                drop(coord_read);
                rsx! {
                    HistoryView {
                        on_back: move |_| {
                            let _ = coordinator.write().navigate_to(ViewRoute::Home);
                        },
                    }
                }
            }
            ViewRoute::AllApps | ViewRoute::ManageApps | ViewRoute::DeliberatePause => {
                drop(coord_read);
                rsx! {
                    div {
                        style: "min-height: 100vh; background-color: #000000; color: #ffffff;",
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
