//! The viewer and the player, pressed as a reader would.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rune::{El, Key, KeyEvent, Mods, Runtime, Tx, col, el};
use ui_base::{Action, App, Page, Part, Picture, Place, Shown, Value, fixture, json, offscreen};

use crate::{Media, State};

const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../desktop/demo");
const CLIP: &str = "video-thumbs/normal.mp4";

fn item(file: &str) -> Shown {
    Shown {
        src: format!("{DEMO}/{file}"),
        name: file.into(),
        video: file.ends_with(".mp4"),
    }
}

/// Two pictures round a recording.
fn three() -> Vec<Shown> {
    vec![
        item("bots-video/homepage.jpg"),
        item(CLIP),
        item("product-shot/bot-view.png"),
    ]
}

fn setup(app: &mut App) {
    app.use_parts(&[&Media]);
    fixture::world(app);
    app.answer_with(&["read_file"], |_, args| Ok(file(args["path"].as_str().unwrap())));
}

/// What `read_file` says of a demo's recording or picture.
fn file(path: &str) -> Value {
    if path.ends_with(".mp4") {
        return json!({ "kind": "video", "path": path });
    }
    let body = BASE64_STANDARD.encode(std::fs::read(path).unwrap());
    json!({ "kind": "image", "dataUrl": format!("data:image/png;base64,{body}") })
}

/// A button that opens three on the first, and one that opens a lone picture.
fn openers(app: &mut App) {
    setup(app);
    app.stage((1200.0, 800.0), |_| {
        let opener = |key: &'static str, count: usize| {
            crate::button(el())
                .key(key)
                .label(key)
                .size(80.0, 40.0)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    let items = three().into_iter().take(count).collect();
                    app.act(Action::ViewMedia { items, at: 0 }, tx);
                })
        };
        col().children([opener("three", 3), opener("one", 1), opener("none", 0)])
    });
}

fn alone(app: &mut App) {
    setup(app);
    app.stage((720.0, 460.0), |app| {
        col().children(app.draw(Place::Player("m", &[item(CLIP)], 0)))
    });
}

fn beside(app: &mut App) {
    setup(app);
    app.stage((720.0, 460.0), |app| {
        col().children(app.draw(Place::Player("m", &three(), 1)))
    });
}

fn show(window: &mut Window, items: Vec<Shown>, at: usize) {
    window.update(|app, tx| app.act(Action::ViewMedia { items, at }, tx));
    wait(window);
}

type Window = Runtime<App>;

fn window(setup: fn(&mut App)) -> Window {
    let mut app = App::with_parts(&[]);
    setup(&mut app);
    let mut window = offscreen(app);
    window.frame(0.0);
    window
}

fn wait(window: &mut Window) {
    for _ in 0..30 {
        window.frame(1.0 / 60.0);
    }
}

/// Lets `seconds` of the player under `key` go by.
fn run(window: &mut Window, key: &str, seconds: f64) {
    window.update(|app, _| app.part::<State>().unwrap().clips.player(key).unwrap().run(seconds));
    wait(window);
}

fn click(window: &mut Window, key: &str) {
    window.click(key);
    wait(window);
}

fn press(window: &mut Window, key: Key) {
    window.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    wait(window);
}

fn focused(window: &Window) -> Option<String> {
    window.elements().into_iter().find(|e| e.focused)?.key
}

fn at(window: &Window) -> Option<usize> {
    window.state.part::<State>()?.viewer.as_ref().map(|v| v.at())
}

fn plays(window: &Window, key: &str) -> Option<bool> {
    Some(window.state.part::<State>()?.clips.player(key)?.is_playing())
}

fn inline() -> String {
    format!("player/m/{}", item(CLIP).src)
}

fn viewed() -> String {
    format!("viewer/{}", item(CLIP).src)
}

#[test]
fn the_arrows_step_and_wrap_and_escape_closes() {
    let mut w = window(openers);
    click(&mut w, "three");
    assert_eq!(at(&w), Some(0));
    press(&mut w, Key::Left);
    assert_eq!(at(&w), Some(2));
    press(&mut w, Key::Right);
    press(&mut w, Key::Right);
    assert_eq!(at(&w), Some(1));
    click(&mut w, "Next image");
    assert_eq!(at(&w), Some(2));
    press(&mut w, Key::Right);
    assert_eq!(at(&w), Some(0), "with a button holding the keyboard");
    press(&mut w, Key::Escape);
    assert_eq!(at(&w), None);
    assert_eq!(focused(&w).as_deref(), Some("three"), "back to what opened it");
}

