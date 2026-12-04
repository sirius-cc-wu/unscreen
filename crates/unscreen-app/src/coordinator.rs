//! Application session coordinator wiring domain models, persistence, and platform services.

use std::sync::Arc;
use unscreen_core::{
    aggregate_daily_totals, sort_installed_apps, AppPolicy, CompletionAlarmMode, DailySummary,
    DurationPreset, FocusSession, InstalledApp, JsonStore, LauncherConfig, LauncherNavEvent,
    PlatformError, PlatformServices, SessionLog, SessionRestoreResult, SessionTickResult,
    StorageError,
};

/// Navigation routes for the minimalist launcher and focus views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewRoute {
    #[default]
    Home,
    AllApps,
    ManageApps,
    History,
}

/// Validated newtype guaranteeing applications are sorted case-insensitively by label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortedInstalledApps(Vec<InstalledApp>);

impl SortedInstalledApps {
    /// Returns the sorted applications as a slice.
    pub fn as_slice(&self) -> &[InstalledApp] {
        &self.0
    }
}

/// Partitioned installed apps visible to the launcher UI, preserving alphabetical order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VisibleApps {
    pub work_apps: Vec<InstalledApp>,
    pub occasional_apps: Vec<InstalledApp>,
    pub all_apps: Vec<InstalledApp>,
}

/// Errors encountered by the session coordinator.
#[derive(Debug, thiserror::Error)]
pub enum CoordinatorError {
    #[error("Storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("Platform error: {0}")]
    Platform(#[from] PlatformError),
    #[error("Session is already active")]
    AlreadyActive,
    #[error("Operation is blocked during an active focus session")]
    BlockedDuringFocus,
    #[error("Operation requires an active focus session")]
    NoActiveSession,
    #[error("Invalid package name")]
    InvalidPackageName,
}

/// Runtime coordinator managing focus session lifecycle, persistence, and platform services.
#[derive(Clone)]
pub struct SessionCoordinator {
    store: JsonStore,
    platform: Arc<dyn PlatformServices>,
    active_session: Option<FocusSession>,
    completed_session: Option<SessionLog>,
    installed_apps: Vec<InstalledApp>,
    launcher_config: LauncherConfig,
    current_route: ViewRoute,
    friction_dialog_open: bool,
    occasional_drawer_open: bool,
}

impl SessionCoordinator {
    /// Creates a new `SessionCoordinator` with injected storage and platform adapters.
    pub fn new(store: JsonStore, platform: Arc<dyn PlatformServices>) -> Self {
        let launcher_config = store.load_launcher_config().unwrap_or_default();
        Self {
            store,
            platform,
            active_session: None,
            completed_session: None,
            installed_apps: Vec::new(),
            launcher_config,
            current_route: ViewRoute::Home,
            friction_dialog_open: false,
            occasional_drawer_open: false,
        }
    }

    fn reset_navigation_state(&mut self) {
        self.current_route = ViewRoute::Home;
        self.friction_dialog_open = false;
        self.occasional_drawer_open = false;
    }

    /// Operation Contract 7: Starts a new focus session.
    ///
    /// Precondition: No active session is running.
    /// Invariant INV-05: Registers exact alarm first, rolling back if snapshot persistence fails.
    pub fn start_session(
        &mut self,
        preset: DurationPreset,
        now_millis: u64,
    ) -> Result<FocusSession, CoordinatorError> {
        if self.active_session.is_some() {
            return Err(CoordinatorError::AlreadyActive);
        }

        let session = FocusSession::start(preset, now_millis);

        // Schedule hardware/OS completion alarm first
        self.platform.schedule_completion_alarm(
            session.id,
            session.target_end_epoch_secs,
            CompletionAlarmMode::Gentle,
        )?;

        // Persist active snapshot; rollback alarm if persistence fails
        if let Err(e) = self.store.save_active(&session) {
            let _ = self.platform.cancel_completion_alarm();
            return Err(CoordinatorError::Storage(e));
        }

        // Cancel notification after validation, alarm scheduling, and snapshot commit succeed
        let _ = self.platform.cancel_notification();

        self.active_session = Some(session.clone());
        self.completed_session = None;
        self.reset_navigation_state();
        Ok(session)
    }

