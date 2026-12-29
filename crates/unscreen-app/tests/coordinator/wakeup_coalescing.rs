use crate::harness::{sample_app, CoordinatorTestHarness};
use std::cell::Cell;
use std::rc::Rc;
use unscreen_app::coordinator::{SessionCoordinator, ViewRoute};
use unscreen_app::NavCoordinatorHost;
use unscreen_core::LauncherNavEvent;

type PeekCoordHook = Box<dyn Fn(usize, &SessionCoordinator)>;

struct ObservableHost {
    coord: SessionCoordinator,
    write_count: usize,
    peek_count: Cell<usize>,
    on_peek: Option<Box<dyn Fn(usize)>>,
    on_peek_coord: Option<PeekCoordHook>,
}

impl ObservableHost {
    fn new(coord: SessionCoordinator) -> Self {
        Self {
            coord,
            write_count: 0,
            peek_count: Cell::new(0),
            on_peek: None,
            on_peek_coord: None,
        }
    }

    fn with_peek_hook(mut self, hook: impl Fn(usize) + 'static) -> Self {
        self.on_peek = Some(Box::new(hook));
        self
    }

    fn with_peek_coord_hook(mut self, hook: impl Fn(usize, &SessionCoordinator) + 'static) -> Self {
        self.on_peek_coord = Some(Box::new(hook));
        self
    }
}

impl NavCoordinatorHost for ObservableHost {
    fn peek_coord<R>(&self, f: impl FnOnce(&SessionCoordinator) -> R) -> R {
        let count = self.peek_count.get() + 1;
        self.peek_count.set(count);
        if let Some(hook) = &self.on_peek {
            hook(count);
        }
        if let Some(hook) = &self.on_peek_coord {
            hook(count, &self.coord);
        }
        f(&self.coord)
    }

    fn write_coord<R>(&mut self, f: impl FnOnce(&mut SessionCoordinator) -> R) -> R {
        self.write_count += 1;
        f(&mut self.coord)
    }
}

/// OC-L9: Multiple coalesced Resume events trigger zero writes when unchanged
/// and exactly one write when the installed app list changes.
#[test]
fn coalesced_resume_refresh_writes_at_most_once() {
    let mut h = CoordinatorTestHarness::new();
    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let camera = sample_app("com.example.camera", "Main", "Camera");
    h.seed_apps(vec![alpha.clone(), camera.clone()]);

    let mut host = ObservableHost::new(h.coord);

    h.platform.push_nav_event(LauncherNavEvent::Resume);
    h.platform.push_nav_event(LauncherNavEvent::Resume);
    h.platform.push_nav_event(LauncherNavEvent::Resume);

    unscreen_app::reconcile_nav_wakeup(&mut host, 1000);
    assert_eq!(
        host.write_count, 0,
        "No writes should occur when app list did not change"
    );

    let youtube = sample_app("com.youtube", "Main", "YouTube");
    h.platform.set_installed_apps(vec![alpha, camera, youtube]);
    h.platform.push_nav_event(LauncherNavEvent::Resume);
    h.platform.push_nav_event(LauncherNavEvent::Resume);

    host.write_count = 0;
    unscreen_app::reconcile_nav_wakeup(&mut host, 1000);
    assert_eq!(
        host.write_count, 1,
        "Exactly 1 write should occur across multiple Resume events"
    );
    assert_eq!(host.coord.installed_apps().len(), 3);
}

/// OC-L9: Backgrounding mid-drain requeues the pending Home event, skips the
/// subsequent app refresh despite seeing Resume, and performs zero writes.
/// Peek 7 corresponds to the foreground check inside `handle_nav_event(Home)`.
#[test]
fn mid_drain_backgrounding_requeues_and_skips_writes() {
    let mut h = CoordinatorTestHarness::new();

    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    h.seed_apps(vec![alpha.clone()]);
    h.coord
        .navigate_to(ViewRoute::History)
        .expect("nav history");

    h.platform.set_installed_apps(vec![alpha.clone(), youtube]);

    let hook_platform = h.platform.clone();
    let mut host = ObservableHost::new(h.coord).with_peek_hook(move |peek_idx| {
        if peek_idx == 7 {
            hook_platform.set_foreground(false);
        }
    });

    h.platform.push_nav_event(LauncherNavEvent::Resume);
    h.platform.push_nav_event(LauncherNavEvent::Home);

    unscreen_app::reconcile_nav_wakeup(&mut host, 1000);

    assert_eq!(
        host.write_count, 0,
        "Zero writes should occur after mid-drain backgrounding"
    );
    assert_eq!(
        host.coord.current_route(),
        ViewRoute::History,
        "Route must remain History when Home is requeued on backgrounding"
    );
    assert_eq!(
        host.coord.installed_apps(),
        &[alpha],
        "refresh_installed_apps_if_changed must not write despite saw_resume == true"
    );
    assert_eq!(host.peek_count.get(), 11);

    h.platform.set_foreground(true);
    assert_eq!(host.coord.poll_nav_event(), Some(LauncherNavEvent::Home));
    assert_eq!(host.coord.poll_nav_event(), None);
}

