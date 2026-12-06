use dioxus_desktop::edits::{
    parse_ack_seq, EditResponder, EditsFlushStatus, WryQueue, EDIT_SEQ_HEADER,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::task::{Context, Wake, Waker};
use std::time::Duration;

struct TestResponder(Box<dyn FnOnce(dioxus_desktop::wry::http::Response<Vec<u8>>) + Send>);

impl EditResponder for TestResponder {
    fn respond(self, response: dioxus_desktop::wry::http::Response<Vec<u8>>) {
        (self.0)(response);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CapturedResponse {
    seq: Option<String>,
    cache_control: Option<String>,
    body: Vec<u8>,
}

#[derive(Default)]
struct CounterWaker {
    wakes: AtomicUsize,
}

impl CounterWaker {
    fn new_waker() -> (Arc<Self>, Waker) {
        let counter = Arc::new(Self::default());
        let waker = Waker::from(counter.clone());
        (counter, waker)
    }

    fn count(&self) -> usize {
        self.wakes.load(Ordering::SeqCst)
    }
}

impl Wake for CounterWaker {
    fn wake(self: Arc<Self>) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
    }
}

fn test_responder(log: Arc<Mutex<Vec<Vec<u8>>>>) -> TestResponder {
    TestResponder(Box::new(move |resp| {
        log.lock().unwrap().push(resp.into_body());
    }))
}

fn capturing_responder(log: Arc<Mutex<Vec<CapturedResponse>>>) -> TestResponder {
    TestResponder(Box::new(move |resp| {
        let seq = resp
            .headers()
            .get(EDIT_SEQ_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let cache_control = resp
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        log.lock().unwrap().push(CapturedResponse {
            seq,
            cache_control,
            body: resp.into_body(),
        });
    }))
}

fn send_real_edit(queue: &WryQueue<TestResponder>, text: &str, id: u32) {
    queue.with_mutation_state_mut(|state| {
        state.channel_mut().create_text_node(text, id);
    });
    queue.send_edits();
}

fn assert_edit_payload(actual: &[u8], expected_text: &str) {
    assert!(!actual.is_empty());
    assert!(
        actual
            .windows(expected_text.len())
            .any(|w| w == expected_text.as_bytes()),
        "expected edit payload to contain {expected_text:?}, got {actual:?}"
    );
}

#[test]
fn duplicate_handle_request_releases_previous_responder_with_noop() {
    let queue = WryQueue::<TestResponder>::default();
    let responses = Arc::new(Mutex::new(Vec::new()));

    queue.handle_request(None, test_responder(responses.clone()));
    assert!(responses.lock().unwrap().is_empty());

    queue.handle_request(None, test_responder(responses.clone()));
    assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);

    drop(queue);
    assert_eq!(
        responses.lock().unwrap().as_slice(),
        &[Vec::<u8>::new(), Vec::<u8>::new()]
    );
}

#[test]
fn send_edits_while_suspended_queues_edits_and_defers_flush_until_resume() {
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_millis(20));
    let responses = Arc::new(Mutex::new(Vec::new()));

    queue.handle_suspended();
    assert!(queue.is_suspended());

    send_real_edit(&queue, "suspended-edit", 1);
    std::thread::sleep(Duration::from_millis(35));

    // Suspended queues do not stall-recover or request a kick before resume.
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );

    // Incoming requests while suspended get a 0-byte noop without popping queued edits.
    queue.handle_request(None, test_responder(responses.clone()));
    assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    // Resuming un-suspends and allows the next request to receive the preserved edit payload.
    assert!(queue.handle_resumed());
    assert!(!queue.is_suspended());
    queue.handle_request(None, test_responder(responses.clone()));
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert!(log[0].is_empty());
        assert_edit_payload(&log[1], "suspended-edit");
    }
    assert_eq!(wakes.count(), 0);

    // Explicit ACK for seq=1 marks edits flushed and wakes registered wakers.
    queue.handle_request(Some(1), test_responder(responses.clone()));
    assert_eq!(wakes.count(), 2);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );
}

