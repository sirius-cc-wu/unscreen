use std::{
    collections::VecDeque,
    sync::{Arc, RwLock},
    task::Waker,
    time::{Duration, Instant},
};

use dioxus_interpreter_js::MutationState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditsFlushStatus {
    Ready { recovered_stall: bool },
    Pending { needs_kick: bool },
}

pub(crate) enum EditResponder {
    Wry(wry::RequestAsyncResponder),
    #[cfg(test)]
    Test(Box<dyn FnOnce(wry::http::Response<Vec<u8>>) + Send>),
}

impl EditResponder {
    fn respond(self, response: wry::http::Response<Vec<u8>>) {
        match self {
            Self::Wry(responder) => responder.respond(response),
            #[cfg(test)]
            Self::Test(callback) => callback(response),
        }
    }
}

fn respond_noop(responder: EditResponder) {
    responder.respond(wry::http::Response::new(Vec::new()));
}

/// This handles communication between the requests that the webview makes and the interpreter. The interpreter constantly makes long running requests to the webview to get any edits that should be made to the DOM almost like server side events.
/// It will hold onto the requests until the interpreter is ready to handle them and hold onto any pending edits until a new request is made.
#[derive(Default, Clone)]
pub(crate) struct WryQueue {
    inner: Arc<RwLock<WryQueueInner>>,
}

#[derive(Default)]
pub(crate) struct WryQueueInner {
    edit_queue: VecDeque<Vec<u8>>,
    edit_responder: Option<EditResponder>,
    // Stores any futures waiting for edits to be applied to the webview
    // NOTE: We don't use a Notify here because we need polling the notify to be cancel safe
    waiting_for_edits_flushed: Vec<Waker>,
    // If this webview is currently waiting for an edit to be flushed. We don't run the virtual dom while this is true to avoid running effects before the dom has been updated
    edits_in_progress: bool,
    suspended: bool,
    edits_sent_at: Option<Instant>,
    mutation_state: MutationState,
}

impl Drop for WryQueueInner {
    fn drop(&mut self) {
        if let Some(responder) = self.edit_responder.take() {
            respond_noop(responder);
        }
    }
}

impl WryQueue {
    pub fn handle_request(&self, responder: wry::RequestAsyncResponder) {
        self.handle_request_inner(EditResponder::Wry(responder));
    }

    fn handle_request_inner(&self, responder: EditResponder) {
        let mut myself = self.inner.write().unwrap();
        if let Some(prev) = myself.edit_responder.take() {
            respond_noop(prev);
        }
        if myself.suspended {
            respond_noop(responder);
            return;
        }
        if let Some(bytes) = myself.edit_queue.pop_back() {
            myself.edits_sent_at = Some(Instant::now());
            responder.respond(wry::http::Response::new(bytes));
        } else {
            // There are now no edits that need to be applied to the webview
            for waker in myself.waiting_for_edits_flushed.drain(..) {
                waker.wake();
            }
            myself.edits_in_progress = false;
            myself.edits_sent_at = None;
            myself.edit_responder = Some(responder);
        }
    }

