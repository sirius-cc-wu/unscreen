use dioxus_desktop::edits::{EditResponder, EditsFlushStatus, WryQueue};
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

    queue.handle_request(test_responder(responses.clone()));
    assert!(responses.lock().unwrap().is_empty());

    queue.handle_request(test_responder(responses.clone()));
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
    queue.handle_request(test_responder(responses.clone()));
    assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    // Resuming un-suspends and allows the next request to receive the preserved edit payload.
    assert!(queue.handle_resumed());
    assert!(!queue.is_suspended());
    queue.handle_request(test_responder(responses.clone()));
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert!(log[0].is_empty());
        assert_edit_payload(&log[1], "suspended-edit");
    }
    assert_eq!(wakes.count(), 0);

    // A follow-up request with an empty queue marks edits flushed and wakes registered wakers.
    queue.handle_request(test_responder(responses.clone()));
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
    queue.handle_request(test_responder(responses.clone()));
    queue.handle_suspended();
    assert!(queue.is_suspended());
    assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);

    // handle_request while suspended returns noop and does not pop edit_queue.
    send_real_edit(&queue, "queued-while-suspended", 2);
    queue.handle_request(test_responder(responses.clone()));
    assert_eq!(
        responses.lock().unwrap().as_slice(),
        &[Vec::<u8>::new(), Vec::<u8>::new()]
    );

    // Resuming with queued edits keeps edits_in_progress active until drained.
    assert!(queue.handle_resumed());
    assert!(!queue.is_suspended());
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );
    assert_eq!(wakes.count(), 0);

    // Draining the queued edit and acknowledging via a follow-up request flushes the queue and wakes.
    queue.handle_request(test_responder(responses.clone()));
    {
        let log = responses.lock().unwrap();
        assert_eq!(log.len(), 3);
        assert!(log[0].is_empty());
        assert!(log[1].is_empty());
        assert_edit_payload(&log[2], "queued-while-suspended");
    }
    queue.handle_request(test_responder(responses.clone()));
    assert_eq!(wakes.count(), 1);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );

    // Suspend while an in-flight edit has an empty queue, register a waker, and verify handle_resumed wakes it.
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
    assert_eq!(wakes.count(), before_resume_wakes + 1);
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

    queue.handle_request(test_responder(responses.clone()));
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

    // Follow-up request completes the flush and wakes the registered waker.
    queue.handle_request(test_responder(responses.clone()));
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
    queue.handle_request(TestResponder(Box::new(move |resp| {
        assert!(resp.into_body().is_empty());
        released_clone.fetch_add(1, Ordering::SeqCst);
    })));
    drop(queue);
    assert_eq!(released.load(Ordering::SeqCst), 1);
}

#[test]
fn poll_edits_flushed_stall_watchdog_handles_empty_and_non_empty_queues() {
    let (wakes, waker) = CounterWaker::new_waker();
    let mut cx = Context::from_waker(&waker);

    // Case 1: empty edit_queue (edits dispatched to responder), stalled past timeout -> Ready { recovered_stall: true } and wakes.
    let queue = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_millis(20));
    let responses = Arc::new(Mutex::new(Vec::new()));
    queue.handle_request(test_responder(responses.clone()));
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
        EditsFlushStatus::Ready {
            recovered_stall: true
        }
    );
    assert_eq!(wakes.count(), 1);
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false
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