    /// Toggles the per-session wake-up alarm mode (`Gentle` vs `WakeUp`) with fail-closed rollback (`OC-W1`).
    pub fn set_wake_up_alarm(&mut self, enabled: bool) -> Result<(), CoordinatorError> {
        let Some(session) = self.active_session.as_ref() else {
            return Err(CoordinatorError::NoActiveSession);
        };
        if session.wake_up_alarm == enabled {
            return Ok(());
        }

        let prev_mode = session.alarm_mode();
        let new_mode = if enabled {
            CompletionAlarmMode::WakeUp
        } else {
            CompletionAlarmMode::Gentle
        };

        if let Err(err) = self.platform.schedule_completion_alarm(
            session.id,
            session.target_end_epoch_secs,
            new_mode,
        ) {
            let _ = self.platform.schedule_completion_alarm(
                session.id,
                session.target_end_epoch_secs,
                prev_mode,
            );
            return Err(CoordinatorError::Platform(err));
        }

        let mut updated = session.clone();
        updated.wake_up_alarm = enabled;

        if let Err(err) = self.store.save_active(&updated) {
            let _ = self.platform.schedule_completion_alarm(
                session.id,
                session.target_end_epoch_secs,
                prev_mode,
            );
            return Err(CoordinatorError::Storage(err));
        }

        self.active_session = Some(updated);
        if enabled {
            self.platform.ensure_full_screen_intent_permission();
        }
        Ok(())
    }

    /// Operation Contract 5: Evaluates a 1Hz periodic tick or foreground wake event.
    ///
    /// Stale Resume Rule: <= 2s past expiration triggers live audio/haptic cues;
    /// > 2s suppresses sensory cues (assumes background alarm already sounded).
    pub fn tick(
        &mut self,
        current_epoch_secs: u64,
    ) -> Result<Option<SessionTickResult>, CoordinatorError> {
        // B-02: Suspend state mutation while backgrounded to preserve active snapshot on disk.
        if !self.platform.is_foreground() {
            return Ok(None);
        }

        let mut session = match self.active_session.take() {
            Some(s) => s,
            None => return Ok(None),
        };

        let result = session.evaluate_tick(current_epoch_secs);

        match result {
            SessionTickResult::Running { remaining_secs: _ } => {
                self.active_session = Some(session);
                Ok(Some(result))
            }
            SessionTickResult::Completed(log) => {
                let _ = self.platform.cancel_completion_alarm();

                // Stale Resume Rule: <= 2s triggers sensory cues; > 2s suppresses them
                if current_epoch_secs <= log.ended_at_epoch_secs + 2 {
                    let trigger_gentle =
                        !session.wake_up_alarm || self.platform.start_wakeup_alarm(log.id).is_err();
                    if trigger_gentle {
                        let _ = self.platform.trigger_haptic();
                        let _ = self.platform.play_completion_sound();
                    }
                }

                self.store.append_log(&log)?;
                self.store.clear_active()?;
                self.active_session = None;
                self.completed_session = Some(log.clone());
                self.reset_navigation_state();
                Ok(Some(SessionTickResult::Completed(log)))
            }
        }
    }

    /// Operation Contract 9: Abandons the active session with monotonic elapsed calculation.
    pub fn abandon(
        &mut self,
        current_epoch_secs: u64,
    ) -> Result<Option<SessionLog>, CoordinatorError> {
        let session = match self.active_session.take() {
            Some(s) => s,
            None => return Ok(None),
        };

        let log = session.abandon(current_epoch_secs);
        let _ = self.platform.cancel_completion_alarm();
        let _ = self.platform.stop_wakeup_alarm();
        self.store.append_log(&log)?;
        self.store.clear_active()?;
        self.active_session = None;
        self.reset_navigation_state();
        Ok(Some(log))
    }

