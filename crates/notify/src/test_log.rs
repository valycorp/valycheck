//! Thread-local capture of log lines over one global tracing subscriber, for
//! this crate's tests and, through the `test-util` feature, its dependants'.
//!
//! A scoped `tracing::subscriber::set_default` is not enough to capture a
//! test's logs: while it is the only dispatcher, tracing caches each
//! callsite's interest as computed on whichever thread registers the callsite
//! first, so another test thread reaching the same log line leaves it disabled
//! for this one. One global subscriber gives every thread the same interest;
//! its writer hands each line to the emitting thread's capture.

use std::cell::RefCell;
use std::io;
use std::sync::{Arc, Mutex, Once, PoisonError};

/// What was logged on one thread while it captured, as formatted lines.
#[derive(Clone, Debug, Default)]
pub struct Logs(Arc<Mutex<Vec<u8>>>);

impl Logs {
    /// Every captured line, joined as they were written.
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
    }

    /// How many captured lines contain `text`.
    #[must_use]
    pub fn count(&self, text: &str) -> usize {
        self.text().lines().filter(|line| line.contains(text)).count()
    }
}

impl io::Write for Logs {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

thread_local! {
    /// Where the log lines emitted on this thread go, while a test captures them.
    static CAPTURE: RefCell<Option<Logs>> = const { RefCell::new(None) };
}

/// The writer of the global test subscriber: the calling thread's capture,
/// or nowhere when its test is not capturing.
struct ThreadLogs;

impl io::Write for ThreadLogs {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        CAPTURE.with_borrow_mut(|capture| match capture {
            Some(logs) => logs.write(bytes),
            None => Ok(bytes.len()),
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Stops capturing this thread's log lines when dropped.
#[derive(Debug)]
#[must_use = "capturing stops when the guard drops"]
pub struct CaptureGuard;

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        CAPTURE.set(None);
    }
}

/// Captures every event at `DEBUG` and above logged on this thread (a
/// `#[tokio::test]` on the current-thread runtime runs its tasks on it) while
/// the guard lives.
///
/// # Panics
///
/// On the first call in a process that already has a global subscriber: the
/// capture could never see a line.
pub fn capture_logs() -> (CaptureGuard, Logs) {
    static GLOBAL: Once = Once::new();
    GLOBAL.call_once(|| {
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_ansi(false)
            .with_writer(|| ThreadLogs)
            .finish();
        #[allow(
            clippy::expect_used,
            reason = "test support: a capture that sees nothing must fail loudly"
        )]
        tracing::subscriber::set_global_default(subscriber)
            .expect("nothing else in this test binary sets a global subscriber");
    });
    // A callsite registered while the global subscriber was being set may have
    // cached a stale `never`; recompute every interest against it.
    tracing::callsite::rebuild_interest_cache();
    let logs = Logs::default();
    CAPTURE.set(Some(logs.clone()));
    (CaptureGuard, logs)
}