#[test]
fn one_picture_has_nothing_to_step_to() {
    let mut w = window(openers);
    click(&mut w, "one");
    press(&mut w, Key::Right);
    assert_eq!(at(&w), Some(0));
    assert!(w.find("Next image").is_none());
    click(&mut w, "Close");
    assert_eq!(at(&w), None);
    click(&mut w, "none");
    assert_eq!(at(&w), None);
}

#[test]
fn only_the_backdrop_closes_it() {
    let mut w = window(openers);
    let press_at = |w: &mut Window, x, y| {
        w.pointer_move(x, y);
        w.pointer_down(x, y);
        w.pointer_up(x, y);
        wait(w);
    };
    click(&mut w, "three");
    for (x, y) in [(600.0, 340.0), (600.0, 750.0), (520.0, 700.0), (1134.0, 30.0)] {
        press_at(&mut w, x, y);
        assert!(at(&w).is_some(), "{x}, {y}");
    }
    press_at(&mut w, 100.0, 340.0);
    assert_eq!(at(&w), None, "beside the picture");
    click(&mut w, "three");
    press_at(&mut w, 600.0, 10.0);
    assert_eq!(at(&w), None, "the frame round it");
}

#[test]
fn stepping_away_stops_a_recording() {
    let mut w = window(openers);
    click(&mut w, "three");
    click(&mut w, "thumb/1");
    assert_eq!(at(&w), Some(1));
    click(&mut w, "Play");
    assert_eq!(plays(&w, &viewed()), Some(true));
    press(&mut w, Key::Right);
    assert_eq!(plays(&w, &viewed()), None);
    press(&mut w, Key::Left);
    assert_eq!(plays(&w, &viewed()), Some(false), "from its start again");
    press(&mut w, Key::Escape);
    assert_eq!(plays(&w, &viewed()), None);
}

#[test]
fn the_seek_bar_keeps_the_arrows() {
    let mut w = window(openers);
    click(&mut w, "three");
    press(&mut w, Key::Right);
    click(&mut w, "seek");
    let time = |w: &Window| w.state.part::<State>().unwrap().clips.player(&viewed()).unwrap().time();
    let before = time(&w);
    press(&mut w, Key::Right);
    assert_eq!(at(&w), Some(1));
    assert!(time(&w) > before, "{} from {before}", time(&w));
}

#[test]
fn a_press_plays_and_another_pauses() {
    let mut w = window(alone);
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), Some(false));
    assert!(w.find("play").is_some());
    click(&mut w, "play");
    assert_eq!(plays(&w, &inline()), Some(true));
    assert!(w.find("play").is_none(), "no mark over a recording that plays");
    click(&mut w, "Pause");
    assert_eq!(plays(&w, &inline()), Some(false));
}

#[test]
fn a_recording_on_its_own_fills_the_screen() {
    let mut w = window(alone);
    wait(&mut w);
    click(&mut w, "Full screen");
    assert!(w.state.part::<State>().unwrap().full.is_some());
    assert_eq!(at(&w), None);
    press(&mut w, Key::Escape);
    assert!(w.state.part::<State>().unwrap().full.is_none());
}

#[test]
fn one_beside_others_opens_the_viewer_on_itself() {
    let mut w = window(beside);
    wait(&mut w);
    click(&mut w, "play");
    click(&mut w, "Full screen");
    assert_eq!(at(&w), Some(1));
    assert_eq!(plays(&w, &inline()), Some(false), "paused behind it");
    assert!(w.state.part::<State>().unwrap().full.is_none());
}

#[test]
fn leaving_the_chat_stops_its_recordings() {
    let mut w = window(|app| {
        alone(app);
        app.stage((720.0, 460.0), |app| {
            let here = app.nav.session.as_deref() != Some("other");
            col().children(here.then(|| app.draw(Place::Player("m", &[item(CLIP)], 0))).flatten())
        });
    });
    wait(&mut w);
    click(&mut w, "play");
    w.update(|app, _| app.nav.session = Some("other".into()));
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), None);
}

#[test]
fn the_viewer_goes_with_its_chat() {
    let mut w = window(openers);
    click(&mut w, "three");
    click(&mut w, "thumb/1");
    click(&mut w, "play");
    w.update(|app, _| app.nav.page = Page::Settings);
    wait(&mut w);
    assert_eq!(at(&w), Some(1), "Settings only covers the chat");
    w.update(|app, _| app.nav.session = Some("other".into()));
    wait(&mut w);
    assert_eq!(at(&w), None);
    assert!(w.find("Close").is_none());
    assert_eq!(plays(&w, &viewed()), None);
}

