//! Application session coordinator wiring domain models, persistence, and platform services.

use std::sync::Arc;
use unscreen_core::{
    aggregate_daily_totals, sort_installed_apps, AppPolicy, CompletionAlarmMode, DailySummary,
    DurationPreset, FocusSession, InstalledApp, JsonStore, LauncherConfig, LauncherNavEvent,
    PlatformError, PlatformServices, SessionLog, SessionRestoreResult, SessionTickResult,
    StorageError, UnlockResolution, UnlockWait,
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

/// Mutually exclusive modal overlay managed by `SessionCoordinator`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveOverlay {
    FrictionDialog,
    UnlockWait(UnlockWait),
    PolicyPicker(InstalledApp),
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
    #[error("Unlock wait is required before changing a Distracting app policy")]
    UnlockWaitRequired,
    #[error("Unlock wait is not allowed for the requested app or state")]
    UnlockWaitNotAllowed,
    #[error("Unlock wait is not active or has not finished counting down")]
    UnlockWaitNotReady,
    #[error("Policy picker is not allowed for the requested app or state")]
    PolicyPickerNotAllowed,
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
    occasional_drawer_open: bool,
    active_overlay: Option<ActiveOverlay>,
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
            occasional_drawer_open: false,
            active_overlay: None,
        }
    }

    fn clear_manage_apps_overlay(&mut self) {
        if matches!(
            self.active_overlay,
            Some(ActiveOverlay::UnlockWait(_) | ActiveOverlay::PolicyPicker(_))
        ) {
            self.active_overlay = None;
        }
    }

    fn has_manage_apps_overlay(&self) -> bool {
        matches!(
            self.active_overlay,
            Some(ActiveOverlay::UnlockWait(_) | ActiveOverlay::PolicyPicker(_))
        )
    }

    fn reset_navigation_state(&mut self) {
        self.current_route = ViewRoute::Home;
        self.occasional_drawer_open = false;
        self.active_overlay = None;
    }

    fn relock_temporary_unlocks_if_any(&mut self) -> Result<(), CoordinatorError> {
        if !self.launcher_config.has_temporary_unlocks() {
            return Ok(());
        }
        let mut updated = self.launcher_config.clone();
        updated.clear_temporary_unlocks();
        self.store.save_launcher_config(&updated)?;
        self.launcher_config = updated;
        Ok(())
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
    /// Stale Resume Rule: <= 2s past expiration triggers live haptic or wake-up cues;
    /// > 2s suppresses sensory cues (assumes background alarm already fired).
    pub fn tick(
        &mut self,
        current_epoch_secs: u64,
    ) -> Result<Option<SessionTickResult>, CoordinatorError> {
        if !self.platform.is_foreground() {
            return Ok(None);
        }

        let Some(session) = self.active_session.as_ref() else {
            if let Some(ActiveOverlay::UnlockWait(wait)) = self.active_overlay.as_mut() {
                let _ = wait.evaluate_tick(current_epoch_secs);
            }
            return Ok(None);
        };

        let mut next_session = session.clone();
        let result = next_session.evaluate_tick(current_epoch_secs);

        match result {
            SessionTickResult::Running { remaining_secs: _ } => {
                self.active_session = Some(next_session);
                Ok(Some(result))
            }
            SessionTickResult::Completed(log) => {
                self.relock_temporary_unlocks_if_any()?;
                let _ = self.platform.cancel_completion_alarm();

                if current_epoch_secs <= log.ended_at_epoch_secs + 2 {
                    let trigger_gentle = !next_session.wake_up_alarm
                        || self.platform.start_wakeup_alarm(log.id).is_err();
                    if trigger_gentle {
                        let _ = self.platform.trigger_haptic();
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
        let Some(session) = self.active_session.as_ref() else {
            return Ok(None);
        };

        let log = session.clone().abandon(current_epoch_secs);
        self.relock_temporary_unlocks_if_any()?;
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
                self.active_overlay = None;
                return Ok(SessionRestoreResult::Idle);
            }
        };

        match snapshot.reconcile_or_resume(current_epoch_secs) {
            SessionRestoreResult::CompletedJustNow(log) => {
                self.relock_temporary_unlocks_if_any()?;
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
                self.active_overlay = None;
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

    /// Returns whether `package_name` currently holds an active single-session temporary unlock.
    pub fn is_temporarily_unlocked(&self, package_name: &str) -> bool {
        self.launcher_config.is_temporarily_unlocked(package_name)
    }

    /// Returns the currently active mutually exclusive overlay, if any.
    pub fn active_overlay(&self) -> Option<&ActiveOverlay> {
        self.active_overlay.as_ref()
    }

    /// Returns a reference to the active foreground unlock wait modal state, if any.
    pub fn active_unlock_wait(&self) -> Option<&UnlockWait> {
        match self.active_overlay.as_ref() {
            Some(ActiveOverlay::UnlockWait(wait)) => Some(wait),
            _ => None,
        }
    }

    /// Returns a reference to the app whose policy picker modal is open, if any.
    pub fn active_policy_picker(&self) -> Option<&InstalledApp> {
        match self.active_overlay.as_ref() {
            Some(ActiveOverlay::PolicyPicker(app)) => Some(app),
            _ => None,
        }
    }

    /// Returns a reference to the current launcher configuration.
    pub fn launcher_config(&self) -> &LauncherConfig {
        &self.launcher_config
    }

    /// Returns whether the gentle friction confirmation modal is currently open.
    pub fn friction_dialog_open(&self) -> bool {
        matches!(self.active_overlay, Some(ActiveOverlay::FrictionDialog))
    }

    /// Opens `FrictionDialog` only while a focus session is active and no other overlay is open;
    /// closes it only when `FrictionDialog` is currently active.
    pub fn set_friction_dialog_open(&mut self, open: bool) {
        if open {
            if self.active_session.is_some()
                && (self.active_overlay.is_none()
                    || matches!(self.active_overlay, Some(ActiveOverlay::FrictionDialog)))
            {
                self.active_overlay = Some(ActiveOverlay::FrictionDialog);
            }
        } else if matches!(self.active_overlay, Some(ActiveOverlay::FrictionDialog)) {
            self.active_overlay = None;
        }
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
                    || self.occasional_drawer_open
                    || self.active_overlay.is_some()
            }
            LauncherNavEvent::Back => {
                self.active_overlay.is_some()
                    || self.completed_session.is_some()
                    || self.current_route != ViewRoute::Home
                    || self.occasional_drawer_open
            }
            LauncherNavEvent::Pause => {
                self.occasional_drawer_open || self.has_manage_apps_overlay()
            }
            LauncherNavEvent::Resume => self.has_manage_apps_overlay(),
        }
    }

    /// Evaluates whether an automated tick would mutate active session or unlock wait state.
    pub fn should_tick(&self, now_secs: u64) -> bool {
        if !self.is_foreground() {
            return false;
        }
        if let Some(session) = &self.active_session {
            let mut sim = session.clone();
            return match sim.evaluate_tick(now_secs) {
                SessionTickResult::Completed(_) => true,
                SessionTickResult::Running { remaining_secs } => {
                    remaining_secs != session.last_known_remaining_secs
                }
            };
        }
        if let Some(ActiveOverlay::UnlockWait(wait)) = &self.active_overlay {
            let mut sim = wait.clone();
            return sim.evaluate_tick(now_secs) != wait.last_known_remaining_secs;
        }
        false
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
        if route != ViewRoute::ManageApps {
            self.clear_manage_apps_overlay();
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
    /// returning empty lists while idle and exposing `Distracting` apps in `all_apps` only when temporarily unlocked.
    pub fn visible_apps(&self) -> VisibleApps {
        if self.active_session.is_none() {
            return VisibleApps::default();
        }

        let mut visible = VisibleApps::default();

        for app in &self.installed_apps {
            let policy = self.launcher_config.policy_for(&app.package_name);
            match policy {
                AppPolicy::Work => {
                    visible.work_apps.push(app.clone());
                    visible.all_apps.push(app.clone());
                }
                AppPolicy::Occasional => {
                    visible.occasional_apps.push(app.clone());
                    visible.all_apps.push(app.clone());
                }
                AppPolicy::Normal => {
                    visible.all_apps.push(app.clone());
                }
                AppPolicy::Distracting => {
                    if self
                        .launcher_config
                        .is_temporarily_unlocked(&app.package_name)
                    {
                        visible.all_apps.push(app.clone());
                    }
                }
            }
        }

        visible
    }

    /// OC-L3: Updates and atomically persists the policy for `package_name`, blocking direct exits from `Distracting`.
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
        let current = self.launcher_config.policy_for(package_name);
        if current == AppPolicy::Distracting && policy != AppPolicy::Distracting {
            return Err(CoordinatorError::UnlockWaitRequired);
        }
        if current == policy {
            return Ok(());
        }

        let mut updated = self.launcher_config.clone();
        updated.set_policy(package_name, policy);
        self.store.save_launcher_config(&updated)?;
        self.launcher_config = updated;
        Ok(())
    }

    /// OC-L4: Requests launching `app`, enforcing active-session gating and locked `Distracting` block.
    pub fn request_app_launch(&mut self, app: InstalledApp) -> Result<(), CoordinatorError> {
        if self.active_session.is_none() {
            return Err(CoordinatorError::NoActiveSession);
        }
        if self.launcher_config.policy_for(&app.package_name) == AppPolicy::Distracting
            && !self
                .launcher_config
                .is_temporarily_unlocked(&app.package_name)
        {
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

    /// OC-L7: Handles Android Back press across any active overlay, completion screen, and sub-views.
    pub fn on_back_pressed(&mut self) {
        if self.active_overlay.take().is_some() {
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

    /// OC-L8: Handles activity `onPause` by collapsing the Occasional drawer and clearing ManageApps overlays.
    pub fn on_pause_lifecycle(&mut self) {
        self.occasional_drawer_open = false;
        self.clear_manage_apps_overlay();
    }

    /// OC-L10: Opens the direct policy picker modal for a non-`Distracting` app while idle.
    pub fn open_policy_picker(&mut self, app: InstalledApp) -> Result<(), CoordinatorError> {
        if app.package_name.trim().is_empty() {
            return Err(CoordinatorError::InvalidPackageName);
        }
        if self.active_session.is_some() {
            return Err(CoordinatorError::BlockedDuringFocus);
        }
        if self.active_overlay.is_some()
            || self.launcher_config.policy_for(&app.package_name) == AppPolicy::Distracting
        {
            return Err(CoordinatorError::PolicyPickerNotAllowed);
        }
        self.active_overlay = Some(ActiveOverlay::PolicyPicker(app));
        Ok(())
    }

    /// OC-L10: Dismisses the policy picker modal without modifying policy state.
    pub fn dismiss_policy_picker(&mut self) {
        if matches!(self.active_overlay, Some(ActiveOverlay::PolicyPicker(_))) {
            self.active_overlay = None;
        }
    }

    /// OC-L10: Persists the chosen policy for the active policy picker app and dismisses on success.
    pub fn select_policy_from_picker(&mut self, policy: AppPolicy) -> Result<(), CoordinatorError> {
        if self.active_session.is_some() {
            return Err(CoordinatorError::BlockedDuringFocus);
        }
        let pkg = match self.active_overlay.as_ref() {
            Some(ActiveOverlay::PolicyPicker(app)) => app.package_name.clone(),
            _ => return Err(CoordinatorError::PolicyPickerNotAllowed),
        };
        self.set_app_policy(&pkg, policy)?;
        self.active_overlay = None;
        Ok(())
    }

    /// OC-L10: Opens the 60-second foreground-only unlock wait modal for a locked `Distracting` app while idle.
    pub fn begin_unlock_wait(
        &mut self,
        app: InstalledApp,
        now_secs: u64,
    ) -> Result<(), CoordinatorError> {
        if app.package_name.trim().is_empty() {
            return Err(CoordinatorError::InvalidPackageName);
        }
        if self.active_session.is_some() {
            return Err(CoordinatorError::BlockedDuringFocus);
        }
        let policy = self.launcher_config.policy_for(&app.package_name);
        if self.active_overlay.is_some()
            || policy != AppPolicy::Distracting
            || self
                .launcher_config
                .is_temporarily_unlocked(&app.package_name)
        {
            return Err(CoordinatorError::UnlockWaitNotAllowed);
        }
        self.active_overlay = Some(ActiveOverlay::UnlockWait(UnlockWait::start(app, now_secs)));
        Ok(())
    }

    /// OC-L10: Dismisses any active unlock wait modal and discards its elapsed countdown progress.
    pub fn cancel_unlock_wait(&mut self) {
        if matches!(self.active_overlay, Some(ActiveOverlay::UnlockWait(_))) {
            self.active_overlay = None;
        }
    }

    /// OC-L10: Commits the selected resolution once the active unlock wait satisfies its staged threshold.
    pub fn confirm_unlock_wait(
        &mut self,
        resolution: UnlockResolution,
    ) -> Result<(), CoordinatorError> {
        if self.active_session.is_some() {
            return Err(CoordinatorError::BlockedDuringFocus);
        }
        let Some(ActiveOverlay::UnlockWait(wait)) = self.active_overlay.as_ref() else {
            return Err(CoordinatorError::UnlockWaitNotReady);
        };
        if !wait.is_ready_for(resolution) {
            return Err(CoordinatorError::UnlockWaitNotReady);
        }

        let pkg = wait.app.package_name.clone();
        let mut updated = self.launcher_config.clone();
        match resolution {
            UnlockResolution::TemporaryOneSession => {
                updated.grant_temporary_unlock(&pkg);
            }
            UnlockResolution::PermanentNormal => {
                updated.set_policy(&pkg, AppPolicy::Normal);
            }
        }
        self.store.save_launcher_config(&updated)?;
        self.launcher_config = updated;
        self.active_overlay = None;
        Ok(())
    }

    /// OC-L11: Immediately revokes an active temporary unlock for `package_name` while idle.
    pub fn revoke_temporary_unlock(&mut self, package_name: &str) -> Result<(), CoordinatorError> {
        if package_name.trim().is_empty() {
            return Err(CoordinatorError::InvalidPackageName);
        }
        if self.active_session.is_some() {
            return Err(CoordinatorError::BlockedDuringFocus);
        }
        if !self.launcher_config.is_temporarily_unlocked(package_name) {
            return Ok(());
        }

        let mut updated = self.launcher_config.clone();
        updated.revoke_temporary_unlock(package_name);
        self.store.save_launcher_config(&updated)?;
        self.launcher_config = updated;
        Ok(())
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
        LauncherNavEvent::Resume => c.clear_manage_apps_overlay(),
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
