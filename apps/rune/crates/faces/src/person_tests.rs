use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicUsize;

use rune::{Cx, Env, Runtime, col};
use ui_theme::Palette;

use super::*;

#[test]
fn a_noreply_address_names_its_account() {
    let url = avatar_url(" 583231+octocat@users.noreply.github.com ").unwrap();
    assert_eq!(url, "https://avatars.githubusercontent.com/u/583231?s=48");
    assert_eq!(avatar_url("583231+octocat@USERS.NoReply.GitHub.com"), Some(url));
}

#[test]
fn any_other_address_goes_to_gravatar() {
    // Gravatar's own documented example.
    let hash = "84059b07d4be67b806386c0aad8070a23f18836bbaae342275dc0a83414c32ee";
    let url = format!("https://gravatar.com/avatar/{hash}?s=48&d=404");
    assert_eq!(avatar_url(" MyEmailAddress@example.com "), Some(url));
    for not_an_account in [
        "octocat@users.noreply.github.com",
        "x1+octocat@users.noreply.github.com",
        "1+@users.noreply.github.com",
        "1+a@b@users.noreply.github.com",
    ] {
        assert!(
            avatar_url(not_an_account).unwrap().contains("gravatar"),
            "{not_an_account}"
        );
    }
}

#[test]
fn no_address_has_no_picture() {
    assert_eq!(avatar_url("  "), None);
}

#[test]
fn a_picture_that_decodes_covers_and_one_that_does_not_leaves_the_initial() {
    let png = Pixels::from_rgba(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255])
        .to_png()
        .unwrap();
    let into = Pixels::new();
    show(b"not a picture".to_vec(), &into);
    assert_eq!(into.size(), (0, 0));
    show(png, &into);
    assert_eq!(into.size(), (2, 1));
}

#[test]
fn a_large_picture_is_kept_no_larger_than_a_face_is_drawn() {
    let png = Pixels::from_rgba(460, 230, vec![255; 460 * 230 * 4]).to_png().unwrap();
    let into = Pixels::new();
    show(png, &into);
    assert_eq!(into.size(), (96, 48));
}

#[test]
fn pictures_nobody_draws_are_let_go_oldest_first() {
    let mut photos = Photos::default();
    let on_screen = photos.photo("on screen");
    let name = |n: usize| format!("{n}");
    (1..HELD).for_each(|n| drop(photos.photo(&name(n))));
    photos.photo(&name(1));
    photos.photo("one more");
    assert_eq!(photos.of.len(), HELD);
    assert!(!photos.of.contains_key(&name(2)), "seen longest ago");
    assert!(photos.of.contains_key(&name(1)), "seen since");
    assert!(Rc::ptr_eq(&on_screen, &photos.photo("on screen")));
}

#[test]
fn more_faces_than_are_held_all_stay_while_on_screen() {
    let mut photos = Photos::default();
    let drawn: Vec<_> = (0..HELD + 9).map(|n| photos.photo(&format!("{n}"))).collect();
    assert_eq!(photos.of.len(), drawn.len());
    assert!(
        drawn
            .iter()
            .enumerate()
            .all(|(n, kept)| Rc::ptr_eq(kept, &photos.photo(&format!("{n}"))))
    );
}

/// A server on this machine that answers every request with `reply`, and how many it had.
fn serve(reply: Vec<u8>) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/face", listener.local_addr().unwrap());
    let had = Arc::new(AtomicUsize::new(0));
    let count = had.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let _ = stream.read(&mut [0; 2048]);
            count.fetch_add(1, Ordering::SeqCst);
            let _ = stream.write_all(&reply);
        }
    });
    (url, had)
}

fn answer(status: &str, body: &[u8]) -> Vec<u8> {
    let length = body.len();
    let head = format!("HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n");
    [head.as_bytes(), body].concat()
}

fn soon(what: &str, done: impl Fn() -> bool) {
    let since = std::time::Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(5), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct App(Vec<String>);

/// `urls` as a list too short to show the last of them.
fn window(urls: Vec<String>) -> Runtime<App> {
    fn view(App(urls): &App, _: &mut Cx<App>) -> El {
        let look = Theme::new(Palette::Default, true, false);
        let people = urls.iter().enumerate().map(|(i, url)| {
            let row = el().key(format!("{i}")).h(90.0);
            row.child(person_photo(&look, "ada", 16.0, Some(url)))
        });
        col()
            .key("list")
            .h(100.0)
            .scroll(rune::ScrollSpec::default())
            .children(people)
    }
    Runtime::new(App(urls), view, (100.0, 100.0), Env::new(true, 1.0))
}

#[test]
fn a_picture_is_asked_for_once_when_first_seen() {
    let png = Pixels::from_rgba(1, 1, vec![255, 0, 0, 255]).to_png().unwrap();
    let (seen, asked) = serve(answer("200 OK", &png));
    let (below, never) = serve(answer("200 OK", &png));
    let mut rt = window(vec![seen.clone(), String::new(), String::new(), below.clone()]);
    rt.frame(0.0);
    rt.frame(0.1);
    soon("it came", || photo(&seen).pixels.size() == (1, 1));
    rt.update(|_, _| {});
    rt.frame(0.1);
    assert_eq!((asked.load(Ordering::SeqCst), never.load(Ordering::SeqCst)), (1, 0));
    rt.wheel(50.0, 50.0, -400.0);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    soon("the last came once scrolled to", || {
        photo(&below).pixels.size() == (1, 1)
    });
}

#[test]
fn nobody_there_leaves_the_initial_and_a_lost_one_may_be_asked_again() {
    let (gone, _) = serve(answer("404 Not Found", b"nobody"));
    let (broken, had) = serve(answer("503 Busy", b""));
    let (gone_photo, lost) = (photo(&gone), photo(&broken));
    gone_photo.ask(&gone);
    lost.ask(&broken);
    soon("it was lost", || !lost.asked.load(Ordering::SeqCst));
    lost.ask(&broken);
    soon("it was asked again", || had.load(Ordering::SeqCst) == 2);
    assert_eq!(gone_photo.pixels.size(), (0, 0));
    assert!(gone_photo.asked.load(Ordering::SeqCst), "that was its answer");
}

#[test]
fn a_picture_too_large_is_dropped_though_it_named_no_length() {
    // An unnamed length ends where the connection does.
    let head = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n".to_vec();
    let (url, _) = serve([head.clone(), vec![0; MOST as usize + 1]].concat());
    let (small, _) = serve([head, b"face".to_vec()].concat());
    let asked = |url: &str| {
        let run = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        run.block_on(get(url)).unwrap()
    };
    assert!(matches!(asked(&url), Answer::Nothing));
    assert!(matches!(asked(&small), Answer::Picture(b) if b == b"face"));
}