#[test]
fn the_same_recording_twice_stays_up() {
    let mut w = window(openers);
    show(
        &mut w,
        vec![item(CLIP), item(CLIP), item("product-shot/bot-view.png")],
        0,
    );
    press(&mut w, Key::Right);
    assert_eq!(at(&w), Some(1));
    assert_eq!(plays(&w, &viewed()), Some(false));
}

#[test]
fn a_set_that_grows_stays_on_the_item_shown() {
    let mut w = window(openers);
    show(&mut w, three(), 1);
    click(&mut w, "play");
    let mut more = three();
    more.insert(0, item("product-shot/task-view.png"));
    show(&mut w, more, 0);
    assert_eq!(at(&w), Some(2));
    assert_eq!(plays(&w, &viewed()), Some(true), "and plays on");
    show(&mut w, vec![item("product-shot/task-view.png")], 0);
    assert_eq!(plays(&w, &viewed()), None, "its item is gone");
}

#[test]
fn what_cannot_load_is_not_one_of_the_set() {
    let mut w = window(|app| {
        setup(app);
        let good = item(CLIP).src;
        app.answer_with(&["read_file"], move |_, args| {
            if args["path"] == good.as_str() {
                Ok(json!({ "kind": "video", "path": good }))
            } else {
                Err("no such file".into())
            }
        });
        app.stage((720.0, 460.0), |app| {
            let items = [item("gone.mp4"), item(CLIP)];
            col().children((0..2).filter_map(|i| app.draw(Place::Player("m", &items, i))))
        });
    });
    wait(&mut w);
    click(&mut w, "Full screen");
    assert_eq!(at(&w), None);
    assert!(w.state.part::<State>().unwrap().full.is_some());
}

#[test]
fn a_recording_written_late_plays_on_the_next_look() {
    let mut w = window(|app| {
        alone(app);
        app.answers(&[]);
    });
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), None);
    let clip = json!({ "kind": "video", "path": item(CLIP).src });
    w.state.answers(&[("read_file", clip)]);
    crate::clips::mount(&mut w.state, &inline(), &item(CLIP).src);
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), Some(false));
}

/// As the window over a running turn draws its rows: laid out far below, and moved `up`.
fn moved_up(app: &App, up: f32) -> El {
    let player = app.draw(Place::Player("m", &[item(CLIP)], 0));
    let rows = col().absolute(0.0, 0.0).w_full().pt(3000.0).offset(0.0, -up);
    el().size(720.0, 460.0).clip_rounded(0.0).child(rows.children(player))
}

#[test]
fn a_recording_is_where_it_is_drawn_not_where_it_is_laid_out() {
    let mut w = window(|app| {
        setup(app);
        app.stage((720.0, 460.0), |app| moved_up(app, 3000.0));
    });
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), Some(false), "in view");
    let mut w = window(|app| {
        setup(app);
        app.stage((720.0, 460.0), |app| moved_up(app, 0.0));
    });
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), None, "far under it");
}

#[test]
fn a_recording_that_stopped_reading_is_asked_for_again() {
    let mut w = window(alone);
    wait(&mut w);
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let heard = asked.clone();
    w.state.answer_with(&["read_file"], move |_, args| {
        heard.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(file(args["path"].as_str().unwrap()))
    });
    let look = |w: &mut Window| {
        crate::clips::hide(&mut w.state, &inline());
        crate::clips::mount(&mut w.state, &inline(), &item(CLIP).src);
        crate::clips::laid_out(&mut w.state, &inline(), [0.0, 0.0, 600.0, 300.0], (600.0, 300.0), 1.0);
        asked.load(std::sync::atomic::Ordering::Relaxed)
    };
    assert_eq!(look(&mut w), 0, "let through once is let through");
    let clips = &w.state.part::<State>().unwrap().clips;
    clips.player(&inline()).unwrap().fail();
    assert_eq!(look(&mut w), 1, "its server may have started again");
    assert_eq!(plays(&w, &inline()), Some(false));
}