    /// Operation Contract 8: Reconciles active session state upon app launch or resume.
    pub fn restore_on_launch(
        &mut self,
        current_epoch_secs: u64,
    ) -> Result<SessionRestoreResult, CoordinatorError> {
        self.launcher_config = self.store.load_launcher_config().unwrap_or_default();

        let snapshot = match self.store.load_active()? {
            Some(s) => s,
            None => {
                // Preserve completed_session if operator is currently reviewing metrics
                return Ok(SessionRestoreResult::Idle);
            }
        };

        match snapshot.reconcile_or_resume(current_epoch_secs) {
            SessionRestoreResult::CompletedJustNow(log) => {
                let _ = self.platform.cancel_completion_alarm();
                self.store.append_log(&log)?;
                self.store.clear_active()?;
                self.active_session = None;
                self.completed_session = Some(log.clone());
                self.reset_navigation_state();
                Ok(SessionRestoreResult::CompletedJustNow(log))
            }
            SessionRestoreResult::Resumed(active_session) => {
                self.platform.schedule_completion_alarm(
                    active_session.id,
                    active_session.target_end_epoch_secs,
                    active_session.alarm_mode(),
                )?;
                self.active_session = Some(active_session.clone());
                self.reset_navigation_state();
                Ok(SessionRestoreResult::Resumed(active_session))
            }
            SessionRestoreResult::Idle => {
                self.active_session = None;
                Ok(SessionRestoreResult::Idle)
            }
        }
    }

    /// Queries whether the underlying platform is currently foregrounded.
    pub fn is_foreground(&self) -> bool {
        self.platform.is_foreground()
    }

    /// Queries the local timezone offset in seconds for the given epoch.
    pub fn local_timezone_offset_secs(&self, epoch_secs: u64) -> i32 {
        self.platform.local_timezone_offset_secs(epoch_secs)
    }

    /// Returns a reference to the active session, if any.
    pub fn active_session(&self) -> Option<&FocusSession> {
        self.active_session.as_ref()
    }

    /// Returns a reference to the recently completed session, if any.
    pub fn completed_session(&self) -> Option<&SessionLog> {
        self.completed_session.as_ref()
    }

    /// Reads all historical session logs.
    pub fn load_history(&self) -> Result<Vec<SessionLog>, CoordinatorError> {
        self.store
            .get_session_history()
            .map_err(CoordinatorError::from)
    }

    /// Aggregates historical logs into daily focus totals for the given timezone offset.
    pub fn load_daily_summaries(
        &self,
        local_timezone_offset_secs: i32,
    ) -> Result<Vec<DailySummary>, CoordinatorError> {
        let history = self.load_history()?;
        Ok(aggregate_daily_totals(&history, local_timezone_offset_secs))
    }

    /// Operation Contract 10: Clears the completed session reference upon user dismissal.
    pub fn dismiss_completion(&mut self) -> Result<(), CoordinatorError> {
        let _ = self.platform.cancel_notification();
        let _ = self.platform.stop_wakeup_alarm();
        self.completed_session = None;
        self.reset_navigation_state();
        Ok(())
    }

    /// Returns the active launcher view route.
    pub fn current_route(&self) -> ViewRoute {
        self.current_route
    }

    /// Returns the sorted list of installed launchable apps.
    pub fn installed_apps(&self) -> &[InstalledApp] {
        &self.installed_apps
    }

    /// Returns the configured policy for `package_name`.
    pub fn app_policy(&self, package_name: &str) -> AppPolicy {
        self.launcher_config.policy_for(package_name)
    }

    /// Returns a reference to the current launcher configuration.
    pub fn launcher_config(&self) -> &LauncherConfig {
        &self.launcher_config
    }

    /// Returns whether the gentle friction confirmation modal is currently open.
    pub fn friction_dialog_open(&self) -> bool {
        self.friction_dialog_open
    }

    /// Updates whether the gentle friction confirmation modal is open.
    pub fn set_friction_dialog_open(&mut self, open: bool) {
        self.friction_dialog_open = open;
    }

    /// Returns whether the collapsible Occasional apps drawer is currently expanded.
    pub fn occasional_drawer_open(&self) -> bool {
        self.occasional_drawer_open
    }

    /// Updates whether the collapsible Occasional apps drawer is expanded.
    pub fn set_occasional_drawer_open(&mut self, open: bool) {
        self.occasional_drawer_open = open;
    }

