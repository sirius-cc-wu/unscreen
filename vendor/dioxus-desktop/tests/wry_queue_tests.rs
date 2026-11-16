use dioxus_desktop::edits::{EditsFlushStatus, WryQueue};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::task::{Context, RawWaker, RawWakerVTable, Waker};
use std::time::Duration;

type TestResponder = Box<dyn FnOnce(dioxus_desktop::wry::http::Response<Vec<u8>>) + Send>;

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

fn test_responder(log: Arc<Mutex<Vec<Vec<u8>>>>) -> TestResponder {
    Box::new(move |resp| {
        log.lock().unwrap().push(resp.into_body());
    })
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
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_millis(20));
    let responses = Arc::new(Mutex::new(Vec::new()));

    queue.handle_suspended();
    assert!(queue.is_suspended());

    queue.send_edits_bytes(vec![1, 2, 3]);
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

    // Resuming un-suspends and allows the next request to receive the preserved edit payload.
    assert!(queue.handle_resumed());
    assert!(!queue.is_suspended());
    queue.handle_request(test_responder(responses.clone()));
    assert_eq!(
        responses.lock().unwrap().as_slice(),
        &[Vec::<u8>::new(), vec![1, 2, 3]]
    );

    // A follow-up request with an empty queue marks edits flushed.
    queue.handle_request(test_responder(responses.clone()));
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );
}

#[test]
fn handle_suspended_and_resumed_release_responder_and_preserve_queue() {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::default();
    let responses = Arc::new(Mutex::new(Vec::new()));

    // Park a responder while active, then suspend -> respond_noop called.
    queue.handle_request(test_responder(responses.clone()));
    queue.handle_suspended();
    assert!(queue.is_suspended());
    assert_eq!(responses.lock().unwrap().as_slice(), &[Vec::<u8>::new()]);

    // handle_request while suspended returns noop and does not pop edit_queue.
    queue.send_edits_bytes(vec![7, 8, 9]);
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

    // Draining the queued edit and acknowledging via a follow-up request flushes the queue.
    queue.handle_request(test_responder(responses.clone()));
    assert_eq!(
        responses.lock().unwrap().as_slice(),
        &[Vec::<u8>::new(), Vec::<u8>::new(), vec![7, 8, 9]]
    );
    queue.handle_request(test_responder(responses.clone()));
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );

    // Suspend and resume with an empty queue stays Ready without stalling.
    queue.handle_suspended();
    assert!(queue.handle_resumed());
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false,
        }
    );
}

#[test]
fn handle_resumed_does_not_clobber_fresh_inflight_edits_when_not_suspended() {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let queue = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_secs(2));
    let responses = Arc::new(Mutex::new(Vec::new()));

    queue.handle_request(test_responder(responses.clone()));
    queue.send_edits_bytes(vec![4, 5]);
    assert_eq!(responses.lock().unwrap().len(), 1);

    // Not suspended and sent < 2s ago -> handle_resumed returns false and leaves edits_in_progress.
    assert!(!queue.handle_resumed());
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Pending { needs_kick: false }
    );

    // Follow-up request completes the flush.
    queue.handle_request(test_responder(responses.clone()));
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
    queue.handle_request(Box::new(move |resp| {
        assert!(resp.into_body().is_empty());
        released_clone.fetch_add(1, Ordering::SeqCst);
    }));
    drop(queue);
    assert_eq!(released.load(Ordering::SeqCst), 1);
}

#[test]
fn poll_edits_flushed_stall_watchdog_handles_empty_and_non_empty_queues() {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);

    // Case 1: empty edit_queue (edits dispatched to responder), stalled past timeout -> Ready { recovered_stall: true }.
    let queue = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_millis(20));
    let responses = Arc::new(Mutex::new(Vec::new()));
    queue.handle_request(test_responder(responses.clone()));
    queue.send_edits_bytes(vec![10, 20]);
    assert_eq!(responses.lock().unwrap().as_slice(), &[vec![10, 20]]);

    std::thread::sleep(Duration::from_millis(35));
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: true
        }
    );
    assert_eq!(
        queue.poll_edits_flushed(&mut cx),
        EditsFlushStatus::Ready {
            recovered_stall: false
        }
    );

    // Case 2: non-empty edit_queue, stalled past timeout -> Pending { needs_kick: true }, resetting timer.
    let queue2 = WryQueue::<TestResponder>::with_stall_timeout(Duration::from_millis(20));
    queue2.send_edits_bytes(vec![30, 40]);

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