/// A white PNG, `high` pixels tall, in stored blocks.
fn tall_png(high: u32) -> Vec<u8> {
    let crc = |bytes: &[u8]| {
        !bytes.iter().fold(!0u32, |c, b| {
            (0..8).fold(c ^ u32::from(*b), |c, _| {
                if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }
            })
        })
    };
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8], data: &[u8]| {
        let body = [name, data].concat();
        png.extend(u32::try_from(data.len()).unwrap().to_be_bytes());
        png.extend(&body);
        png.extend(crc(&body).to_be_bytes());
    };
    let head = [&8u32.to_be_bytes()[..], &high.to_be_bytes(), &[8, 0, 0, 0, 0]].concat();
    chunk(b"IHDR", &head);
    let rows: Vec<u8> = (0..high)
        .flat_map(|_| [0, 255, 255, 255, 255, 255, 255, 255, 255])
        .collect();
    let mut data = vec![0x78, 0x01];
    let last = rows.len().div_ceil(65535) - 1;
    for (i, block) in rows.chunks(65535).enumerate() {
        let size = u16::try_from(block.len()).unwrap();
        data.push(u8::from(i == last));
        data.extend(size.to_le_bytes());
        data.extend((!size).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), x| {
        let a = (a + u32::from(*x)) % 65521;
        (a, (a + b) % 65521)
    });
    data.extend((b << 16 | a).to_be_bytes());
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    png
}

#[test]
fn a_page_taller_than_rune_draws_is_scaled_to_fit() {
    let png = BASE64_STANDARD.encode(tall_png(12_000));
    let mut w = window(openers);
    let page = Shown {
        src: format!("data:image/png;base64,{png}"),
        name: "page.png".into(),
        video: false,
    };
    show(&mut w, vec![page.clone()], 0);
    // 80% of the room, in its own shape.
    let [_, _, wide, tall] = drawn(&w, &page).unwrap();
    assert_eq!((tall, wide.round()), (576.0, 0.0));
}

/// Where the viewer drew `item`, once it had it.
fn drawn(window: &Window, item: &Shown) -> Option<[f32; 4]> {
    let key = format!("whole/{}", item.src);
    let all = window.elements().into_iter();
    all.filter(|e| e.key.as_ref() == Some(&key)).map(|e| e.rect).next()
}

#[test]
fn it_draws_what_the_message_read_without_reading_it_again() {
    let mut w = window(openers);
    let read = Arc::new(AtomicUsize::new(0));
    let count = read.clone();
    w.state.answer_with(&["read_file"], move |_, args| {
        count.fetch_add(1, Ordering::Relaxed);
        Ok(file(args["path"].as_str().unwrap()))
    });
    let shot = item("product-shot/bot-view.png");
    w.update(|app, _| {
        app.stage((1200.0, 800.0), |_| {
            let picture = ui_pictures::Picture::file(item("product-shot/bot-view.png").src);
            ui_pictures::watch("p", None, &picture)
        });
    });
    wait(&mut w);
    let before = read.load(Ordering::Relaxed);
    assert!(before > 0, "the message read it");
    w.update(|app, tx| {
        let items = vec![shot.clone()];
        app.act(Action::ViewMedia { items, at: 0 }, tx);
    });
    w.frame(1.0 / 60.0);
    assert!(drawn(&w, &shot).is_some(), "in its first frame");
    wait(&mut w);
    assert_eq!(read.load(Ordering::Relaxed), before);
}

#[test]
fn a_picture_on_the_web_opens_and_steps() {
    let mut w = window(openers);
    let web = |name: &str| Shown {
        src: format!("https://example.com/{name}.png"),
        name: "image".into(),
        video: false,
    };
    let set = [web("a"), web("b")];
    let bytes = std::fs::read(item("product-shot/bot-view.png").src).unwrap();
    for item in &set {
        ui_pictures::supply(&mut w.state, &item.src, &bytes);
    }
    show(&mut w, set.to_vec(), 0);
    assert!(drawn(&w, &set[0]).is_some());
    press(&mut w, Key::Right);
    assert!(drawn(&w, &set[1]).is_some());
}

#[test]
fn a_path_that_holds_no_video_draws_nothing() {
    let mut w = window(|app| {
        alone(app);
        app.answers(&[("read_file", json!({ "kind": "text", "path": "/a.mp4" }))]);
    });
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), None);
    assert!(w.find("video").is_none());
}