#[test]
fn handle_suspended_and_resumed_release_responder_and_preserve_queue() {
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::default();
    let responses = Arc::new(Mutex::new(Vec::new()));

    // Park a responder while active, then suspend -> respond_noop called.
    queue.handle_request(None, test_responder(responses.clone()));
    queue.handle_suspended();
    assert!(queue.is_suspended());
    assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);

    // handle_request while suspended returns noop and does not pop edit_queue.
    send_real_edit(&queue, "queued-while-suspended", 2);
    queue.handle_request(None, test_responder(responses.clone()));
    assert_eq!(
        responses.lock().unwrap().as_slice(),
        &[Vec::<u8>::new(), Vec::<u8>::new()]
    );

    // Resuming with queued edits keeps edits_in_progress active until drained and ACKed.
    assert!(queue.handle_resumed());
    assert!(!queue.is_suspended());
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    // Draining the queued edit (seq=1) and acknowledging via ack=1 flushes the queue and wakes.
    queue.handle_request(None, test_responder(responses.clone()));
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 3);
        assert!(log[0].is_empty());
        assert!(log[1].is_empty());
        assert_edit_payload(&log[2], "queued-while-suspended");
    }
    queue.handle_request(Some(1), test_responder(responses.clone()));
    assert_eq!(wakes.count(), 1);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );

    // Suspend while an in-flight edit (seq=2) is unacked: handle_resumed keeps it pending until ACKed.
    send_real_edit(&queue, "inflight-before-suspend", 3);
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 4);
        assert_edit_payload(&log[3], "inflight-before-suspend");
    }
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    queue.handle_suspended();
    let before_resume_wakes = wakes.count();
    assert!(queue.handle_resumed());
    assert_eq!(wakes.count(), before_resume_wakes);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );

    // Next unacked request re-delivers seq=2 verbatim; ack=2 then clears and wakes.
    queue.handle_request(None, test_responder(responses.clone()));
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 5);
        assert_edit_payload(&log[4], "inflight-before-suspend");
    }
    queue.handle_request(Some(2), test_responder(responses.clone()));
    assert_eq!(wakes.count(), before_resume_wakes + 2);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );
}

#[test]
fn handle_resumed_does_not_clobber_fresh_inflight_edits_when_not_suspended() {
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_secs(2));
    let responses = Arc::new(Mutex::new(Vec::new()));

    queue.handle_request(None, test_responder(responses.clone()));
    send_real_edit(&queue, "fresh-inflight", 4);
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_edit_payload(&log[0], "fresh-inflight");
    }

    // Not suspended and sent < 2s ago -> handle_resumed returns false and leaves edits_in_progress.
    assert!(!queue.handle_resumed());
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    // Follow-up request with ack=1 completes the flush and wakes the registered waker.
    queue.handle_request(Some(1), test_responder(responses.clone()));
    assert_eq!(wakes.count(), 1);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );
}

#[test]
fn drop_inner_releases_parked_responder_with_noop() {
    let released = Arc::new(AtomicUsize::new(0));
    let released_clone = released.clone();
    let queue = WryQueue::<TestResponder>::default();
    queue.handle_request(
        None,
        TestResponder(Box::new(move |resp| {
            assert!(resp.into_body().is_empty());
            released_clone.fetch_add(1, Ordering::SeqCst);
        })),
    );
    drop(queue);
    assert_eq!(released.load(Ordering::SeqCst), 1);
}

#[test]
fn poll_edits_flushed_stall_watchdog_handles_empty_and_non_empty_queues() {
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);

    // Case 1: unacked in-flight edit stalled past timeout -> Pending { needs_kick: true } (never Ready),
    // and re-delivers on the next unacked request until explicit ACK arrives.
    let queue = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_millis(20));
    let responses = Arc::new(Mutex::new(Vec::new()));
    queue.handle_request(None, test_responder(responses.clone()));
    send_real_edit(&queue, "stalled-inflight", 5);
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_edit_payload(&log[0], "stalled-inflight");
    }

    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    std::thread::sleep(Duration::from_millis(35));
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: true }
    );
    assert_eq!(wakes.count(), 0);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );

    queue.handle_request(None, test_responder(responses.clone()));
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert_edit_payload(&log[1], "stalled-inflight");
    }

    queue.handle_request(Some(1), test_responder(responses.clone()));
    assert_eq!(wakes.count(), 3);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );

    // Case 2: non-empty edit_queue, stalled past timeout -> Pending { needs_kick: true }, resetting timer.
    let queue2 = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_millis(20));
    send_real_edit(&queue2, "stalled-queued", 6);

    std::thread::sleep(Duration::from_millis(35));
    assert_eq!(
        queue2.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: true }
    );
    // Immediately polling again sees reset timestamp -> Pending { needs_kick: false }.
    assert_eq!(
        queue2.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );

    // Waiting past timeout again triggers handle_resumed stall recovery.
    std::thread::sleep(Duration::from_millis(35));
    assert!(queue2.handle_resumed());
}