    /// Polls the next queued launcher navigation or lifecycle event from the platform.
    pub fn poll_nav_event(&self) -> Option<LauncherNavEvent> {
        self.platform.poll_nav_event()
    }

    /// Requeues an unhandled navigation/lifecycle event at the platform queue.
    pub fn requeue_nav_event(&self, event: LauncherNavEvent) {
        self.platform.requeue_nav_event(event);
    }

    /// Read-only pre-write predicate determining whether handling `event` will mutate state.
    pub fn should_apply_nav_event(&self, event: LauncherNavEvent) -> bool {
        match event {
            LauncherNavEvent::Home => {
                self.current_route != ViewRoute::Home
                    || self.friction_dialog_open
                    || self.occasional_drawer_open
            }
            LauncherNavEvent::Back => {
                self.friction_dialog_open
                    || self.completed_session.is_some()
                    || self.current_route != ViewRoute::Home
                    || self.occasional_drawer_open
            }
            LauncherNavEvent::Pause => self.occasional_drawer_open,
            LauncherNavEvent::Resume => false,
        }
    }

    /// Evaluates whether an automated 1Hz tick would mutate session state or complete.
    pub fn should_tick(&self, now_secs: u64) -> bool {
        if !self.is_foreground() {
            return false;
        }
        let Some(session) = &self.active_session else {
            return false;
        };
        let mut sim = session.clone();
        match sim.evaluate_tick(now_secs) {
            SessionTickResult::Completed(_) => true,
            SessionTickResult::Running { remaining_secs } => {
                remaining_secs != session.last_known_remaining_secs
            }
        }
    }

    /// Navigates to `route`, rejecting `ManageApps` during focus and `AllApps` while idle.
    pub fn navigate_to(&mut self, route: ViewRoute) -> Result<(), CoordinatorError> {
        if route == ViewRoute::ManageApps && self.active_session.is_some() {
            return Err(CoordinatorError::BlockedDuringFocus);
        }
        if route == ViewRoute::AllApps && self.active_session.is_none() {
            return Err(CoordinatorError::NoActiveSession);
        }
        if route != ViewRoute::Home {
            self.occasional_drawer_open = false;
        }
        self.current_route = route;
        Ok(())
    }

    /// OC-L1: Queries installed apps from the platform and returns them sorted by label without mutating state.
    pub fn query_sorted_installed_apps(&self) -> Result<SortedInstalledApps, CoordinatorError> {
        let raw_apps = self.platform.list_installed_apps()?;
        Ok(SortedInstalledApps(sort_installed_apps(raw_apps)))
    }

    /// OC-L1: Applies a pre-sorted list of installed apps directly to the coordinator state.
    pub fn apply_sorted_installed_apps(&mut self, sorted_apps: SortedInstalledApps) {
        self.installed_apps = sorted_apps.0;
    }

    /// OC-L2: Returns installed apps partitioned into `work_apps`, `occasional_apps`, and `all_apps`,
    /// returning empty lists while idle and filtering out `Distracting` apps during focus.
    pub fn visible_apps(&self) -> VisibleApps {
        if self.active_session.is_none() {
            return VisibleApps::default();
        }

        let mut visible = VisibleApps::default();

        for app in &self.installed_apps {
            let policy = self.launcher_config.policy_for(&app.package_name);
            if policy == AppPolicy::Distracting {
                continue;
            }
            match policy {
                AppPolicy::Work => visible.work_apps.push(app.clone()),
                AppPolicy::Occasional => visible.occasional_apps.push(app.clone()),
                AppPolicy::Normal | AppPolicy::Distracting => {}
            }
            visible.all_apps.push(app.clone());
        }

        visible
    }

    /// OC-L3: Updates and atomically persists the policy for `package_name`.
    pub fn set_app_policy(
        &mut self,
        package_name: &str,
        policy: AppPolicy,
    ) -> Result<(), CoordinatorError> {
        if package_name.trim().is_empty() {
            return Err(CoordinatorError::InvalidPackageName);
        }
        if self.active_session.is_some() {
            return Err(CoordinatorError::BlockedDuringFocus);
        }

        let mut updated = self.launcher_config.clone();
        updated.set_policy(package_name, policy);
        self.store.save_launcher_config(&updated)?;
        self.launcher_config = updated;
        Ok(())
    }