#[test]
fn a_file_of_sound_alone_plays_with_the_same_controls() {
    let mut w = window(|app| {
        setup(app);
        app.stage((720.0, 460.0), |app| {
            col().children(app.draw(Place::Player("m", &[item("sound.mp4")], 0)))
        });
    });
    wait(&mut w);
    let key = format!("player/m/{}", item("sound.mp4").src);
    let sounds = |w: &Window| Some(w.state.part::<State>()?.clips.player(&key)?.is_audio());
    assert_eq!(sounds(&w), Some(true));
    for control in ["play", "seek", "Full screen"] {
        assert!(w.find(control).is_some(), "{control}");
    }
    click(&mut w, "play");
    assert_eq!(plays(&w, &key), Some(true));
    run(&mut w, &key, 0.5);
    click(&mut w, "Pause");
    // Out of view it needs no player, and back in view it goes on from there.
    let laid = |w: &mut Window, y| {
        crate::clips::laid_out(&mut w.state, &key, [0.0, y, 600.0, 150.0], (600.0, 300.0), 1.0);
    };
    laid(&mut w, 9000.0);
    assert_eq!(sounds(&w), None);
    laid(&mut w, 0.0);
    assert_eq!(sounds(&w), Some(true));
    assert_eq!(w.state.part::<State>().unwrap().clips.times(&key), (0.5, 2.0));
}

#[test]
fn a_picture_this_machine_cannot_play_is_not_passed_off_as_sound() {
    let mut w = window(|app| {
        setup(app);
        app.stage((720.0, 460.0), |app| {
            col().children(app.draw(Place::Player("m", &[item("unknown.mp4")], 0)))
        });
    });
    wait(&mut w);
    assert!(w.find("video").is_none());
    let clips = &w.state.part::<State>().unwrap().clips;
    assert!(clips.broken(&item("unknown.mp4").src));
}

#[test]
fn the_viewer_says_why_a_file_shows_nothing() {
    let mut w = window(openers);
    show(&mut w, vec![item("unknown.mp4"), item(CLIP)], 0);
    wait(&mut w);
    assert!(w.find("why").is_some());
    let clips = &w.state.part::<State>().unwrap().clips;
    let key = format!("viewer/{}", item("unknown.mp4").src);
    assert_eq!(clips.refusal(&key), Some(ui_pictures::UNPLAYABLE));
    press(&mut w, Key::Right);
    wait(&mut w);
    assert!(w.find("why").is_none());
}

#[test]
fn a_thumbnail_of_sound_keeps_no_player_and_stops_waiting() {
    let mut w = window(|app| {
        setup(app);
        app.stage((200.0, 200.0), |app| {
            let thumb = app.draw(Place::Thumb(&item("sound.mp4")));
            el().size(96.0, 96.0).children(thumb)
        });
    });
    wait(&mut w);
    let clips = &w.state.part::<State>().unwrap().clips;
    let key = crate::thumb::clip_key("thumb", &item("sound.mp4").src);
    assert!(clips.player(&key).is_none());
    assert!(clips.view(&key).is_some_and(|view| view.sound));
}

#[test]
fn a_seek_lands_where_the_reader_let_go() {
    let mut w = window(alone);
    wait(&mut w);
    let times = |w: &Window| w.state.part::<State>().unwrap().clips.times(&inline());
    assert_eq!(times(&w), (0.0, 2.0));
    let bar = w.elements().into_iter().find(|e| e.key.as_deref() == Some("seek"));
    let [x, y, wide, tall] = bar.unwrap().rect;
    w.pointer_move(x + 8.0, y + tall / 2.0);
    w.pointer_down(x + 8.0, y + tall / 2.0);
    w.pointer_move(x + wide / 2.0, y + tall / 2.0);
    w.pointer_up(x + wide / 2.0, y + tall / 2.0);
    wait(&mut w);
    let (at, length) = times(&w);
    assert!((at - 1.0).abs() < 0.05, "{at}");
    assert_eq!(length, 2.0);
}

#[test]
fn a_seek_back_from_the_end_stays_paused() {
    let mut w = window(alone);
    wait(&mut w);
    click(&mut w, "play");
    run(&mut w, &inline(), 1.5);
    assert_eq!(plays(&w, &inline()), Some(true));
    run(&mut w, &inline(), 1.5);
    assert_eq!(plays(&w, &inline()), Some(false), "it ended");
    crate::clips::seek(&mut w.state, &inline(), 0.5);
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), Some(false));
    let (at, _) = w.state.part::<State>().unwrap().clips.times(&inline());
    assert!((at - 0.5).abs() < 0.05, "{at}");
}

