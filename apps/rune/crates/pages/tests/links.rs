//! Links opened in a new tab. In a process of its own: the client's folders are the process's.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::{Mods, PointerButton};
use serde_json::json;
use ui_pages::{Chromium, Event, Pages};

fn until<T>(pages: &mut Pages, what: &str, mut ready: impl FnMut(&mut Pages, &[Event]) -> Option<T>) -> T {
    let start = Instant::now();
    let mut events = Vec::new();
    loop {
        events.extend(pages.poll());
        if let Some(found) = ready(pages, &events) {
            return found;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no {what}: {events:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Every request: its path, its `Referer` and its cookies.
type Asked = Arc<Mutex<Vec<(String, String, String)>>>;

/// One server that is two sites, by the name it is asked for as. `/links` is a page of links from
/// the one to the other, and `/set` gives a cookie no link from elsewhere may send.
fn site() -> (u16, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (port, asked) = (listener.local_addr().unwrap().port(), Asked::default());
    let heard = asked.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let _ = reader.read_line(&mut line);
            let path = line.split(' ').nth(1).unwrap_or("/").to_string();
            let (mut referer, mut cookies) = (String::new(), String::new());
            let mut header = String::new();
            while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                let (name, value) = header.trim().split_once(": ").unwrap_or_default();
                match name.to_ascii_lowercase().as_str() {
                    "referer" => referer = value.into(),
                    "cookie" => cookies = value.into(),
                    _ => (),
                }
                header.clear();
            }
            let to = format!("http://localhost:{port}");
            let body = match path.as_str() {
                "/links" => format!(
                    "<style>body{{margin:0}}a{{display:block;height:40px}}</style>\
                     <a href='{to}/plain'>a</a><a href='{to}/quiet' rel=noreferrer>b</a>\
                     <a href='{to}/shift'>c</a><a href='{to}/middle' target=_blank>d</a>"
                ),
                _ => String::new(),
            };
            let cookie = match path.as_str() {
                "/set" => "Set-Cookie: strict=1; SameSite=Strict\r\nSet-Cookie: lax=1; SameSite=Lax\r\n",
                _ => "",
            };
            heard.lock().unwrap().push((path, referer, cookies));
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close";
            let _ = write!(
                stream,
                "{head}\r\n{cookie}Content-Length: {}\r\n\r\n<!doctype html>{body}",
                body.len() + 15
            );
        }
    });
    (port, asked)
}

fn open(pages: &mut Pages, url: &str) -> u64 {
    let tab = pages.open("profile-default", url).unwrap();
    pages.show(&[tab]);
    pages.host_mut().embed_resize(tab, 800.0, 600.0, 1.0);
    loaded(pages, tab);
    tab
}

fn loaded(pages: &mut Pages, tab: u64) {
    until(pages, "page", |p, _| {
        p.tab(tab).filter(|t| t.engine_confirmed() && !t.loading).map(|_| ())
    });
}

fn eval(pages: &mut Pages, tab: u64, js: &str) -> serde_json::Value {
    let args = json!({ "expression": js, "returnByValue": true, "awaitPromise": true });
    let call = pages.cdp(tab, "Runtime.evaluate", args).unwrap();
    until(pages, "answer", |_, events| {
        events.iter().find_map(|e| match e {
            Event::Answered { call: c, reply } if *c == call => Some(reply.clone().unwrap()["result"]["value"].clone()),
            _ => None,
        })
    })
}

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_link_opens_beside_its_page_as_a_link() {
    let root = std::env::temp_dir().join(format!("ui-pages-links-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut pages = Pages::new(&root);
    pages.download();
    until(&mut pages, "engine", |p, _| {
        matches!(p.chromium(), Chromium::Ready { .. }).then_some(())
    });
    let (port, asked) = site();
    let (from, to) = (format!("http://127.0.0.1:{port}/"), format!("http://localhost:{port}/"));
    let set = open(&mut pages, &format!("{to}set"));
    pages.close(set);
    let page = open(&mut pages, &format!("{from}links"));

    // Chromium drops a click on a page that has not painted.
    let painted = "new Promise((ok) => requestAnimationFrame(() => setTimeout(ok, 100)))";
    eval(&mut pages, page, painted);

    let ctrl = Mods {
        cmd: true,
        ctrl: true,
        ..Mods::NONE
    };
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    let (left, middle) = (PointerButton::Primary, PointerButton::Middle);
    for (row, path, button, mods, behind, told) in [
        (0, "/plain", left, ctrl, true, from.as_str()),
        (1, "/quiet", left, ctrl, true, ""),
        (2, "/shift", left, shift, false, &from),
        (3, "/middle", middle, Mods::NONE, true, &from),
    ] {
        let y = row as f32 * 40.0 + 20.0;
        for up in [false, true] {
            pages.host_mut().embed_mouse_button(page, 5.0, y, button, up, 1, mods);
        }
        let (tab, background) = until(&mut pages, path, |_, events| {
            events.iter().find_map(|e| match e {
                Event::Opened {
                    tab,
                    opener,
                    background,
                } if *opener == page => Some((*tab, *background)),
                _ => None,
            })
        });
        assert_eq!(background, behind, "{path}");
        assert_eq!(pages.opener(tab).is_none(), behind, "{path}");
        loaded(&mut pages, tab);
        assert_eq!(
            eval(&mut pages, tab, "location.pathname + (opener === null)"),
            format!("{path}true")
        );
        let sent = asked.lock().unwrap().iter().find(|a| a.0 == path).cloned();
        assert_eq!(sent, Some((path.into(), told.into(), "lax=1".into())));
        assert_eq!(eval(&mut pages, page, "location.pathname"), "/links", "the page stays");
        pages.close(tab);
    }

    // The page's own, with Ctrl held: in front, and it may talk to its opener.
    eval(
        &mut pages,
        page,
        "document.links[0].onclick = (e) => { e.preventDefault(); open('/own') }; 1",
    );
    for up in [false, true] {
        pages.host_mut().embed_mouse_button(page, 5.0, 20.0, left, up, 1, ctrl);
    }
    let (tab, background) = until(&mut pages, "pop-up", |_, events| {
        events.iter().find_map(|e| match e {
            Event::Opened { tab, background, .. } => Some((*tab, *background)),
            _ => None,
        })
    });
    assert_eq!((background, pages.opener(tab)), (false, Some(page)));
    pages.close(tab);

    // Nobody clicked for this one, whatever was opened before it.
    eval(&mut pages, page, "open('/unasked') === null ? 1 : 0");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1) {
        assert!(!pages.poll().iter().any(|e| matches!(e, Event::Opened { .. })));
        std::thread::sleep(Duration::from_millis(10));
    }

    pages.host_mut().shutdown_sidecar();
    drop(pages);
    let _ = std::fs::remove_dir_all(root);
}
