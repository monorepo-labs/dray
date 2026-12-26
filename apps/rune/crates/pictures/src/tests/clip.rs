//! Clips and pictures on another machine, off a `/file` route as its server gives them.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use ui_base::Value;
use ui_wire::{Address, Done, Remotes};

use super::*;
use crate::Picture;
use crate::cache::View;
use crate::load::tests::{fixture, reply};
use crate::load::{mount, shown};

/// What it was asked, in turn: a command, or a file with its span.
type Asked = Arc<Mutex<Vec<String>>>;

struct Machine {
    base: String,
    asked: Asked,
}

impl Remotes for Machine {
    fn call(&self, _: &str, _: u64, cmd: &str, _: Value, done: Done) {
        self.asked.lock().unwrap().push(cmd.into());
        done(Ok(reply("tall.png")));
    }

    fn cancel(&self, _: &str, _: u64) {}

    fn address(&self, _: &str) -> Result<Address, String> {
        Ok(Address {
            base: self.base.clone(),
            token: "t".into(),
            via: None,
        })
    }
}

/// Reaches a machine whose `/file` gives the fixtures under `/own/` and refuses the rest.
fn reach(app: &mut App) -> Asked {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let asked = reach_at(app, listener.local_addr().unwrap());
    let heard = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap().to_lowercase();
            let path = head.split([' ', '&']).nth(1).unwrap().replace("%2f", "/");
            let span = head.lines().find_map(|l| l.strip_prefix("range: ")).unwrap_or("whole");
            heard.lock().unwrap().push(span.into());
            let own = path.split_once("path=/own/").map(|(_, name)| name);
            let answer = match own.and_then(|name| {
                if name == LONG {
                    Some(long())
                } else {
                    std::fs::read(fixture(name)).ok()
                }
            }) {
                Some(body) => given(&body, span),
                None => b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_vec(),
            };
            stream.write_all(&answer).unwrap();
        }
    });
    asked
}

/// Reaches a machine at `at`, whatever it answers there.
fn reach_at(app: &mut App, at: std::net::SocketAddr) -> Asked {
    let asked = Asked::default();
    let far = Machine {
        base: format!("http://{at}"),
        asked: asked.clone(),
    };
    app.wire().reach(Arc::new(far));
    asked
}

/// A clip of several of the blocks a far file is read in.
const LONG: &str = "long.mp4";

fn long() -> Vec<u8> {
    (0..5_700_000_u32).map(|i| (i / 251) as u8 ^ i as u8).collect()
}