    pub fn with_mutation_state_mut<O: 'static>(
        &self,
        f: impl FnOnce(&mut MutationState) -> O,
    ) -> O {
        let mut inner = self.inner.write().unwrap();
        f(&mut inner.mutation_state)
    }

    /// Send a list of mutations to the webview
    pub(crate) fn send_edits(&self) {
        let mut myself = self.inner.write().unwrap();
        let serialized_edits = myself.mutation_state.export_memory();
        // There are pending edits that need to be applied to the webview before we run futures
        myself.edits_in_progress = true;
        myself.edits_sent_at = (!myself.suspended).then(Instant::now);
        if myself.suspended {
            if let Some(prev) = myself.edit_responder.take() {
                respond_noop(prev);
            }
            myself.edit_queue.push_front(serialized_edits);
        } else if let Some(responder) = myself.edit_responder.take() {
            responder.respond(wry::http::Response::new(serialized_edits));
        } else {
            myself.edit_queue.push_front(serialized_edits);
        }
    }

    pub(crate) fn is_suspended(&self) -> bool {
        self.inner.read().unwrap().suspended
    }

    pub(crate) fn handle_suspended(&self) {
        let mut myself = self.inner.write().unwrap();
        myself.suspended = true;
        myself.edits_sent_at = None;
        if let Some(responder) = myself.edit_responder.take() {
            respond_noop(responder);
        }
    }

    pub(crate) fn handle_resumed(&self) -> bool {
        let mut myself = self.inner.write().unwrap();
        let was_suspended = myself.suspended;
        let stalled = myself
            .edits_sent_at
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(2));
        myself.suspended = false;
        if was_suspended || stalled {
            if let Some(responder) = myself.edit_responder.take() {
                respond_noop(responder);
            }
            if myself.edit_queue.is_empty() {
                for waker in myself.waiting_for_edits_flushed.drain(..) {
                    waker.wake();
                }
                myself.edits_in_progress = false;
                myself.edits_sent_at = None;
            } else {
                myself.edits_in_progress = true;
                myself.edits_sent_at = Some(Instant::now());
            }
        }
        was_suspended || stalled
    }

    /// Wait until all pending edits have been rendered in the webview
    pub(crate) fn poll_edits_flushed(&self, cx: &mut std::task::Context<'_>) -> EditsFlushStatus {
        let mut myself = self.inner.write().unwrap();
        if !myself.edits_in_progress {
            return EditsFlushStatus::Ready {
                recovered_stall: false,
            };
        }

        if !myself.suspended
            && myself
                .edits_sent_at
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
        {
            if let Some(responder) = myself.edit_responder.take() {
                respond_noop(responder);
            }
            if myself.edit_queue.is_empty() {
                for waker in myself.waiting_for_edits_flushed.drain(..) {
                    waker.wake();
                }
                myself.edits_in_progress = false;
                myself.edits_sent_at = None;
                return EditsFlushStatus::Ready {
                    recovered_stall: true,
                };
            } else {
                myself.edits_in_progress = true;
                myself.edits_sent_at = Some(Instant::now());
                myself.waiting_for_edits_flushed.push(cx.waker().clone());
                return EditsFlushStatus::Pending { needs_kick: true };
            }
        }

        myself.waiting_for_edits_flushed.push(cx.waker().clone());
        EditsFlushStatus::Pending { needs_kick: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    };
    use std::task::{Context, RawWaker, RawWakerVTable, Waker};

    fn noop_waker() -> Waker {
        fn clone(_: *const ()) -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        fn wake(_: *const ()) {}
        fn wake_by_ref(_: *const ()) {}
        fn drop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);
        unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
    }

    fn test_responder(
        log: Arc<Mutex<Vec<Vec<u8>>>>,
    ) -> EditResponder {
        EditResponder::Test(Box::new(move |resp| {
            log.lock().unwrap().push(resp.into_body());
        }))
    }

    #[test]
    fn duplicate_handle_request_releases_previous_responder_with_noop() {
        let queue = WryQueue::default();
        let responses = Arc::new(Mutex::new(Vec::new()));

        queue.handle_request_inner(test_responder(responses.clone()));
        assert!(responses.lock().unwrap().is_empty());

        queue.handle_request_inner(test_responder(responses.clone()));
        assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);

        drop(queue);
        assert_eq!(
            responses.lock().unwrap().as_slice(),
            &[Vec::<u8>::new(), Vec::<u8>::new()]
        );
    }

    #[test]
    fn send_edits_while_suspended_releases_seeded_responder_with_noop() {
        let queue = WryQueue::default();
        let responses = Arc::new(Mutex::new(Vec::new()));

        {
            let mut inner = queue.inner.write().unwrap();
            inner.suspended = true;
            inner.edit_responder = Some(test_responder(responses.clone()));
        }

        queue.send_edits();

        assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);
        let inner = queue.inner.read().unwrap();
        assert!(inner.edit_responder.is_none());
        assert_eq!(inner.edit_queue.len(), 1);
        assert!(inner.edits_in_progress);
        assert!(inner.edits_sent_at.is_none());
    }

    #[test]
    fn handle_suspended_and_resumed_release_responder_and_preserve_queue() {
        let queue = WryQueue::default();
        let responses = Arc::new(Mutex::new(Vec::new()));

        // Park a responder while active, then suspend -> respond_noop called
        queue.handle_request_inner(test_responder(responses.clone()));
        queue.handle_suspended();
        assert!(queue.is_suspended());
        assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);

        // handle_request while suspended returns noop and does not pop edit_queue
        queue.send_edits();
        queue.handle_request_inner(test_responder(responses.clone()));
        assert_eq!(
            responses.lock().unwrap().as_slice(),
            &[Vec::<u8>::new(), Vec::<u8>::new()]
        );
        assert_eq!(queue.inner.read().unwrap().edit_queue.len(), 1);

        // Seed a parked responder while suspended, then handle_resumed with non-empty queue
        {
            let mut inner = queue.inner.write().unwrap();
            inner.suspended = true;
            inner.edit_responder = Some(test_responder(responses.clone()));
        }
        assert!(queue.handle_resumed());
        assert!(!queue.is_suspended());
        assert_eq!(responses.lock().unwrap().len(), 3);
        assert!(responses.lock().unwrap()[2].is_empty());
        {
            let inner = queue.inner.read().unwrap();
            assert!(inner.edits_in_progress);
            assert!(inner.edits_sent_at.is_some());
            assert_eq!(inner.edit_queue.len(), 1);
        }

        // Now handle_resumed with empty queue clears edits_in_progress
        {
            let mut inner = queue.inner.write().unwrap();
            inner.edit_queue.clear();
            inner.suspended = true;
            inner.edit_responder = Some(test_responder(responses.clone()));
        }
        assert!(queue.handle_resumed());
        assert_eq!(responses.lock().unwrap().len(), 4);
        assert!(responses.lock().unwrap()[3].is_empty());
        {
            let inner = queue.inner.read().unwrap();
            assert!(!inner.edits_in_progress);
            assert!(inner.edits_sent_at.is_none());
        }
    }

    #[test]
    fn handle_resumed_does_not_clobber_fresh_inflight_edits_when_not_suspended() {
        let queue = WryQueue::default();
        let responses = Arc::new(Mutex::new(Vec::new()));

        queue.handle_request_inner(test_responder(responses.clone()));
        queue.send_edits();
        assert_eq!(responses.lock().unwrap().len(), 1);

        // Not suspended and sent < 2s ago -> handle_resumed returns false and leaves edits_in_progress
        assert!(!queue.handle_resumed());
        let inner = queue.inner.read().unwrap();
        assert!(inner.edits_in_progress);
        assert!(inner.edits_sent_at.is_some());
    }

    #[test]
    fn drop_inner_releases_parked_responder_with_noop() {
        let released = Arc::new(AtomicUsize::new(0));
        let released_clone = released.clone();
        let queue = WryQueue::default();
        queue.handle_request_inner(EditResponder::Test(Box::new(move |resp| {
            assert!(resp.into_body().is_empty());
            released_clone.fetch_add(1, Ordering::SeqCst);
        })));
        drop(queue);
        assert_eq!(released.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn poll_edits_flushed_stall_watchdog_handles_empty_and_non_empty_queues() {
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);

        // Case 1: empty edit_queue, backdated > 2s -> Ready { recovered_stall: true }
        let queue = WryQueue::default();
        queue.send_edits();
        {
            let mut inner = queue.inner.write().unwrap();
            inner.edit_queue.clear();
            inner.edits_sent_at = Some(Instant::now() - Duration::from_secs(3));
        }
        assert_eq!(
            queue.poll_edits_flushed(&mut cx),
            EditsFlushStatus::Ready {
                recovered_stall: true
            }
        );
        assert!(!queue.inner.read().unwrap().edits_in_progress);
        assert_eq!(
            queue.poll_edits_flushed(&mut cx),
            EditsFlushStatus::Ready {
                recovered_stall: false
            }
        );

        // Case 2: non-empty edit_queue, backdated > 2s -> Pending { needs_kick: true }
        let queue2 = WryQueue::default();
        queue2.send_edits();
        {
            let mut inner = queue2.inner.write().unwrap();
            inner.edits_sent_at = Some(Instant::now() - Duration::from_secs(3));
        }
        assert_eq!(
            queue2.poll_edits_flushed(&mut cx),
            EditsFlushStatus::Pending { needs_kick: true }
        );
        assert!(queue2.inner.read().unwrap().edits_in_progress);
        // Immediately polling again sees reset timestamp -> Pending { needs_kick: false }
        assert_eq!(
            queue2.poll_edits_flushed(&mut cx),
            EditsFlushStatus::Pending { needs_kick: false }
        );
    }
}