#[test]
fn edit_and_noop_responses_include_expected_headers() {
    let queue = WryQueue::<TestResponder>::default();
    let captured = Arc::new(Mutex::new(Vec::new()));

    // Duplicate handle_request triggers respond_noop on the parked responder.
    queue.handle_request(None, capturing_responder(captured.clone()));
    queue.handle_request(None, capturing_responder(captured.clone()));
    send_real_edit(&queue, "header-edit", 10);

    let log = captured.lock().unwrap();
    assert_eq!(log.len(), 2);

    // Noop response: empty body, cache-control: no-store, no edit seq header.
    assert!(log[0].body.is_empty());
    assert_eq!(log[0].seq, None);
    assert_eq!(log[0].cache_control.as_deref(), Some("no-store"));

    // Edit response: seq=1, cache-control: no-store, non-empty payload.
    assert_eq!(log[1].seq.as_deref(), Some("1"));
    assert_eq!(log[1].cache_control.as_deref(), Some("no-store"));
    assert_edit_payload(&log[1].body, "header-edit");
}

#[test]
fn aborted_inflight_edit_redelivers_until_matching_ack_arrives() {
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::default();
    let captured = Arc::new(Mutex::new(Vec::new()));

    queue.handle_request(None, capturing_responder(captured.clone()));
    send_real_edit(&queue, "must-survive-abort", 11);

    // Suspend/resume simulates AbortController.abort() on hide + resume.
    queue.handle_suspended();
    assert!(queue.handle_resumed());

    // Missing ACK (None) re-delivers seq=1 verbatim.
    queue.handle_request(None, capturing_responder(captured.clone()));
    // Stale ACK (Some(0)) also re-delivers seq=1 verbatim.
    queue.handle_request(Some(0), capturing_responder(captured.clone()));

    {
        let log = captured.lock().unwrap();
        assert_eq!(log.len(), 3);
        for entry in &*log {
            assert_eq!(entry.seq.as_deref(), Some("1"));
            assert_eq!(entry.cache_control.as_deref(), Some("no-store"));
            assert_edit_payload(&entry.body, "must-survive-abort");
        }
        assert_eq!(log[0].body, log[1].body);
        assert_eq!(log[1].body, log[2].body);
    }

    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    // Matching ACK retires seq=1 and parks the responder.
    queue.handle_request(Some(1), capturing_responder(captured.clone()));
    assert_eq!(wakes.count(), 1);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );
}

#[test]
fn rapid_suspend_resume_with_inflight_and_queued_edits_preserves_fifo_order() {
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::default();
    let captured = Arc::new(Mutex::new(Vec::new()));

    // Dispatch seq=1 in flight, then queue seq=2 while seq=1 is unacked.
    queue.handle_request(None, capturing_responder(captured.clone()));
    send_real_edit(&queue, "batch-one", 12);
    send_real_edit(&queue, "batch-two", 13);

    // Rapid suspend/resume bursts must preserve both seq=1 and seq=2 in strict FIFO order.
    queue.handle_suspended();
    assert!(queue.handle_resumed());
    queue.handle_suspended();
    assert!(queue.handle_resumed());

    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );

    // Unacked request re-delivers seq=1.
    queue.handle_request(None, capturing_responder(captured.clone()));
    // ack=1 advances to seq=2.
    queue.handle_request(Some(1), capturing_responder(captured.clone()));
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    // ack=2 retires seq=2, wakes all registered wakers, and marks queue Ready.
    queue.handle_request(Some(2), capturing_responder(captured.clone()));
    assert_eq!(wakes.count(), 2);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );

    let log = captured.lock().unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(log[0].seq.as_deref(), Some("1"));
    assert_edit_payload(&log[0].body, "batch-one");
    assert_eq!(log[1].seq.as_deref(), Some("1"));
    assert_edit_payload(&log[1].body, "batch-one");
    assert_eq!(log[2].seq.as_deref(), Some("2"));
    assert_edit_payload(&log[2].body, "batch-two");
}