/// Stands in for whoever keeps the viewer's place, and for the composer.
struct Host;

#[derive(Default)]
struct Hosting {
    count: usize,
    open: Option<String>,
}

impl Part for Host {
    fn id(&self) -> &'static str {
        "host"
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::Viewer(src) => app.part_mut::<Hosting>().open.clone_from(src),
            Action::FocusComposer => tx.focus("editor", false),
            _ => return false,
        }
        true
    }
}

fn hosting(app: &mut App) {
    setup(app);
    app.use_parts(&[&Media, &Host]);
    app.part_mut::<Hosting>().count = 2;
    app.stage((1200.0, 800.0), |app| {
        let tile = |key: &'static str, press: fn(&mut App, &mut Tx)| {
            crate::button(el()).key(key).label(key).size(80.0, 40.0).on_press(press)
        };
        let host = app.part::<Hosting>().unwrap();
        let set: Vec<_> = three().into_iter().take(host.count).collect();
        let at = host
            .open
            .as_ref()
            .and_then(|open| set.iter().position(|i| i.src == *open));
        col()
            .child(crate::button(el()).key("editor").label("editor").size(80.0, 40.0))
            .child(tile("open", |app, _| {
                app.part_mut::<Hosting>().open = Some(three()[0].src.clone());
            }))
            .child(tile("tray", |app, tx| {
                let of = |i: &Shown| Picture {
                    src: i.src.as_str().into(),
                    name: i.name.clone(),
                };
                let pictures = three().iter().filter(|i| !i.video).map(of).collect();
                app.act(Action::OpenPictures { pictures, at: 1 }, tx);
            }))
            .children(at.and_then(|at| app.draw(Place::Viewer(&set, at))))
    });
}

fn kept(window: &Window) -> Option<String> {
    window.state.part::<Hosting>()?.open.clone()
}

#[test]
fn whoever_draws_the_viewer_hears_where_it_is() {
    let mut w = window(hosting);
    click(&mut w, "open");
    assert_eq!(at(&w), Some(0));
    press(&mut w, Key::Right);
    assert_eq!((at(&w), kept(&w)), (Some(1), Some(three()[1].src.clone())));
    // More of them land behind it.
    w.update(|app, _| app.part_mut::<Hosting>().count = 3);
    wait(&mut w);
    assert_eq!(at(&w), Some(1));
    press(&mut w, Key::Right);
    assert_eq!((at(&w), kept(&w)), (Some(2), Some(three()[2].src.clone())));
    press(&mut w, Key::Escape);
    assert_eq!((at(&w), kept(&w)), (None, None));
    assert_eq!(focused(&w).as_deref(), Some("open"));
    // Its host going takes it down.
    click(&mut w, "open");
    assert_eq!(at(&w), Some(0));
    w.update(|app, _| app.part_mut::<Hosting>().open = None);
    wait(&mut w);
    assert_eq!(at(&w), None);
}

#[test]
fn closing_a_trays_pictures_focuses_the_composer() {
    let mut w = window(hosting);
    click(&mut w, "tray");
    assert_eq!(at(&w), Some(1));
    press(&mut w, Key::Escape);
    assert_eq!(at(&w), None);
    assert_eq!(focused(&w).as_deref(), Some("editor"));
}

/// Thirty recordings down a page, each named once.
fn page_of_thirty(app: &mut App) {
    setup(app);
    app.stage((720.0, 700.0), thirty);
}

fn thirty(app: &App) -> rune::El {
    if app.nav.session.as_deref() == Some("other") {
        return col();
    }
    let players = (0..30).map(|i| {
        let row = col().key(format!("row/{i}")).h(400.0);
        row.children(app.draw(Place::Player(&i.to_string(), &[item(CLIP)], 0)))
    });
    let page = col().key("thirty").size(720.0, 700.0);
    page.scroll(rune::ScrollSpec::default()).child(col().children(players))
}

fn nth(i: usize) -> String {
    format!("player/{i}/{}", item(CLIP).src)
}

/// How many of the page's recordings have a player, and how many a still.
fn held(w: &Window) -> (usize, usize) {
    let clips = &w.state.part::<State>().unwrap().clips;
    let views: Vec<_> = (0..30).filter_map(|i| clips.view(&nth(i))).collect();
    let count = |of: fn(&crate::clips::View) -> bool| views.iter().filter(|v| of(v)).count();
    (count(|v| v.player.is_some()), count(|v| v.still.is_some()))
}

