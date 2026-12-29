//! A tab asked to close, whose page may ask the reader first. In a process of its own: the
//! client's folders are the process's.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;
use ui_pages::browser_pane::DialogKind;
use ui_pages::browser_pane::prompts::DialogGate;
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

fn open(pages: &mut Pages, url: &str, js: &str) -> u64 {
    let tab = pages.open("profile-default", url).unwrap();
    pages.show(&[tab]);
    pages.host_mut().embed_resize(tab, 800.0, 600.0, 1.0);
    until(pages, "page", |p, _| {
        p.tab(tab).filter(|t| t.engine_confirmed() && !t.loading).map(|_| ())
    });
    // A page is only listened to once the reader has touched it.
    let args = json!({ "expression": js, "userGesture": true });
    let call = pages.cdp(tab, "Runtime.evaluate", args).unwrap();
    until(pages, "answer", |_, events| {
        let answers = |e: &&Event| matches!(e, Event::Answered { call: c, .. } if *c == call);
        events.iter().find(answers).map(|_| ())
    });
    tab
}

const GUARDED: &str = "onbeforeunload = (e) => e.preventDefault(); 1";

/// A site whose pages say every 100ms that they live, and how often one has.
fn ticking() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (origin, ticks) = (listener.local_addr().unwrap(), Arc::new(AtomicUsize::new(0)));
    let heard = ticks.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let _ = reader.read_line(&mut line);
            let mut header = String::new();
            while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                header.clear();
            }
            heard.fetch_add(line.starts_with("GET /tick") as usize, Ordering::Relaxed);
            let body = "<script>setInterval(() => fetch('/tick'), 100)</script>";
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close";
            let _ = write!(stream, "{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    });
    (format!("http://{origin}/"), ticks)
}

/// The question's id, once it is up.
fn asked(pages: &mut Pages, tab: u64) -> u64 {
    until(pages, "question", |p, _| match &p.tab(tab)?.prompts.dialog {
        DialogGate::Open { dialog, .. } if dialog.kind == DialogKind::Leave => Some(dialog.id),
        _ => None,
    })
}

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_page_may_keep_its_tab() {
    let root = std::env::temp_dir().join(format!("ui-pages-leave-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut pages = Pages::new(&root);
    pages.download();
    until(&mut pages, "engine", |p, _| {
        matches!(p.chromium(), Chromium::Ready { .. }).then_some(())
    });
    let closed =
        |tab: u64| move |_: &mut Pages, events: &[Event]| events.contains(&Event::Closed { tab }).then_some(());

    let tab = open(&mut pages, "about:blank", "1");
    pages.cdp(tab, "Page.close", json!({})).unwrap();
    until(&mut pages, "close of a plain page", closed(tab));

    let tab = open(&mut pages, "about:blank", GUARDED);
    pages.cdp(tab, "Page.close", json!({})).unwrap();
    let id = asked(&mut pages, tab);
    let stays = |pages: &mut Pages, why: &str| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            assert!(!pages.poll().contains(&Event::Closed { tab }), "{why}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    stays(&mut pages, "it waits for the answer");
    pages.host_mut().answer_dialog(tab, id, false, String::new(), false);
    stays(&mut pages, "Cancel keeps it");
    pages.cdp(tab, "Page.close", json!({})).unwrap();
    let again = asked(&mut pages, tab);
    pages.host_mut().answer_dialog(tab, again, true, String::new(), false);
    until(&mut pages, "close after Leave", closed(tab));

    // Closed over its head, one that would ask is gone all the same.
    let (site, ticks) = ticking();
    let _stays = open(&mut pages, "about:blank", "1");
    let tab = open(&mut pages, &site, GUARDED);
    until(&mut pages, "tick", |_, _| {
        (ticks.load(Ordering::Relaxed) > 2).then_some(())
    });
    pages.close(tab);
    let quiet = |pages: &mut Pages, ms| {
        let (start, was) = (Instant::now(), ticks.load(Ordering::Relaxed));
        while start.elapsed() < Duration::from_millis(ms) {
            pages.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        ticks.load(Ordering::Relaxed) == was
    };
    quiet(&mut pages, 1500);
    assert!(quiet(&mut pages, 1500), "its page lives on unseen");

    pages.host_mut().shutdown_sidecar();
    drop(pages);
    let _ = std::fs::remove_dir_all(root);
}