#[test]
fn baseline_send_edits_without_mutations_delivers_header_frame_and_recovers_on_ack() {
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::default();
    let captured = Arc::new(Mutex::new(Vec::new()));

    // Sledgehammer's MutationState::export_memory() always emits a metadata + end_msg frame
    // (never 0 bytes), so send_edits() assigns seq=1 and waits for ACK=1 before Ready.
    queue.handle_request(None, capturing_responder(captured.clone()));
    queue.send_edits();
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );

    {
        let log = captured.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].seq.as_deref(), Some("1"));
        assert!(!log[0].body.is_empty());
    }

    queue.handle_request(Some(1), capturing_responder(captured.clone()));
    assert_eq!(wakes.count(), 1);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );
}

#[test]
fn ack_while_suspended_retires_inflight_without_popping_queued_edits() {
    // Case 1: Queued-edit case — ACK while suspended retires in-flight seq=1, responds noop,
    // preserves queued seq=2, and delivers seq=2 directly after handle_resumed().
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::default();
    let captured = Arc::new(Mutex::new(Vec::new()));

    queue.handle_request(None, capturing_responder(captured.clone()));
    send_real_edit(&queue, "inflight-seq-1", 14);
    queue.handle_suspended();
    assert!(queue.is_suspended());
    send_real_edit(&queue, "queued-seq-2", 15);

    queue.handle_request(Some(1), capturing_responder(captured.clone()));
    {
        let log = captured.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].seq.as_deref(), Some("1"));
        assert_edit_payload(&log[0].body, "inflight-seq-1");
        assert!(log[1].body.is_empty());
        assert_eq!(log[1].seq, None);
        assert_eq!(log[1].cache_control.as_deref(), Some("no-store"));
    }
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    assert!(queue.handle_resumed());
    assert!(!queue.is_suspended());
    queue.handle_request(Some(1), capturing_responder(captured.clone()));
    {
        let log = captured.lock().unwrap();
        assert_eq!(log.len(), 3);
        assert_eq!(log[2].seq.as_deref(), Some("2"));
        assert_edit_payload(&log[2].body, "queued-seq-2");
    }
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );

    queue.handle_request(Some(2), capturing_responder(captured.clone()));
    assert_eq!(wakes.count(), 2);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );

    // Case 2: Empty-queue case — ACK while suspended retires in-flight seq=1, responds noop,
    // and handle_resumed() marks Ready immediately and wakes the registered waker without
    // re-delivering seq=1.
    let (wakes2, waker2) = CounterWaker::new_waker();
    let mut cx2 = Context::from_waker(&waker2);
    let queue2 = WryQueue::<TestResponder>::default();
    let captured2 = Arc::new(Mutex::new(Vec::new()));

    queue2.handle_request(None, capturing_responder(captured2.clone()));
    send_real_edit(&queue2, "empty-queue-seq-1", 16);
    queue2.handle_suspended();
    assert!(queue2.is_suspended());
    assert_eq!(
        queue2.poll_edits_flushed(&mut cx2),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes2.count(), 0);

    queue2.handle_request(Some(1), capturing_responder(captured2.clone()));
    {
        let log = captured2.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].seq.as_deref(), Some("1"));
        assert_edit_payload(&log[0].body, "empty-queue-seq-1");
        assert!(log[1].body.is_empty());
        assert_eq!(log[1].seq, None);
        assert_eq!(log[1].cache_control.as_deref(), Some("no-store"));
    }
    assert_eq!(wakes2.count(), 0);

    assert!(queue2.handle_resumed());
    assert!(!queue2.is_suspended());
    assert_eq!(wakes2.count(), 1);
    assert_eq!(
        queue2.poll_edits_flushed(&mut cx2),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );

    // Subsequent poll after resume parks the responder instead of re-delivering seq=1.
    queue2.handle_request(None, capturing_responder(captured2.clone()));
    assert_eq!(captured2.lock().unwrap().len(), 2);
}

#[test]
fn parse_ack_seq_extracts_valid_u64_header_value() {
    assert_eq!(parse_ack_seq(None), None);
    assert_eq!(parse_ack_seq(Some("42")), Some(42));
    assert_eq!(parse_ack_seq(Some(" 7 ")), Some(7));
    assert_eq!(parse_ack_seq(Some("")), None);
    assert_eq!(parse_ack_seq(Some("bad")), None);
    assert_eq!(parse_ack_seq(Some("-1")), None);
}
