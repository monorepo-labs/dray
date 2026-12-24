//! A build with no engine of ours, in a process of its own: the client reads its environment once.

use browser_pane::EngineStatus;
use ui_pages::{Pages, browser_pane};

/// The client falls back on OpenCode's address, so nothing here may start it looking.
#[test]
fn nothing_is_fetched_without_an_engine_of_ours() {
    if option_env!("OPENCODE_BROWSER_ENGINE_SOURCE").is_some()
        || std::env::var_os("OPENCODE_BROWSER_ENGINE_SOURCE").is_some()
    {
        return;
    }
    let root = std::env::temp_dir().join(format!("ui-pages-unpublished-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut pages = Pages::new(&root);
    let before = pages.host().status();
    let url = "https://example.com";
    let tab = pages.restore("profile-default", url, "Example", None).unwrap();
    assert!(pages.open("profile-default", url).is_err());
    assert!(pages.wake(tab).is_err());
    assert!(pages.navigate(tab, url).is_err());
    pages.reload(tab, false);
    pages.reload(tab, true);
    pages.zoom(tab, 1);
    pages.dev_tools(tab);
    pages.download_in_background();
    pages.download();
    for _ in 0..20 {
        pages.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(pages.host().status(), before);
    assert!(!matches!(
        before,
        EngineStatus::Connecting | EngineStatus::Downloading { .. }
    ));
    drop(pages);
    let _ = std::fs::remove_dir_all(root);
}