fn given(body: &[u8], span: &str) -> Vec<u8> {
    let len = body.len();
    let (status, body) = match span.strip_prefix("bytes=").and_then(|s| s.split_once('-')) {
        Some((first, last)) => {
            let first: usize = first.parse().unwrap();
            let last = last.parse::<usize>().unwrap().min(len - 1);
            let range = format!("206 Partial Content\r\ncontent-range: bytes {first}-{last}/{len}");
            (range, &body[first..=last])
        }
        None => ("200 OK".into(), body),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    [head.as_bytes(), body].concat()
}

fn opened(app: &mut App, path: &str) -> Result<MediaSource, String> {
    source_now(app.wire(), path, || true)
}

#[test]
fn a_clip_on_another_machine_is_read_there_as_the_player_asks() {
    let mut app = App::bare();
    let asked = reach(&mut app);
    let whole = std::fs::read(fixture("late.mp4")).unwrap();
    let Ok(MediaSource::Stream(clip)) = opened(&mut app, "dray://box/own/late.mp4") else {
        panic!("it opens");
    };
    assert_eq!((clip.len(), clip.ext()), (whole.len() as u64, "mp4"));
    let mut read = vec![0; 100];
    assert_eq!(clip.read_at(28, &mut read).unwrap(), 100);
    assert_eq!(read, whole[28..128]);
    // Cut short at its end, and nothing past it.
    let near = whole.len() as u64 - 10;
    assert_eq!(clip.read_at(near, &mut read).unwrap(), 10);
    assert_eq!(read[..10], whole[whole.len() - 10..]);
    assert_eq!(clip.read_at(whole.len() as u64, &mut read).unwrap(), 0);
    assert_eq!(asked.lock().unwrap().len(), 1, "the block it opened with had it all");
}

/// As a Mac's player reads one whose index is at its end: the first bytes, the
/// index, then the film from wherever it is played.
#[test]
fn a_long_clip_on_another_machine_is_read_from_its_end_and_its_middle() {
    let mut app = App::bare();
    let asked = reach(&mut app);
    let Ok(MediaSource::Stream(clip)) = opened(&mut app, "dray://box/own/long.mp4") else {
        panic!("it opens");
    };
    let whole = long();
    let len = whole.len() as u64;
    let read = |from: u64, count: usize| {
        let mut read = vec![0; count];
        let got = clip.read_at(from, &mut read).unwrap();
        assert!(
            read[..got] == whole[from as usize..][..got],
            "{count} bytes from {from}"
        );
        got
    };
    assert_eq!(read(0, 2), 2);
    assert_eq!(read(len - 12_000, 12_000), 12_000);
    assert_eq!(read(3_100_000, 128 << 10), 128 << 10);
    let mut at = 0;
    while at < len {
        at += read(at, 128 << 10) as u64;
    }
    assert_eq!(at, len);
    let asked = asked.lock().unwrap();
    assert!(asked.len() <= 6, "a block is asked for once: {asked:?}");
}

#[test]
fn a_clip_its_server_refuses_says_why() {
    let mut app = App::bare();
    reach(&mut app);
    assert_eq!(opened(&mut app, "dray://box/etc/late.mp4"), Err("404 Not Found".into()));
}

/// Linux's player does its own reading.
#[cfg(target_os = "linux")]
#[test]
fn a_clip_on_another_machine_is_asked_for_with_its_token_out_of_the_address() {
    let mut app = App::bare();
    reach(&mut app);
    let Ok(Clip::Request(url, token)) = clip_now(app.wire(), "dray://box/own/late.mp4", || true) else {
        panic!("it opens");
    };
    assert!(url.ends_with("/file?path=%2Fown%2Flate.mp4"), "{url}");
    assert_eq!(token, "Bearer t");
}

#[test]
fn a_read_nobody_waits_for_any_more_is_given_up() {
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut app = App::bare();
    reach_at(&mut app, silent.local_addr().unwrap());
    let since = std::time::Instant::now();
    let wanted = move || since.elapsed() < std::time::Duration::from_millis(100);
    assert!(source_now(app.wire(), "dray://box/own/late.mp4", wanted).is_err());
}

#[test]
fn a_clip_here_or_on_the_web_is_opened_where_it_is() {
    let mut app = App::bare();
    let mut open = |path: &str| opened(&mut app, path).unwrap();
    assert_eq!(open("/tmp/run.mp4"), MediaSource::File("/tmp/run.mp4".into()));
    let web = "https://drayhq.com/a.mp4";
    assert_eq!(open(web), MediaSource::Url(web.into()));
}

#[test]
fn a_picture_dray_holds_on_another_machine_comes_over_its_file_route() {
    let mut app = App::bare();
    let asked = reach(&mut app);
    let picture = Picture::file("/own/wide.png").on("box");
    mount(&mut app, &picture, "a", None, View::Visible, false);
    assert!(shown(&app, "dray://box/own/wide.png").image.is_some());
    assert_eq!(*asked.lock().unwrap(), ["whole"], "and not through `read_file`");
}

#[test]
fn any_other_picture_there_comes_through_read_file() {
    let mut app = App::bare();
    let asked = reach(&mut app);
    let picture = Picture::file("/tmp/shot.png").on("box");
    mount(&mut app, &picture, "a", None, View::Visible, false);
    assert!(shown(&app, "dray://box/tmp/shot.png").image.is_some());
    assert_eq!(*asked.lock().unwrap(), ["whole", "read_file"]);
}
