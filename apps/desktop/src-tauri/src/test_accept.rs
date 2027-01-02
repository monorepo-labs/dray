//! A listener whose every accept fails, for the loops that must carry on.

use std::io::Write;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// Fails where `serve`, handed a listener that only fails, ends or tries again
/// with no wait. The clock is paused and moves only while nothing runs, so it
/// never reaches the deadline beside a loop that does not wait.
pub fn outlives_failed_accepts<F: std::future::Future>(serve: impl FnOnce(OwnedFd) -> F + Send + 'static) {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // Connected, not listening: every accept on it fails.
        let (broken, mut far) = UnixStream::pair().unwrap();
        far.write_all(b"ready").unwrap();
        broken.set_nonblocking(true).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
        let ended = runtime.block_on(async { tokio::time::timeout(Duration::from_secs(5), serve(broken.into())).await.is_ok() });
        done.send(ended).unwrap();
    });
    let ended = finished.recv_timeout(Duration::from_secs(10)).expect("it never waited");
    assert!(!ended, "one failed accept ended it");
}
