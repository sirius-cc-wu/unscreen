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

/// HTTP response header carrying the monotonically increasing edit batch sequence number.
pub const EDIT_SEQ_HEADER: &str = "x-dioxus-edit-seq";

/// HTTP request header carrying the last DOM-applied edit sequence number acknowledged by the webview.
pub const EDIT_ACK_HEADER: &str = "x-dioxus-edit-ack";

fn respond_noop<R: EditResponder>(responder: R) {
    responder.respond(
        wry::http::Response::builder()
            .status(200)
            .header("cache-control", "no-store")
            .body(Vec::new())
            .unwrap(),
    );
}

fn respond_edit<R: EditResponder>(responder: R, seq: u64, bytes: Vec<u8>) {
    responder.respond(
        wry::http::Response::builder()
            .status(200)
            .header(EDIT_SEQ_HEADER, seq.to_string())
            .header("cache-control", "no-store")
            .body(bytes)
            .unwrap(),
    );
}

/// Parse a sequence number from an optional `x-dioxus-edit-ack` request header value.
pub fn parse_ack_seq(header_value: Option<&str>) -> Option<u64> {
    header_value?.trim().parse::<u64>().ok()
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
    edit_queue: VecDeque<(u64, Vec<u8>)>,
    next_edit_seq: u64,
    in_flight_edit: Option<(u64, Vec<u8>)>,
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

impl<R: EditResponder> WryQueueInner<R> {
    fn mark_flushed(&mut self) {
        for waker in self.waiting_for_edits_flushed.drain(..) {
            waker.wake();
        }
        self.edits_in_progress = false;
        self.edits_sent_at = None;
    }

    fn finish_or_rearm_pending(&mut self) -> bool {
        if let Some(responder) = self.edit_responder.take() {
            respond_noop(responder);
        }
        if self.in_flight_edit.is_some() || !self.edit_queue.is_empty() {
            self.edits_in_progress = true;
            self.edits_sent_at = Some(Instant::now());
            true
        } else {
            self.mark_flushed();
            false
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
            next_edit_seq: 1,
            in_flight_edit: None,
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
    pub fn handle_request(&self, ack_seq: Option<u64>, responder: R) {
        let mut myself = self
            .inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(prev) = myself.edit_responder.take() {
            respond_noop(prev);
        }
        // Process explicit ACK before checking suspended so acknowledged batches are retired even across pause.
        if let Some(acked) = ack_seq {
            if myself
                .in_flight_edit
                .as_ref()
                .is_some_and(|(seq, _)| *seq <= acked)
            {
                myself.in_flight_edit = None;
            }
        }
        if myself.suspended {
            respond_noop(responder);
            return;
        }
        if let Some((seq, bytes)) = myself.in_flight_edit.clone() {
            myself.edits_sent_at = Some(Instant::now());
            respond_edit(responder, seq, bytes);
        } else if let Some((seq, bytes)) = myself.edit_queue.pop_back() {
            myself.in_flight_edit = Some((seq, bytes.clone()));
            myself.edits_sent_at = Some(Instant::now());
            respond_edit(responder, seq, bytes);
        } else {
            // There are now no edits that need to be applied to the webview
            myself.mark_flushed();
            myself.edit_responder = Some(responder);
        }
    }

    /// Mutate the underlying [`MutationState`] while holding the queue write lock.
    pub fn with_mutation_state_mut<O: 'static>(
        &self,
        f: impl FnOnce(&mut MutationState) -> O,
    ) -> O {
        let mut inner = self
            .inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut inner.mutation_state)
    }

    /// Send a list of mutations to the webview.
    pub fn send_edits(&self) {
        let mut myself = self
            .inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let serialized_edits = myself.mutation_state.export_memory();
        if serialized_edits.is_empty() {
            return;
        }
        let seq = myself.next_edit_seq;
        myself.next_edit_seq += 1;
        // There are pending edits that need to be applied to the webview before we run futures
        myself.edits_in_progress = true;
        if myself.suspended {
            if let Some(prev) = myself.edit_responder.take() {
                respond_noop(prev);
            }
            myself.edits_sent_at = None;
            myself.edit_queue.push_front((seq, serialized_edits));
        } else if myself.in_flight_edit.is_none() && myself.edit_queue.is_empty() {
            if let Some(responder) = myself.edit_responder.take() {
                myself.in_flight_edit = Some((seq, serialized_edits.clone()));
                myself.edits_sent_at = Some(Instant::now());
                respond_edit(responder, seq, serialized_edits);
            } else {
                myself.edits_sent_at = Some(Instant::now());
                myself.edit_queue.push_front((seq, serialized_edits));
            }
        } else {
            if let Some(prev) = myself.edit_responder.take() {
                respond_noop(prev);
            }
            myself.edit_queue.push_front((seq, serialized_edits));
            myself.edits_sent_at.get_or_insert_with(Instant::now);
        }
    }

    /// Return `true` while the webview lifecycle is suspended.
    pub fn is_suspended(&self) -> bool {
        self.inner
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .suspended
    }

    /// Mark the queue as suspended and release any parked responder with an empty 200 OK response.
    pub fn handle_suspended(&self) {
        let mut myself = self
            .inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        myself.suspended = true;
        myself.edits_sent_at = None;
        if let Some(responder) = myself.edit_responder.take() {
            respond_noop(responder);
        }
    }

    /// Resume the queue, returning `true` if it was suspended or an in-flight edit had stalled.
    pub fn handle_resumed(&self) -> bool {
        let mut myself = self
            .inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let was_suspended = myself.suspended;
        let stalled = myself
            .edits_sent_at
            .is_some_and(|t| t.elapsed() >= myself.stall_timeout);
        myself.suspended = false;
        let recover = was_suspended || stalled;
        if recover {
            myself.finish_or_rearm_pending();
        }
        recover
    }

    /// Wait until all pending edits have been rendered in the webview.
    pub fn poll_edits_flushed(&self, cx: &mut std::task::Context<'_>) -> EditsFlushStatus {
        let mut myself = self
            .inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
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
            if myself.finish_or_rearm_pending() {
                myself.waiting_for_edits_flushed.push(cx.waker().clone());
                return EditsFlushStatus::Pending { needs_kick: true };
            }
            return EditsFlushStatus::Ready {
                recovered_stall: true,
            };
        }

        myself.waiting_for_edits_flushed.push(cx.waker().clone());
        EditsFlushStatus::Pending { needs_kick: false }
    }
}