/// OC-L9: Backgrounding after `query_sorted_installed_apps` returns performs zero writes.
/// Peek 3 corresponds to the post-query foreground guard inside `refresh_installed_apps_if_changed`.
#[test]
fn mid_refresh_backgrounding_after_query_performs_zero_writes() {
    let mut h = CoordinatorTestHarness::new();

    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    h.seed_apps(vec![alpha.clone()]);

    h.platform.set_installed_apps(vec![alpha.clone(), youtube]);

    let hook_platform = h.platform.clone();
    let mut host = ObservableHost::new(h.coord).with_peek_hook(move |peek_idx| {
        if peek_idx == 3 {
            hook_platform.set_foreground(false);
        }
    });

    unscreen_app::refresh_installed_apps_if_changed(&mut host);

    assert_eq!(
        host.write_count, 0,
        "Zero writes should occur when backgrounded after query_sorted_installed_apps"
    );
    assert_eq!(host.coord.installed_apps(), &[alpha]);
    assert_eq!(host.peek_count.get(), 3);
}

/// OC-L9: A coalesced `[Resume, Back]` batch arriving at session completion drains Back
/// before the post-drain tick completes the session, preserving the completion screen.
#[test]
fn resume_back_tick_coalescing_preserves_completion_view() {
    let mut h = CoordinatorTestHarness::new();
    let session = h.start_any_session(1_000_000);

    let mut host = ObservableHost::new(h.coord);

    h.platform.push_nav_event(LauncherNavEvent::Resume);
    h.platform.push_nav_event(LauncherNavEvent::Back);

    unscreen_app::reconcile_nav_wakeup(&mut host, session.target_end_epoch_secs);

    assert!(
        host.coord.completed_session().is_some(),
        "CompletionView must be preserved"
    );
    assert_eq!(host.coord.current_route(), ViewRoute::Home);
}

/// OC-L9: `reconcile_nav_wakeup` executes the post-drain tick before refreshing apps on Resume.
/// Peek 7 corresponds to the entry guard of `refresh_installed_apps_if_changed`.
#[test]
fn reconcile_nav_wakeup_ticks_before_resume_app_refresh() {
    let mut h = CoordinatorTestHarness::new();

    let alpha = sample_app("com.example.alpha", "Main", "alpha");
    let youtube = sample_app("com.youtube", "Main", "YouTube");
    h.seed_apps(vec![alpha.clone()]);

    let session = h.start_any_session(1_000_000);
    let tick_at = session.started_at_epoch_secs + 5;
    let expected_remaining = session.last_known_remaining_secs - 5;

    assert!(h.coord.should_tick(tick_at));

    h.platform.set_installed_apps(vec![alpha, youtube]);
    h.platform.push_nav_event(LauncherNavEvent::Resume);

    let remaining_at_refresh_entry = Rc::new(Cell::new(None));
    let remaining_clone = remaining_at_refresh_entry.clone();
    let mut host = ObservableHost::new(h.coord).with_peek_coord_hook(move |peek_idx, c| {
        if peek_idx == 7 {
            remaining_clone.set(c.active_session().map(|s| s.last_known_remaining_secs));
        }
    });

    unscreen_app::reconcile_nav_wakeup(&mut host, tick_at);

    assert_eq!(
        remaining_at_refresh_entry.get(),
        Some(expected_remaining),
        "tick must run before refresh_installed_apps_if_changed peeks"
    );
    assert_eq!(host.write_count, 2);
    assert_eq!(host.coord.installed_apps().len(), 2);
    assert_eq!(
        host.coord
            .active_session()
            .expect("active session")
            .last_known_remaining_secs,
        expected_remaining
    );
}
