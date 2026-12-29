//! Small files written away from the window's thread, in the order asked for.

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

type Job = Box<dyn FnOnce() + Send>;

/// A disk that hangs must not hold the quit.
const LAST: Duration = Duration::from_secs(2);

static WRITER: OnceLock<Sender<Job>> = OnceLock::new();

/// Runs `job` once every one before it is done.
pub fn aside(job: impl FnOnce() + Send + 'static) {
    let writer = WRITER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        let started = std::thread::Builder::new()
            .name("browser-files".into())
            .spawn(move || rx.into_iter().for_each(|job| job()));
        if let Err(e) = started {
            log::warn!("browser: files are written on the window's thread: {e}");
        }
        tx
    });
    if let Err(unsent) = writer.send(Box::new(job)) {
        unsent.0();
    }
}

/// Waits for what was asked for so far, as the app quits.
pub fn finish() {
    let (tx, rx) = channel();
    aside(move || _ = tx.send(()));
    if rx.recv_timeout(LAST).is_err() {
        log::warn!("browser: the last files were not all written");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn jobs_run_in_order_off_this_thread_and_are_waited_for() {
        let ran = Arc::new(Mutex::new(Vec::new()));
        let here = std::thread::current().id();
        for n in 0..20 {
            let ran = ran.clone();
            aside(move || ran.lock().unwrap().push((n, std::thread::current().id() == here)));
        }
        finish();
        let expected: Vec<_> = (0..20).map(|n| (n, false)).collect();
        assert_eq!(*ran.lock().unwrap(), expected);
    }
}