    /// OC-L4: Requests launching `app`, enforcing active-session gating and `Distracting` block.
    pub fn request_app_launch(&mut self, app: InstalledApp) -> Result<(), CoordinatorError> {
        if self.active_session.is_none() {
            return Err(CoordinatorError::NoActiveSession);
        }
        if self.launcher_config.policy_for(&app.package_name) == AppPolicy::Distracting {
            return Err(CoordinatorError::BlockedDuringFocus);
        }

        self.platform
            .launch_app(&app.package_name, &app.activity_name)?;
        self.current_route = ViewRoute::Home;
        self.occasional_drawer_open = false;
        Ok(())
    }

    /// OC-L6: Handles Android Home press by cancelling transient state and returning to `Home`.
    pub fn on_home_pressed(&mut self) {
        self.reset_navigation_state();
    }

    /// OC-L7: Handles Android Back press across modals, completion screen, and sub-views.
    pub fn on_back_pressed(&mut self) {
        if self.friction_dialog_open {
            self.friction_dialog_open = false;
            return;
        }
        if self.completed_session.is_some() {
            let _ = self.dismiss_completion();
            return;
        }
        match self.current_route {
            ViewRoute::AllApps | ViewRoute::ManageApps | ViewRoute::History => {
                self.current_route = ViewRoute::Home;
            }
            ViewRoute::Home => {
                self.occasional_drawer_open = false;
            }
        }
    }

    /// OC-L8: Handles activity `onPause` by collapsing the Occasional apps drawer.
    pub fn on_pause_lifecycle(&mut self) {
        self.occasional_drawer_open = false;
    }
}

/// Abstraction for accessing session coordinator state in navigation lifecycle loops.
pub trait NavCoordinatorHost {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R;
    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R;
}

pub(crate) fn log_unexpected_coordinator_error(context: &str, err: &CoordinatorError) {
    if matches!(
        err,
        CoordinatorError::Platform(_) | CoordinatorError::Storage(_)
    ) {
        eprintln!("{context}: {err}");
    }
}

/// Queries installed apps if foregrounded and updates coordinator state only if the sorted list changed.
pub fn refresh_installed_apps_if_changed<H: NavCoordinatorHost>(host: &mut H) {
    if !host.peek_coord(|c| c.is_foreground()) {
        return;
    }
    let new_apps = match host.peek_coord(|c| c.query_sorted_installed_apps()) {
        Ok(apps) => apps,
        Err(err) => {
            log_unexpected_coordinator_error("query_sorted_installed_apps failed", &err);
            return;
        }
    };
    let should_apply =
        host.peek_coord(|c| c.is_foreground() && new_apps.as_slice() != c.installed_apps());
    if should_apply {
        host.write_coord(|c| c.apply_sorted_installed_apps(new_apps));
    }
}

/// Dispatches an individual navigation event if pre-write predicate passes and host is foregrounded.
fn handle_nav_event<H: NavCoordinatorHost>(host: &mut H, event: LauncherNavEvent) {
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

/// Drains queued navigation events, returning whether any `Resume` event was observed, and breaking on backgrounding.
fn drain_nav_events<H: NavCoordinatorHost>(host: &mut H) -> bool {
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
    saw_resume
}

/// Operation Contract 9: Orchestrates event drain, coalesced post-drain tick, and resume app refresh for a foreground wakeup.
pub fn reconcile_nav_wakeup<H: NavCoordinatorHost>(host: &mut H, now_secs: u64) {
    if !host.peek_coord(|c| c.is_foreground()) {
        return;
    }
    let saw_resume = drain_nav_events(host);

    if host.peek_coord(|c| c.is_foreground() && c.should_tick(now_secs)) {
        if let Err(err) = host.write_coord(|c| c.tick(now_secs)) {
            log_unexpected_coordinator_error("tick failed", &err);
        }
    }

    if saw_resume {
        refresh_installed_apps_if_changed(host);
    }
}
