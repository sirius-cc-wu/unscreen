//! Unscreen Dioxus application library and presentation views.

#[cfg(all(feature = "desktop", feature = "mobile"))]
compile_error!("Features 'desktop' and 'mobile' cannot be active simultaneously.");

pub mod components;
pub mod coordinator;
pub mod platform;
pub mod views;

pub use components::FrictionDialog;
pub use coordinator::{
    CoordinatorError, LaunchOutcome, PendingDeliberatePause, SessionCoordinator,
    SortedInstalledApps, ViewRoute,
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

/// Abstraction for accessing session coordinator state in navigation lifecycle loops.
pub trait NavCoordinatorHost {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R;
    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R;
}

impl NavCoordinatorHost for Signal<SessionCoordinator> {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R {
        f(&self.peek())
    }

    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R {
        f(&mut self.write())
    }
}

/// Queries installed apps if foregrounded and updates coordinator state only if the sorted list changed.
pub fn refresh_installed_apps_if_changed<H: NavCoordinatorHost>(host: &mut H) {
    if !host.peek_coord(|c| c.is_foreground()) {
        return;
    }
    let query_res = host.peek_coord(|c| c.query_sorted_installed_apps());
    let Ok(new_apps) = query_res else {
        return;
    };
    let should_apply =
        host.peek_coord(|c| c.is_foreground() && new_apps.as_slice() != c.installed_apps());
    if should_apply {
        host.write_coord(|c| c.apply_sorted_installed_apps(new_apps));
    }
}

/// Dispatches an individual navigation event if pre-write predicate passes and host is foregrounded.
pub fn handle_nav_event<H: NavCoordinatorHost>(host: &mut H, event: LauncherNavEvent) {
    if !host.peek_coord(|c| c.should_apply_nav_event(event)) {
        return;
    }
    if !host.peek_coord(|c| c.is_foreground()) {
        host.peek_coord(|c| c.requeue_nav_event(event));
        return;
    }
    host.write_coord(|c| match event {
        LauncherNavEvent::Home => c.on_home_pressed(),
        LauncherNavEvent::Back => c.on_back_pressed(),
        LauncherNavEvent::Pause => c.on_pause_lifecycle(),
        LauncherNavEvent::Resume => {}
    });
}

/// Drains queued navigation events, coalescing `Resume` refresh and breaking on backgrounding.
pub fn drain_nav_events<H: NavCoordinatorHost>(host: &mut H) {
    let mut saw_resume = false;
    loop {
        let next = host.peek_coord(|c| c.poll_nav_event());
        let Some(event) = next else {
            break;
        };
        saw_resume |= matches!(event, LauncherNavEvent::Resume);
        handle_nav_event(host, event);
        if !host.peek_coord(|c| c.is_foreground()) {
            break;
        }
    }
    if saw_resume {
        refresh_installed_apps_if_changed(host);
    }
}

/// Operation Contract 9: Orchestrates event drain and coalesced post-drain tick for a foreground wakeup.
pub fn reconcile_nav_wakeup<H: NavCoordinatorHost>(host: &mut H, now_secs: u64) {
    if !host.peek_coord(|c| c.is_foreground()) {
        return;
    }
    drain_nav_events(host);

    if host.peek_coord(|c| c.is_foreground() && c.should_tick(now_secs)) {
        let _ = host.write_coord(|c| c.tick(now_secs));
    }
}

fn render_all_apps(
    mut coordinator: Signal<SessionCoordinator>,
    mut pause_tick: Signal<Option<u32>>,
    apps: Vec<InstalledApp>,
) -> Element {
    rsx! {
        AllAppsView {
            apps: apps,
            on_launch_app: move |app| {
                if let Ok(LaunchOutcome::PendingPause) =
                    coordinator.write().request_app_launch(app, Instant::now())
                {
                    pause_tick.set(Some(5));
                }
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
                                if let Ok(LaunchOutcome::PendingPause) =
                                    coordinator.write().request_app_launch(app, Instant::now())
                                {
                                    pause_tick.set(Some(5));
                                }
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
                render_all_apps(coordinator, pause_tick, all_apps)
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
                    render_all_apps(coordinator, pause_tick, all_apps)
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
