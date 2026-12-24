//! Against a real engine, which no CI has: `engine/README.md` says how to build and run it.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ui_pages::{Chromium, Event, Pages};

struct Rig {
    pages: Pages,
    events: Vec<Event>,
    site: String,
}

impl Rig {
    fn new(root: &Path, site: &str) -> Rig {
        Rig {
            pages: Pages::new(root),
            events: Vec::new(),
            site: site.into(),
        }
    }

    fn until<T>(&mut self, what: &str, mut ready: impl FnMut(&mut Rig) -> Option<T>) -> T {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) {
            let events = self.pages.poll();
            self.events.extend(events);
            if let Some(found) = ready(self) {
                return found;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let tabs: Vec<_> = self
            .pages
            .host()
            .tabs()
            .iter()
            .map(|t| (t.id, &t.url, t.loading, &t.load_error, &t.refusal, t.residency()))
            .collect();
        panic!(
            "no {what}; {:?}, {:?}, {tabs:?}",
            self.pages.chromium(),
            self.pages.trouble()
        );
    }

    fn wait(&mut self, ms: u64) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            let events = self.pages.poll();
            self.events.extend(events);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn open(&mut self, folder: &str, path: &str) -> u64 {
        let url = format!("{}{path}", self.site);
        let tab = self.pages.open(folder, &url).unwrap();
        self.pages.show(&[tab]);
        self.pages.host_mut().embed_resize(tab, 800.0, 600.0, 1.0);
        self.loaded(tab);
        tab
    }

    fn loaded(&mut self, tab: u64) {
        self.until("loaded page", |r| {
            r.pages
                .tab(tab)
                .filter(|t| t.engine_confirmed() && !t.loading)
                .map(|_| ())
        });
    }

    fn call(&mut self, tab: u64, method: &str, params: Value) -> Result<Value, String> {
        let id = self.pages.cdp(tab, method, params)?;
        self.until(method, |r| {
            r.events.iter().find_map(|e| match e {
                Event::Answered { call, reply } if *call == id => Some(reply.clone()),
                _ => None,
            })
        })
    }

    fn eval(&mut self, tab: u64, js: &str) -> Value {
        let params = json!({ "expression": js, "returnByValue": true, "awaitPromise": true, "userGesture": true });
        self.call(tab, "Runtime.evaluate", params).unwrap()["result"]["value"].clone()
    }

    fn popup_of(&mut self, tab: u64) -> u64 {
        let found = self.until("pop-up", |r| {
            r.events
                .iter()
                .position(|e| matches!(e, Event::Opened { opener, .. } if *opener == tab))
        });
        let Event::Opened { tab, .. } = self.events.remove(found) else {
            unreachable!()
        };
        self.loaded(tab);
        tab
    }

    fn closed(&mut self, tab: u64) {
        self.until("close", |r| r.events.contains(&Event::Closed { tab }).then_some(()));
    }
}

fn site() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut line = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                reader.read_line(&mut line).unwrap();
                let path = line.split(' ').nth(1).unwrap_or("/").to_string();
                let mut header = String::new();
                while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                    header.clear();
                }
                let body = format!("<!doctype html><title>{path}</title><body style='background:#36c'>{path}");
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    origin
}

fn png_size(data: &Value) -> (u32, u32) {
    // Base64 of a PNG's first 24 bytes is its first 32 characters.
    let text = &data["data"].as_str().unwrap()[..32];
    let mut bytes = Vec::new();
    let (mut held, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
        }
    }
    let at = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
    (at(16), at(20))
}

