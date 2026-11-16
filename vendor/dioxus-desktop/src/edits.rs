use std::{
    collections::VecDeque,
    sync::{Arc, RwLock},
    task::Waker,
    time::{Duration, Instant},
};

use dioxus_interpreter_js::MutationState;

/// Status returned by [`WryQueue::poll_edits_flushed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditsFlushStatus {
    /// All pending DOM edits have been flushed to the webview.
    Ready {
        /// `true` when readiness was recovered after the stall timeout elapsed.
        recovered_stall: bool,
    },
    /// DOM edits are still waiting to be acknowledged by the webview.
    Pending {
        /// `true` when queued edits stalled and the webview edit loop should be kicked.
        needs_kick: bool,
    },
}

/// Sink for responding to `/__edits` long-poll requests from the webview interpreter.
pub trait EditResponder: Send + 'static {
    /// Deliver an HTTP response for a pending `/__edits` request.
    fn respond(self, response: wry::http::Response<Vec<u8>>);
}

impl EditResponder for wry::RequestAsyncResponder {
    fn respond(self, response: wry::http::Response<Vec<u8>>) {
        wry::RequestAsyncResponder::respond(self, response);
    }
}

impl EditResponder for Box<dyn FnOnce(wry::http::Response<Vec<u8>>) + Send> {
    fn respond(self, response: wry::http::Response<Vec<u8>>) {
        (self)(response);
    }
}

fn respond_noop<R: EditResponder>(responder: R) {
    responder.respond(wry::http::Response::new(Vec::new()));
}

/// This handles communication between the requests that the webview makes and the interpreter. The interpreter constantly makes long running requests to the webview to get any edits that should be made to the DOM almost like server side events.
/// It will hold onto the requests until the interpreter is ready to handle them and hold onto any pending edits until a new request is made.
pub struct WryQueue<R: EditResponder = wry::RequestAsyncResponder> {
    inner: Arc<RwLock<WryQueueInner<R>>>,
}

impl<R: EditResponder> Clone for WryQueue<R> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<R: EditResponder> Default for WryQueue<R> {
    fn default() -> Self {
        Self::with_stall_timeout(Duration::from_secs(2))
    }
}

struct WryQueueInner<R: EditResponder> {
    edit_queue: VecDeque<Vec<u8>>,
    edit_responder: Option<R>,
    // Stores any futures waiting for edits to be applied to the webview
    // NOTE: We don't use a Notify here because we need polling the notify to be cancel safe
    waiting_for_edits_flushed: Vec<Waker>,
    // If this webview is currently waiting for an edit to be flushed. We don't run the virtual dom while this is true to avoid running effects before the dom has been updated
    edits_in_progress: bool,
    suspended: bool,
    edits_sent_at: Option<Instant>,
    stall_timeout: Duration,
    mutation_state: MutationState,
}

impl<R: EditResponder> Default for WryQueueInner<R> {
    fn default() -> Self {
        Self {
            edit_queue: VecDeque::new(),
            edit_responder: None,
            waiting_for_edits_flushed: Vec::new(),
            edits_in_progress: false,
            suspended: false,
            edits_sent_at: None,
            stall_timeout: Duration::from_secs(2),
            mutation_state: MutationState::default(),
        }
    }
}

impl<R: EditResponder> Drop for WryQueueInner<R> {
    fn drop(&mut self) {
        if let Some(responder) = self.edit_responder.take() {
            respond_noop(responder);
        }
    }
}

impl<R: EditResponder> WryQueue<R> {
    /// Create a [`WryQueue`] with a custom stall-recovery timeout.
    pub fn with_stall_timeout(stall_timeout: Duration) -> Self {
        let inner = WryQueueInner {
            edit_queue: VecDeque::new(),
            edit_responder: None,
            waiting_for_edits_flushed: Vec::new(),
            edits_in_progress: false,
            suspended: false,
            edits_sent_at: None,
            stall_timeout,
            mutation_state: MutationState::default(),
        };
        Self {
            inner: Arc::new(RwLock::new(inner)),
        }
    }

    /// Handle an incoming `/__edits` request from the webview interpreter.
    pub fn handle_request(&self, responder: R) {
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

    /// Mutate the underlying [`MutationState`] while holding the queue write lock.
    pub fn with_mutation_state_mut<O: 'static>(
        &self,
        f: impl FnOnce(&mut MutationState) -> O,
    ) -> O {
        let mut inner = self.inner.write().unwrap();
        f(&mut inner.mutation_state)
    }

    /// Send a list of mutations to the webview.
    pub fn send_edits(&self) {
        let mut myself = self.inner.write().unwrap();
        let serialized_edits = myself.mutation_state.export_memory();
        Self::send_edits_bytes_locked(&mut myself, serialized_edits);
    }

    /// Enqueue or immediately flush pre-serialized DOM edit bytes.
    pub fn send_edits_bytes(&self, serialized_edits: Vec<u8>) {
        let mut myself = self.inner.write().unwrap();
        Self::send_edits_bytes_locked(&mut myself, serialized_edits);
    }

    fn send_edits_bytes_locked(myself: &mut WryQueueInner<R>, serialized_edits: Vec<u8>) {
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

    /// Return `true` while the webview lifecycle is suspended.
    pub fn is_suspended(&self) -> bool {
        self.inner.read().unwrap().suspended
    }

    /// Mark the queue as suspended and release any parked responder with an empty 200 OK response.
    pub fn handle_suspended(&self) {
        let mut myself = self.inner.write().unwrap();
        myself.suspended = true;
        myself.edits_sent_at = None;
        if let Some(responder) = myself.edit_responder.take() {
            respond_noop(responder);
        }
    }

    /// Resume the queue, returning `true` if it was suspended or an in-flight edit had stalled.
    pub fn handle_resumed(&self) -> bool {
        let mut myself = self.inner.write().unwrap();
        let was_suspended = myself.suspended;
        let stalled = myself
            .edits_sent_at
            .is_some_and(|t| t.elapsed() >= myself.stall_timeout);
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

    /// Wait until all pending edits have been rendered in the webview.
    pub fn poll_edits_flushed(&self, cx: &mut std::task::Context<'_>) -> EditsFlushStatus {
        let mut myself = self.inner.write().unwrap();
        if !myself.edits_in_progress {
            return EditsFlushStatus::Ready {
                recovered_stall: false,
            };
        }

        if !myself.suspended
            && myself
                .edits_sent_at
                .is_some_and(|t| t.elapsed() >= myself.stall_timeout)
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
