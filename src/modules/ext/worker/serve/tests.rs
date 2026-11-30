//! `serve` driven directly: the queue, `Shared` and the clock are the test's, so the lines
//! the threaded tests in `worker.rs` reach only when the timing falls right (a call arriving
//! in a query's debounce, a query superseded while it waits, an event a call stopped) are
//! reached on every run.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::*;
use crate::modules::ext::proto::{Parsed, Reply};

/// Runs of the `wake` event so far: the first runs until it is stopped, the next answers.
static WAKES: AtomicU64 = AtomicU64::new(0);

fn spec() -> Spec {
    Spec { name: "w".into(), argv: vec![], timeout: Duration::from_secs(1), hotkeys: vec![], keywords: vec![], subscribe: vec![], root: true }
}

fn socket() -> PathBuf {
    "/s".into()
}

fn query(q: &str) -> Request {
    Request::Query { view: "v".into(), query: q.into() }
}

fn fake(spec: &Spec, request: &Request, socket: &Path, stop: &dyn Fn() -> bool) -> Result<Parsed, String> {
    match request {
        Request::Root => Ok(Parsed { reply: Reply::Ack, warnings: vec![socket.display().to_string()] }),
        Request::Query { query, .. } => Ok(Parsed { reply: Reply::Ack, warnings: vec![query.clone()] }),
        Request::Event(EventKind::Reloaded) => Ok(Parsed { reply: Reply::Ack, warnings: vec![] }),
        // "wake" runs until it is stopped, bounded, the first time; then it answers.
        Request::Event(EventKind::Wake) if WAKES.fetch_add(1, Ordering::SeqCst) == 0 => {
            let deadline = Instant::now() + Duration::from_secs(15);
            while !stop() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            Err(format!("{}: stopped {}", spec.name, stop()))
        }
        Request::Event(EventKind::Wake) => Ok(Parsed { reply: Reply::Ack, warnings: vec!["woke".into()] }),
        _ => Err(format!("{}: {}", spec.name, request.op().name())),
    }
}

fn no_flick(words: &[String]) -> Result<Parsed, String> {
    Err(format!("{} words", words.len()))
}

/// A raw call answers with its text.
fn echo(_: &Spec, text: &str, _: &Path) -> Result<String, String> {
    Ok(text.into())
}

/// Wait (bounded) until `inbox` holds `n` answers, then take them.
fn wait(inbox: &Inbox, n: usize) -> Vec<Answer> {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut got = vec![];
    while got.len() < n && Instant::now() < deadline {
        got.extend(inbox.take());
        thread::sleep(Duration::from_millis(5));
    }
    got
}

/// Wait (bounded) until `done` holds.
fn wait_until(done: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    done()
}

/// The op of the call the loop runs now, if any.
fn running(shared: &Shared) -> Option<&'static str> {
    let now = *shared.running.lock().unwrap_or_else(PoisonError::into_inner);
    now.map(|r| r.op)
}

/// The op of the last call the loop finished, if any.
fn last(shared: &Shared) -> Option<&'static str> {
    let last = shared.last.lock().unwrap_or_else(PoisonError::into_inner).clone();
    last.map(|l| l.op)
}

/// A `serve` loop on its own thread: the test owns its queue and its shared state.
fn start() -> (Sender<Call>, Arc<Shared>, Inbox, JoinHandle<()>) {
    let (queue, calls) = mpsc::channel::<Call>();
    let shared = Arc::new(Shared::default());
    let inbox = Inbox::default();
    let job = Job { run: fake, socket, post: || {}, flick: no_flick, raw: echo };
    let (ext, out, kept) = (spec(), inbox.clone(), Arc::clone(&shared));
    let handle = thread::spawn(move || super::serve(&ext, job, &out, &kept, &calls));
    (queue, shared, inbox, handle)
}

/// End the loop by dropping its queue, and wait (bounded) for its thread.
fn stop(queue: Sender<Call>, handle: JoinHandle<()>) {
    drop(queue);
    assert!(wait_until(|| handle.is_finished()), "the loop did not end when its queue dropped");
    handle.join().unwrap();
}

#[test]
fn a_call_in_a_querys_debounce_runs_before_it() {
    let (queue, shared, inbox, handle) = start();
    shared.newest.store(1, Ordering::SeqCst);
    // Due far ahead, so the calls below arrive while the loop waits out the debounce.
    let due = Instant::now() + Duration::from_secs(30);
    assert!(queue.send(Call::Query(1, due, query("q"))).is_ok());
    // The first call may be drained with the query; a later one finds the loop waiting.
    for _ in 0..3 {
        thread::sleep(Duration::from_millis(50));
        assert!(queue.send(Call::Ext(Request::Root)).is_ok());
        let got = wait(&inbox, 1);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].request, Request::Root);
    }
    // The query was never dropped: it answers once the loop ends.
    stop(queue, handle);
    let got = wait(&inbox, 1);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].request, query("q"));
}

#[test]
fn a_superseded_query_never_runs() {
    let (queue, shared, inbox, handle) = start();
    // Query 1 waits its debounce while 2 is the newest: 1 is dropped unrun.
    shared.newest.store(2, Ordering::SeqCst);
    assert!(queue.send(Call::Query(1, Instant::now(), query("old"))).is_ok());
    thread::sleep(Duration::from_millis(50));
    assert!(queue.send(Call::Ext(Request::Root)).is_ok());
    let got = wait(&inbox, 1);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].request, Request::Root);
    stop(queue, handle);
    assert_eq!(inbox.len(), 0);
}

#[test]
fn a_stopped_event_waits_again_and_answers() {
    let (queue, shared, inbox, handle) = start();
    shared.waiting.fetch_or(bit(EventKind::Wake), Ordering::SeqCst);
    assert!(queue.send(Call::Events).is_ok());
    assert!(wait_until(|| running(&shared) == Some("event")));
    // A user's call queued while it runs: the event is killed and waits again.
    shared.sent.fetch_add(1, Ordering::SeqCst);
    let got = wait(&inbox, 1);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].request, Request::Event(EventKind::Wake));
    assert_eq!(got[0].result.as_ref().unwrap().warnings, ["woke"]);
    stop(queue, handle);
}

#[test]
fn a_quiet_event_leaves_no_answer() {
    let (queue, shared, inbox, handle) = start();
    shared.waiting.fetch_or(bit(EventKind::Reloaded), Ordering::SeqCst);
    assert!(queue.send(Call::Events).is_ok());
    assert!(wait_until(|| last(&shared) == Some("event")));
    assert_eq!(inbox.len(), 0);
    stop(queue, handle);
}

#[test]
fn the_loop_ends_when_its_queue_drops() {
    let (queue, _, inbox, handle) = start();
    // Nothing queued: the loop waits on the queue, and its drop ends the thread.
    stop(queue, handle);
    assert_eq!(inbox.len(), 0);
}
