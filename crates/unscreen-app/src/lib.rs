//! Unscreen Dioxus application library and presentation views.

#[cfg(all(feature = "desktop", feature = "mobile"))]
compile_error!("Features 'desktop' and 'mobile' cannot be active simultaneously.");

pub mod components;
pub mod coordinator;
pub mod platform;
pub mod views;

pub use components::{FrictionDialog, UnlockWaitDialog};
pub use coordinator::{
    reconcile_nav_wakeup, refresh_installed_apps_if_changed, CoordinatorError, NavCoordinatorHost,
    SessionCoordinator, SortedInstalledApps, ViewRoute, VisibleApps,
};
pub use platform::DesktopMockPlatform;
pub use views::{
    ActiveSessionView, AllAppsView, CompletionView, HistoryView, ManageAppsView, PresetPickerView,
};

use dioxus::prelude::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use unscreen_core::{AppPolicy, InstalledApp, JsonStore, UnlockResolution};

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

fn handle_app_launch(mut coordinator: Signal<SessionCoordinator>, app: InstalledApp) {
    if let Err(err) = coordinator.write().request_app_launch(app) {
        coordinator::log_unexpected_coordinator_error("request_app_launch failed", &err);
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

fn render_all_apps_if_active(mut coordinator: Signal<SessionCoordinator>) -> Element {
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
                handle_app_launch(coordinator, app);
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

    let mut unlock_wait_error = use_signal(|| None::<String>);

    use_context_provider(|| coordinator);

    use_effect(move || {
        if coordinator.read().active_unlock_wait().is_none() && unlock_wait_error.peek().is_some() {
            unlock_wait_error.set(None);
        }
    });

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
                    let wake_up_alarm = active.wake_up_alarm;
                    let show_friction_dialog = coord_read.friction_dialog_open();
                    let show_occasional = coord_read.occasional_drawer_open();
                    let visible = coord_read.visible_apps();
                    drop(coord_read);

                    rsx! {
                        ActiveSessionView {
                            remaining_secs: remaining_secs,
                            preset: preset,
                            wake_up_alarm: wake_up_alarm,
                            work_apps: visible.work_apps,
                            occasional_apps: visible.occasional_apps,
                            show_occasional: show_occasional,
                            show_friction_dialog: show_friction_dialog,
                            on_toggle_wake_up: move |enabled| {
                                if let Err(err) = coordinator.write().set_wake_up_alarm(enabled) {
                                    coordinator::log_unexpected_coordinator_error("set_wake_up_alarm failed", &err);
                                }
                            },
                            on_launch_app: move |app| {
                                handle_app_launch(coordinator, app);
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
                render_all_apps_if_active(coordinator)
            }
            ViewRoute::ManageApps => {
                let apps: Vec<(InstalledApp, AppPolicy, bool)> = coord_read
                    .installed_apps()
                    .iter()
                    .cloned()
                    .map(|app| {
                        let policy = coord_read.app_policy(&app.package_name);
                        let is_temporarily_unlocked =
                            coord_read.is_temporarily_unlocked(&app.package_name);
                        (app, policy, is_temporarily_unlocked)
                    })
                    .collect();
                let active_unlock_wait = coord_read.active_unlock_wait().cloned();
                let dialog_error = active_unlock_wait
                    .as_ref()
                    .and_then(|_| unlock_wait_error());
                drop(coord_read);
                rsx! {
                    ManageAppsView {
                        apps: apps,
                        active_unlock_wait: active_unlock_wait,
                        unlock_wait_error: dialog_error,
                        on_tap_app: move |app: InstalledApp| {
                            let (current, is_temporarily_unlocked) = {
                                let coord = coordinator.peek();
                                (
                                    coord.app_policy(&app.package_name),
                                    coord.is_temporarily_unlocked(&app.package_name),
                                )
                            };
                            if current == AppPolicy::Distracting {
                                if is_temporarily_unlocked {
                                    let _ = coordinator
                                        .write()
                                        .revoke_temporary_unlock(&app.package_name);
                                } else {
                                    unlock_wait_error.set(None);
                                    let _ = coordinator
                                        .write()
                                        .begin_unlock_wait(app, current_epoch_secs());
                                }
                            } else {
                                let next = views::manage_apps_view::next_app_policy(current);
                                let _ = coordinator.write().set_app_policy(&app.package_name, next);
                            }
                        },
                        on_cancel_unlock_wait: move |_| {
                            unlock_wait_error.set(None);
                            coordinator.write().cancel_unlock_wait();
                        },
                        on_confirm_unlock_one_session: move |_| {
                            match coordinator
                                .write()
                                .confirm_unlock_wait(UnlockResolution::TemporaryOneSession)
                            {
                                Ok(()) => unlock_wait_error.set(None),
                                Err(err) => unlock_wait_error.set(Some(err.to_string())),
                            }
                        },
                        on_confirm_mark_normal: move |_| {
                            match coordinator
                                .write()
                                .confirm_unlock_wait(UnlockResolution::PermanentNormal)
                            {
                                Ok(()) => unlock_wait_error.set(None),
                                Err(err) => unlock_wait_error.set(Some(err.to_string())),
                            }
                        },
                        on_back: move |_| {
                            unlock_wait_error.set(None);
                            let _ = coordinator.write().navigate_to(ViewRoute::Home);
                        },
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
        }
    }
}

/// Unmangled entrypoint for Android target.
#[cfg(all(target_os = "android", not(test)))]
#[no_mangle]
pub extern "C" fn main() {
    dioxus::mobile::launch(App);
}
