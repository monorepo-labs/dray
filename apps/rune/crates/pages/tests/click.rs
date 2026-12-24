//! A click on a page, in a process of its own: the client's folders are the process's.

use rune::{Cx, El, Env, Runtime};
use ui_pages::Pages;

const TAB_KEY: &str = "web-page";

struct Window {
    pages: Pages,
    tab: u64,
}

/// As the app's window is on a Mac.
fn view(w: &Window, cx: &mut Cx<Window>) -> El {
    cx.web_focus();
    cx.keyboard_focus_only();
    let host = |w: &mut Window| w.pages.host_mut();
    w.pages.view(TAB_KEY, w.tab, 1.0, 1.0, |w| &mut w.pages, host, |_, _| {})
}

#[test]
fn a_click_gives_the_page_the_keyboard() {
    let root = std::env::temp_dir().join(format!("ui-pages-click-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut pages = Pages::new(&root);
    let tab = pages.restore("profile-default", "https://example.com", "Example", None).unwrap();
    let page = format!("{TAB_KEY}-{tab}-page");
    let mut rt = Runtime::new(Window { pages, tab }, view, (300.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let focused = |rt: &Runtime<Window>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(focused(&rt), None);
    for _ in 0..2 {
        rt.click(&page);
        rt.frame(0.0);
        assert_eq!(focused(&rt).as_deref(), Some(page.as_str()));
    }
    drop(rt);
    let _ = std::fs::remove_dir_all(root);
}
