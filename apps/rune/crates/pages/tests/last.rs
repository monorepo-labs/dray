//! The engine the app's last run left. In a process of its own: the client's folders are the
//! process's.

use std::path::Path;
use std::time::{Duration, Instant};

use ui_pages::{Chromium, Pages};

fn until(pages: &mut Pages, what: &str, mut ready: impl FnMut(&mut Pages) -> bool) {
    let start = Instant::now();
    while !ready(pages) {
        pages.poll();
        assert!(start.elapsed() < Duration::from_secs(30), "no {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn open(root: &Path) -> Pages {
    let mut pages = Pages::new(root);
    pages.download();
    until(&mut pages, "engine", |p| matches!(p.chromium(), Chromium::Ready { .. }));
    let tab = pages.open("profile-default", "about:blank").unwrap();
    pages.show(&[tab]);
    until(&mut pages, "page", |p| p.tab(tab).is_some_and(|t| t.engine_confirmed()));
    pages
}

const LAST: &str = "UI_PAGES_LAST_RUN";

/// Not a test of its own: the run before, which ends as a quit does.
#[test]
#[ignore = "the run before, for the test below"]
fn the_run_before() {
    if let Some(root) = std::env::var_os(LAST) {
        let _pages = open(Path::new(&root));
        std::process::exit(0);
    }
}

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_run_starts_an_engine_of_its_own() {
    let root = std::env::temp_dir().join(format!("ui-pages-last-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let before = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["the_run_before", "--exact", "--ignored"])
        .env(LAST, &root)
        .status();
    assert!(before.unwrap().success());

    let start = Instant::now();
    let mut pages = open(&root);
    // Well inside the 15s the last one would have waited.
    assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
    let log = pages.host().engine_profile_dir().unwrap().join("engine-host.log");
    let log = std::fs::read_to_string(log).unwrap();
    assert!(!log.contains("attach-existing"), "{log}");
    assert_eq!(log.matches("listening after").count(), 2, "{log}");

    pages.host_mut().shutdown_sidecar();
    drop(pages);
    let _ = std::fs::remove_dir_all(root);
}
