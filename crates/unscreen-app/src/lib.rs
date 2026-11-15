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
pub use views::{
    ActiveSessionView, AllAppsView, CompletionView, DeliberatePauseView, HistoryView,
    ManageAppsView, PresetPickerView,
};

use dioxus::prelude::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use unscreen_core::{AppPolicy, InstalledApp, JsonStore, LauncherNavEvent};

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn handle_nav_event(coordinator: &mut Signal<SessionCoordinator>, event: LauncherNavEvent) {
    match event {
        LauncherNavEvent::Home => coordinator.write().on_home_pressed(),
        LauncherNavEvent::Back => coordinator.write().on_back_pressed(),
        LauncherNavEvent::Pause => coordinator.write().on_pause_lifecycle(),
        LauncherNavEvent::Resume => {
            let _ = coordinator.write().refresh_installed_apps();
            if coordinator.peek().active_session().is_some() {
                let _ = coordinator.write().tick(current_epoch_secs());
            }
        }
    }
}

fn drain_nav_events(coordinator: &mut Signal<SessionCoordinator>) {
    loop {
        let next = coordinator.peek().poll_nav_event();
        match next {
            Some(event) => handle_nav_event(coordinator, event),
            None => break,
        }
    }
}

fn render_all_apps(
    mut coordinator: Signal<SessionCoordinator>,
    apps: Vec<InstalledApp>,
) -> Element {
    rsx! {
        AllAppsView {
            apps: apps,
            on_launch_app: move |app| {
                let _ = coordinator.write().request_app_launch(app, Instant::now());
            },
            on_back: move |_| {
                let _ = coordinator.write().navigate_to(ViewRoute::Home);
            },
        }
    }
}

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
        let _ = coord.restore_on_launch(current_epoch_secs());
        coord
    });

    let mut pause_tick = use_signal(|| 0u64);

    use_context_provider(|| coordinator);

    // 2Hz tick & immediate native navigation/lifecycle event loop
    use_future(move || async move {
        let _ = coordinator.write().refresh_installed_apps();

        loop {
            drain_nav_events(&mut coordinator);

            #[cfg(target_os = "android")]
            {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                    _ = crate::platform::android::nav_notify().notified() => {}
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }

            drain_nav_events(&mut coordinator);

            if coordinator.peek().is_foreground() {
                if coordinator.peek().active_session().is_some() {
                    let _ = coordinator.write().tick(current_epoch_secs());
                }
                if coordinator.peek().pending_pause().is_some() {
                    let next = pause_tick.peek().wrapping_add(1);
                    pause_tick.set(next);
                }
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
                    let show_friction_dialog = coord_read.friction_dialog_open();
                    drop(coord_read);

                    rsx! {
                        ActiveSessionView {
                            remaining_secs: remaining_secs,
                            preset: preset,
                            show_friction_dialog: show_friction_dialog,
                            on_toggle_friction: move |open| {
                                coordinator.write().set_friction_dialog_open(open);
                            },
                            on_open_all_apps: move |_| {
                                let _ = coordinator.write().navigate_to(ViewRoute::AllApps);
                            },
                            on_abandon: move |_| {
                                let _ = coordinator.write().abandon(current_epoch_secs());
                            },
                        }
                    }
                } else {
                    let (pinned_apps, _) = coord_read.visible_apps();
                    drop(coord_read);
                    rsx! {
                        PresetPickerView {
                            pinned_apps: pinned_apps,
                            on_select: move |preset| {
                                let now_millis = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_millis() as u64)
                                    .unwrap_or(0);
                                let _ = coordinator.write().start_session(preset, now_millis);
                            },
                            on_launch_app: move |app| {
                                let _ = coordinator.write().request_app_launch(app, Instant::now());
                            },
                            on_open_all_apps: move |_| {
                                let _ = coordinator.write().navigate_to(ViewRoute::AllApps);
                            },
                            on_open_manage_apps: move |_| {
                                let _ = coordinator.write().navigate_to(ViewRoute::ManageApps);
                            },
                            on_open_history: move |_| {
                                let _ = coordinator.write().navigate_to(ViewRoute::History);
                            },
                        }
                    }
                }
            }
            ViewRoute::AllApps => {
                let (_, all_apps) = coord_read.visible_apps();
                drop(coord_read);
                render_all_apps(coordinator, all_apps)
            }
            ViewRoute::ManageApps => {
                let apps: Vec<(InstalledApp, AppPolicy)> = coord_read
                    .installed_apps()
                    .iter()
                    .cloned()
                    .map(|app| {
                        let policy = coord_read.app_policy(&app.package_name);
                        (app, policy)
                    })
                    .collect();
                drop(coord_read);
                rsx! {
                    ManageAppsView {
                        apps: apps,
                        on_cycle_policy: move |app: InstalledApp| {
                            let current = coordinator.peek().app_policy(&app.package_name);
                            let next = views::manage_apps_view::next_app_policy(current);
                            let _ = coordinator.write().set_app_policy(&app.package_name, next);
                        },
                        on_back: move |_| {
                            let _ = coordinator.write().navigate_to(ViewRoute::Home);
                        },
                    }
                }
            }
            ViewRoute::DeliberatePause => {
                let _ = *pause_tick.read();
                if let Some(pending) = coord_read.pending_pause() {
                    let app = pending.app.clone();
                    let remaining_secs =
                        coord_read.pause_remaining_secs(Instant::now()).unwrap_or(0);
                    drop(coord_read);
                    rsx! {
                        DeliberatePauseView {
                            app: app,
                            remaining_secs: remaining_secs,
                            on_confirm: move |_| {
                                let _ = coordinator.write().confirm_deliberate_pause(Instant::now());
                            },
                            on_cancel: move |_| {
                                coordinator.write().cancel_deliberate_pause();
                            },
                        }
                    }
                } else {
                    let (_, all_apps) = coord_read.visible_apps();
                    drop(coord_read);
                    render_all_apps(coordinator, all_apps)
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
        }
    }
}

/// Unmangled entrypoint for Android target.
#[cfg(all(target_os = "android", not(test)))]
#[no_mangle]
pub extern "C" fn main() {
    dioxus::mobile::launch(App);
}
