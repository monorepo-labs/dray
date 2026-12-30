//! Pages on a real engine, and a site for them to show.

#![allow(dead_code, reason = "each test uses some of it")]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ui_pages::{Event, Pages};

pub struct Rig {
    pub pages: Pages,
    pub events: Vec<Event>,
    pub site: String,
}

impl Rig {
    pub fn new(root: &Path, site: &str) -> Rig {
        Rig {
            pages: Pages::new(root),
            events: Vec::new(),
            site: site.into(),
        }
    }

    pub fn until<T>(&mut self, what: &str, mut ready: impl FnMut(&mut Rig) -> Option<T>) -> T {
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

    pub fn wait(&mut self, ms: u64) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            let events = self.pages.poll();
            self.events.extend(events);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn open(&mut self, folder: &str, path: &str) -> u64 {
        let url = format!("{}{path}", self.site);
        let tab = self.pages.open(folder, &url).unwrap();
        self.pages.show(&[tab]);
        self.pages.host_mut().embed_resize(tab, 800.0, 600.0, 1.0);
        self.loaded(tab);
        tab
    }

    pub fn loaded(&mut self, tab: u64) {
        self.until("loaded page", |r| {
            r.pages
                .tab(tab)
                .filter(|t| t.engine_confirmed() && !t.loading)
                .map(|_| ())
        });
    }

    pub fn call(&mut self, tab: u64, method: &str, params: Value) -> Result<Value, String> {
        let id = self.pages.cdp(tab, method, params)?;
        self.until(method, |r| {
            r.events.iter().find_map(|e| match e {
                Event::Answered { call, reply } if *call == id => Some(reply.clone()),
                _ => None,
            })
        })
    }

    pub fn eval(&mut self, tab: u64, js: &str) -> Value {
        let params = json!({ "expression": js, "returnByValue": true, "awaitPromise": true, "userGesture": true });
        self.call(tab, "Runtime.evaluate", params).unwrap()["result"]["value"].clone()
    }

    pub fn popup_of(&mut self, tab: u64) -> u64 {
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

    pub fn closed(&mut self, tab: u64) {
        self.until("close", |r| r.events.contains(&Event::Closed { tab }).then_some(()));
    }
}

/// A server whose every page is its own path.
pub fn site() -> String {
    site_of(|path| path.into())
}

/// A server that answers each path with what `body` makes of it.
pub fn site_of(body: fn(&str) -> String) -> String {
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
                let body = format!(
                    "<!doctype html><title>{path}</title><body style='background:#36c'>{}",
                    body(&path)
                );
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