fn scroll_to(w: &mut Window, y: f32) {
    w.update(move |_, tx| tx.scroll_to_instant("thirty", 0.0, y));
    wait(w);
    let row = w.find(&format!("row/{}", (y / 400.0) as usize)).unwrap();
    assert!((0.0..700.0).contains(&row.1), "it scrolled");
}

#[test]
fn only_what_is_on_screen_or_near_it_keeps_a_player() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let (open, _) = held(&w);
    assert!((1..=4).contains(&open), "{open} open");
    for i in 0..28 {
        scroll_to(&mut w, 400.0 * i as f32);
        let (open, _) = held(&w);
        assert!((1..=5).contains(&open), "{open} open at row {i}");
    }
    let (_, stills) = held(&w);
    assert!(stills >= 20, "{stills} stills stand in for the rest");
}

#[test]
fn one_scrolled_past_is_where_it_was_on_the_way_back() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let first = nth(0);
    w.update({
        let first = first.clone();
        move |app, _| crate::clips::seek(app, &first, 1.25)
    });
    scroll_to(&mut w, 6000.0);
    assert_eq!(plays(&w, &first), None, "its player went");
    let clips = |w: &Window| w.state.part::<State>().unwrap().clips.times(&first);
    assert_eq!(clips(&w), (1.25, 2.0), "but not its place");
    scroll_to(&mut w, 0.0);
    assert_eq!(plays(&w, &first), Some(false));
    assert_eq!(clips(&w), (1.25, 2.0));
}

#[test]
fn one_that_plays_goes_on_off_screen_and_rests_once_it_ends() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let first = nth(0);
    let press = |w: &mut Window, first: &str| {
        let first = first.to_string();
        w.update(move |app, _| crate::clips::toggle(app, &first));
    };
    press(&mut w, &first);
    scroll_to(&mut w, 6000.0);
    assert_eq!(plays(&w, &first), Some(true));
    run(&mut w, &first, 5.0);
    w.update(|app, _| crate::clips::settle(app));
    assert_eq!(plays(&w, &first), None);
    scroll_to(&mut w, 0.0);
    press(&mut w, &first);
    assert_eq!(plays(&w, &first), Some(true));
    let at = w.state.part::<State>().unwrap().clips.times(&first).0;
    assert_eq!(at, 0.0, "from its start, as one at its end does");
}

#[test]
fn leaving_a_chat_lets_go_of_what_was_scrolled_past() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    scroll_to(&mut w, 2000.0);
    scroll_to(&mut w, 6000.0);
    assert!(held(&w).1 > 0);
    w.update(|app, _| app.nav.session = Some("other".into()));
    wait(&mut w);
    assert_eq!(w.state.part::<State>().unwrap().clips.len(), 0);
}

#[test]
fn a_strip_of_recordings_keeps_stills_and_no_players() {
    let mut w = window(openers);
    let sources = ["normal", "late-start"].map(|n| item(&format!("video-thumbs/{n}.mp4")));
    show(&mut w, sources.to_vec(), 0);
    let clips = &w.state.part::<State>().unwrap().clips;
    for item in &sources {
        let view = clips.view(&crate::thumb::clip_key("strip", &item.src)).unwrap();
        assert!(view.player.is_none() && view.still.is_some());
    }
}

#[test]
fn one_that_ended_starts_over_however_often_it_was_scrolled_past() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let first = nth(0);
    let press = |w: &mut Window| {
        let first = nth(0);
        w.update(move |app, _| crate::clips::toggle(app, &first));
    };
    press(&mut w);
    run(&mut w, &first, 5.0);
    for _ in 0..2 {
        scroll_to(&mut w, 6000.0);
        assert_eq!(plays(&w, &first), None);
        scroll_to(&mut w, 0.0);
    }
    press(&mut w);
    assert_eq!(w.state.part::<State>().unwrap().clips.times(&first).0, 0.0);
}

/// Its server is gone, say.
#[test]
fn one_that_will_not_open_again_keeps_its_still() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let first = nth(0);
    scroll_to(&mut w, 6000.0);
    scroll_to(&mut w, 600.0);
    w.state.answer_with(&["read_file"], |_, _| Err("gone".into()));
    let view = |w: &Window| {
        let clips = &w.state.part::<State>().unwrap().clips;
        clips.view(&first).map(|v| (v.player.is_some(), v.still.is_some()))
    };
    crate::clips::lose(&mut w.state, &first);
    wait(&mut w);
    assert_eq!(view(&w), Some((false, true)));
    scroll_to(&mut w, 6000.0);
    w.state
        .answer_with(&["read_file"], |_, args| Ok(file(args["path"].as_str().unwrap())));
    scroll_to(&mut w, 0.0);
    assert_eq!(view(&w).map(|v| v.0), Some(true), "asked for anew on coming back");
}

