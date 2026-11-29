//! Unscreen Dioxus application library and presentation views.

#[cfg(all(feature = "desktop", feature = "mobile"))]
compile_error!("Features 'desktop' and 'mobile' cannot be active simultaneously.");

pub mod components;
pub mod coordinator;
pub mod platform;
pub mod views;

pub use components::FrictionDialog;
pub use coordinator::{
    reconcile_nav_wakeup, refresh_installed_apps_if_changed, CoordinatorError, LaunchOutcome,
    NavCoordinatorHost, PendingDeliberatePause, SessionCoordinator, SortedInstalledApps, ViewRoute,
    VisibleApps,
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
use unscreen_core::{AppPolicy, InstalledApp, JsonStore};

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl NavCoordinatorHost for Signal<SessionCoordinator> {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R {
        f(&self.peek())
    }

    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R {
        f(&mut self.write())
    }
}

fn handle_app_launch(
    mut coordinator: Signal<SessionCoordinator>,
    mut pause_tick: Signal<Option<u32>>,
    app: InstalledApp,
) {
    match coordinator.write().request_app_launch(app, Instant::now()) {
        Ok(LaunchOutcome::PendingPause) => pause_tick.set(Some(5)),
        Ok(LaunchOutcome::Launched) => {}
        Err(err) => {
            coordinator::log_unexpected_coordinator_error("request_app_launch failed", &err);
        }
    }
}

fn render_preset_picker(mut coordinator: Signal<SessionCoordinator>) -> Element {
    rsx! {
        PresetPickerView {
            on_select: move |preset| {
                let now_millis = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let _ = coordinator.write().start_session(preset, now_millis);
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

fn render_all_apps_if_active(
    mut coordinator: Signal<SessionCoordinator>,
    pause_tick: Signal<Option<u32>>,
) -> Element {
    let all_apps = {
        let coord_read = coordinator.read();
        coord_read
            .active_session()
            .map(|_| coord_read.visible_apps().all_apps)
    };
    let Some(apps) = all_apps else {
        return render_preset_picker(coordinator);
    };
    rsx! {
        AllAppsView {
            apps: apps,
            on_launch_app: move |app| {
                handle_app_launch(coordinator, pause_tick, app);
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

    let mut pause_tick = use_signal(|| Some(5u32));

    use_context_provider(|| coordinator);

    // 2Hz tick & immediate native navigation/lifecycle event loop
    use_future(move || async move {
        refresh_installed_apps_if_changed(&mut coordinator);

        loop {
            #[cfg(target_os = "android")]
            {
                if !coordinator.peek().is_foreground() {
                    crate::platform::android::nav_notify().notified().await;
                } else {
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                        _ = crate::platform::android::nav_notify().notified() => {}
                    }
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }

            if coordinator.peek().is_foreground() {
                let now_secs = current_epoch_secs();
                reconcile_nav_wakeup(&mut coordinator, now_secs);

                if coordinator.peek().is_foreground() {
                    let current_rem = coordinator.peek().pause_remaining_secs(Instant::now());
                    if current_rem.is_some() && current_rem != *pause_tick.peek() {
                        pause_tick.set(current_rem);
                    }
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
                    let show_occasional = coord_read.occasional_drawer_open();
                    let visible = coord_read.visible_apps();
                    drop(coord_read);

                    rsx! {
                        ActiveSessionView {
                            remaining_secs: remaining_secs,
                            preset: preset,
                            work_apps: visible.work_apps,
                            occasional_apps: visible.occasional_apps,
                            show_occasional: show_occasional,
                            show_friction_dialog: show_friction_dialog,
                            on_launch_app: move |app| {
                                handle_app_launch(coordinator, pause_tick, app);
                            },
                            on_toggle_occasional: move |open| {
                                coordinator.write().set_occasional_drawer_open(open);
                            },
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
                    drop(coord_read);
                    render_preset_picker(coordinator)
                }
            }
            ViewRoute::AllApps => {
                drop(coord_read);
                render_all_apps_if_active(coordinator, pause_tick)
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
                let remaining_secs = (*pause_tick.read()).unwrap_or(5);
                if let Some(pending) = coord_read.pending_pause() {
                    let app = pending.app.clone();
                    drop(coord_read);
                    rsx! {
                        DeliberatePauseView {
                            app: app,
                            remaining_secs: remaining_secs,
                            on_confirm: move |_| {
                                if let Err(err) =
                                    coordinator.write().confirm_deliberate_pause(Instant::now())
                                {
                                    coordinator::log_unexpected_coordinator_error(
                                        "confirm_deliberate_pause failed",
                                        &err,
                                    );
                                }
                            },
                            on_cancel: move |_| {
                                coordinator.write().cancel_deliberate_pause();
                            },
                        }
                    }
                } else {
                    drop(coord_read);
                    render_all_apps_if_active(coordinator, pause_tick)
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
