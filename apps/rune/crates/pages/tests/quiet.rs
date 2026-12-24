//! The download nobody watches, in a process of its own: the client's folders are the process's.

use std::time::{Duration, Instant};

use ui_pages::{Chromium, Pages};

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_quiet_download_is_found() {
    let root = std::env::temp_dir().join(format!("ui-pages-quiet-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut pages = Pages::new(&root);
    assert_eq!(*pages.chromium(), Chromium::Absent);
    pages.download_in_background();
    let start = Instant::now();
    while !matches!(pages.chromium(), Chromium::Ready { .. }) {
        assert!(start.elapsed() < Duration::from_secs(60), "{:?}", pages.chromium());
        pages.poll();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(pages.open("profile-default", "about:blank").is_ok());
    let lock = pages.profile_dir("x").unwrap().with_file_name("engine.lock");
    pages.host_mut().shutdown_sidecar();
    drop(pages);
    let start = Instant::now();
    while std::fs::File::open(&lock).is_ok_and(|f| f.try_lock().is_err()) {
        assert!(start.elapsed() < Duration::from_secs(20), "the engine runs on");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(root);
}