#[test]
fn a_taller_window_brings_what_it_now_shows() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let fifth = nth(5);
    assert_eq!(plays(&w, &fifth), None);
    w.update(|app, _| app.stage((720.0, 1600.0), thirty));
    wait(&mut w);
    assert_eq!(plays(&w, &fifth), Some(false));
}

#[test]
fn opening_the_viewer_stops_a_recording_yet_to_open() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    scroll_to(&mut w, 6000.0);
    let first = nth(0);
    crate::clips::toggle(&mut w.state, &first);
    w.state.part_mut::<State>().clips.pause(&first);
    scroll_to(&mut w, 0.0);
    assert_eq!(plays(&w, &first), Some(false));
}

/// Flicked past, a recording has not had the time to bring a frame.
#[test]
fn one_scrolled_past_before_its_first_frame_still_brings_a_still() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let first = nth(0);
    let frame = |w: &mut Window, i: usize, framed: bool| {
        let clips = &w.state.part::<State>().unwrap().clips;
        clips.player(&nth(i)).unwrap().frame(framed);
    };
    frame(&mut w, 0, false);
    scroll_to(&mut w, 6000.0);
    assert_eq!(plays(&w, &first), Some(false), "it is waited for");
    frame(&mut w, 0, true);
    w.update(|app, _| crate::clips::settle(app));
    let clips = &w.state.part::<State>().unwrap().clips;
    let view = clips.view(&first).unwrap();
    assert!(view.player.is_none() && view.still.is_some());
}

#[test]
fn only_a_few_are_waited_for() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    for i in 0..25 {
        scroll_to(&mut w, 400.0 * i as f32);
        let clips = &w.state.part::<State>().unwrap().clips;
        (0..30)
            .filter_map(|i| clips.player(&nth(i)))
            .for_each(|p| p.frame(false));
    }
    let (open, _) = held(&w);
    assert!((6..=11).contains(&open), "{open} open");
}

/// Those there was no room to wait for open again, a few at a time.
#[test]
fn every_one_flicked_past_has_a_still_in_the_end() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let bring = |w: &mut Window, framed: bool| {
        let clips = &w.state.part::<State>().unwrap().clips;
        (0..30)
            .filter_map(|i| clips.player(&nth(i)))
            .for_each(|p| p.frame(framed));
    };
    for i in 0..25 {
        bring(&mut w, false);
        scroll_to(&mut w, 400.0 * i as f32);
    }
    bring(&mut w, true);
    let bare = |w: &Window| {
        let clips = &w.state.part::<State>().unwrap().clips;
        (0..22)
            .filter(|i| clips.view(&nth(*i)).unwrap().still.is_none())
            .count()
    };
    let (owed, before) = (bare(&w), crate::film::opened());
    w.update(|app, _| crate::clips::settle(app));
    assert_eq!(bare(&w), 0);
    let opened = crate::film::opened() - before;
    assert!((1..=owed).contains(&opened), "{opened} opened for {owed}");
    assert!(held(&w).0 <= 5);
}

#[test]
fn one_told_to_play_before_its_first_frame_plays_on_off_screen() {
    let mut w = window(page_of_thirty);
    wait(&mut w);
    let first = nth(0);
    w.update({
        let first = first.clone();
        move |app, _| crate::clips::toggle(app, &first)
    });
    for i in 0..25 {
        let clips = &w.state.part::<State>().unwrap().clips;
        (0..30)
            .filter_map(|i| clips.player(&nth(i)))
            .for_each(|p| p.frame(false));
        scroll_to(&mut w, 400.0 * i as f32);
    }
    assert_eq!(plays(&w, &first), Some(true));
}

/// Its recordings are all on the page at once, however far down.
#[test]
fn a_long_page_opens_none_it_has_not_come_near() {
    let mut w = window(page_of_thirty);
    let before = crate::film::opened();
    wait(&mut w);
    let opened = crate::film::opened() - before;
    assert!((1..=4).contains(&opened), "{opened} opened");
    assert_eq!(held(&w).1, 0);
}