/// One test, in order: the client's folders are the process's, and an engine takes a second.
#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_real_engine() {
    let _ = env_logger::try_init();
    let root = std::env::temp_dir().join(format!("ui-pages-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let site = site();
    let mut r = Rig::new(&root, &site);

    if std::env::var_os("OPENCODE_BROWSER_ENGINE_BIN").is_none() {
        assert_eq!(*r.pages.chromium(), Chromium::Absent);
        assert!(r.pages.open("profile-default", &site).is_err());
        r.pages.download();
        let mut seen = Vec::new();
        r.until("install", |r| {
            let now = std::mem::discriminant(r.pages.chromium());
            if !seen.contains(&now) {
                eprintln!("{}", ui_pages::describe_chromium(r.pages.chromium()));
                seen.push(now);
            }
            matches!(r.pages.chromium(), Chromium::Ready { .. }).then_some(())
        });
        assert!(seen.len() >= 2, "a download shows before it is ready");
    }
    eprintln!("{}", ui_pages::describe_chromium(r.pages.chromium()));

    eprintln!("-- a screenshot at a set size");
    let a = r.open("profile-default", "/one");
    let size = json!({ "width": 390, "height": 844, "deviceScaleFactor": 2, "mobile": false });
    r.call(a, "Emulation.setDeviceMetricsOverride", size).unwrap();
    assert_eq!(
        r.eval(a, "[innerWidth, innerHeight, devicePixelRatio].join()"),
        "390,844,2"
    );
    let shot = r.call(a, "Page.captureScreenshot", json!({ "format": "png" })).unwrap();
    assert_eq!(png_size(&shot), (780, 1688));
    r.call(a, "Emulation.clearDeviceMetricsOverride", json!({})).unwrap();
    r.until("own size", |r| (r.eval(a, "innerWidth") == 800).then_some(()));

    eprintln!("-- automation");
    r.eval(
        a,
        "document.body.innerHTML = '<input id=i>'; i.focus(); i.onkeydown = e => window.k = e.key; 1",
    );
    let down = json!({ "type": "keyDown", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13 });
    r.call(a, "Input.dispatchKeyEvent", down).unwrap();
    assert_eq!(r.eval(a, "window.k"), "Enter");
    r.call(a, "Input.insertText", json!({ "text": "typed" })).unwrap();
    assert_eq!(r.eval(a, "i.value"), "typed");
    assert!(
        r.call(a, "Page.navigate", json!({ "url": "about:blank" })).is_err(),
        "not one of ours"
    );

    eprintln!("-- zoom");
    let ratio = |r: &mut Rig| r.eval(a, "devicePixelRatio").as_f64().unwrap();
    r.pages.zoom(a, 1);
    r.until("zoom in", |r| ((ratio(r) - 1.2).abs() < 0.01).then_some(()));
    r.pages.zoom(a, 0);
    r.until("zoom reset", |r| ((ratio(r) - 1.0).abs() < 0.01).then_some(()));
    r.pages.set_zoom(a, 1.5);
    r.until("zoom to 150%", |r| ((ratio(r) - 1.5).abs() < 0.01).then_some(()));
    for _ in 0..20 {
        r.pages.zoom(a, 1);
    }
    r.until("zoom's top", |r| {
        ((ratio(r) - 1.2f64.powi(7)).abs() < 0.02).then_some(())
    });
    r.pages.zoom(a, 0);

    eprintln!("-- pop-ups keep their opener");
    r.eval(
        a,
        "window.said = []; onmessage = e => said.push(e.data); window.w = open('/two', '', 'width=300'); 1",
    );
    let b = r.popup_of(a);
    assert_eq!(r.pages.opener(b), Some(a));
    assert_eq!(r.eval(b, "location.pathname"), "/two");
    assert_eq!(r.eval(b, "opener.location.pathname"), "/one");
    r.eval(b, "opener.postMessage('hi', '*'); 1");
    r.until("message", |r| (r.eval(a, "said.join()") == "hi").then_some(()));
    assert!(
        !r.pages.can_discard(a) && !r.pages.can_discard(b),
        "either may still talk"
    );
    r.eval(a, "w.close(); 1");
    r.closed(b);
    assert_eq!(r.eval(a, "w.closed"), true);

    eprintln!("-- one that closes itself, after a click");
    r.eval(a, "said = []; window.w = open('/two', '', 'width=300'); 1");
    let d = r.popup_of(a);
    r.pages.show(&[d]);
    r.pages.host_mut().embed_resize(d, 800.0, 600.0, 1.0);
    r.eval(
        d,
        "onclick = () => { opener.postMessage('done', '*'); setTimeout(close, 300) }; 1",
    );
    for kind in ["mousePressed", "mouseReleased"] {
        let press = json!({ "type": kind, "x": 100, "y": 100, "button": "left", "clickCount": 1 });
        r.call(d, "Input.dispatchMouseEvent", press).unwrap();
    }
    r.closed(d);
    r.pages.show(&[a]);
    assert_eq!(r.eval(a, "said.join()"), "done");

    eprintln!("-- a blank pop-up, written by its opener");
    r.eval(
        a,
        "window.w = open(); w.document.write('<title>made</title>'); w.document.close(); 1",
    );
    let c = r.popup_of(a);
    assert_eq!(r.eval(c, "document.title"), "made");
    r.eval(c, "close(); 1");
    r.closed(c);

    eprintln!("-- cookies");
    r.eval(
        a,
        "document.cookie = 'kept=1; max-age=9999'; document.cookie = 'session=1'; 1",
    );
    let other = r.open("profile-work", "/one");
    assert_eq!(r.eval(other, "document.cookie"), "", "profiles stay apart");
    let same = r.open("profile-default", "/three");
    assert_eq!(r.eval(same, "document.cookie"), "kept=1; session=1", "tabs share one");

    eprintln!("-- discard and wake");
    assert!(!r.pages.discard(same), "it is on screen");
    r.pages.show(&[a]);
    r.until("discard", |r| r.pages.discard(same).then_some(()));
    assert!(!r.pages.tab(same).unwrap().has_engine_tab());
    r.pages.show(&[same]);
    r.pages.wake(same).unwrap();
    r.pages.host_mut().embed_resize(same, 800.0, 600.0, 1.0);
    r.loaded(same);
    assert_eq!(
        r.eval(same, "location.pathname + document.cookie"),
        "/threekept=1; session=1"
    );

    eprintln!("-- a profile outlives its tabs");
    assert!(r.pages.delete_profile("profile-work").is_err(), "a tab is open on it");
    for tab in [a, same, other] {
        r.pages.close(tab);
    }
    r.wait(1000);
    let again = r.open("profile-default", "/four");
    assert!(r.eval(again, "document.cookie").as_str().unwrap().contains("kept=1"));

    eprintln!("-- and its engine");
    drop(r);
    std::thread::sleep(Duration::from_secs(18));
    let mut r = Rig::new(&root, &site);
    let back = r.open("profile-default", "/five");
    assert!(r.eval(back, "document.cookie").as_str().unwrap().contains("kept=1"));
    r.pages.delete_profile("profile-work").unwrap();
    assert!(!r.pages.profile_dir("profile-work").unwrap().exists());
    assert_eq!(r.pages.trouble(), None);
    drop(r);
    let _ = std::fs::remove_dir_all(root);
}
