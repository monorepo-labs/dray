//! The viewer and the player, pressed as a reader would.

use rune::{Key, KeyEvent, Mods, Runtime, Tx, col, el};
use ui_base::{Action, App, MediaItem, Place, fixture, json, snapshot};

use crate::{Media, State};

const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../desktop/demo");
const CLIP: &str = "video-thumbs/normal.mp4";

fn item(file: &str) -> MediaItem {
    MediaItem {
        src: format!("{DEMO}/{file}"),
        name: file.into(),
        video: file.ends_with(".mp4"),
    }
}

/// Two pictures round a recording.
fn three() -> Vec<MediaItem> {
    vec![
        item("bots-video/homepage.jpg"),
        item(CLIP),
        item("product-shot/bot-view.png"),
    ]
}

fn setup(app: &mut App) {
    app.use_parts(&[&Media]);
    fixture::world(app);
    app.answers(&[("read_file", json!({ "kind": "video", "path": item(CLIP).src }))]);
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

type Window = Runtime<App>;

fn wait(window: &mut Window) {
    for _ in 0..30 {
        window.frame(1.0 / 60.0);
    }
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
    let mut w = snapshot::window(openers);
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
    let mut w = snapshot::window(openers);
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
    let mut w = snapshot::window(openers);
    let press_at = |w: &mut Window, x, y| {
        w.pointer_move(x, y);
        w.pointer_down(x, y);
        w.pointer_up(x, y);
        wait(w);
    };
    click(&mut w, "three");
    for (x, y) in [(600.0, 340.0), (600.0, 750.0), (520.0, 700.0)] {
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
    let mut w = snapshot::window(openers);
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
    let mut w = snapshot::window(openers);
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
    let mut w = snapshot::window(alone);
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
    let mut w = snapshot::window(alone);
    wait(&mut w);
    click(&mut w, "Full screen");
    assert!(w.state.part::<State>().unwrap().full.is_some());
    assert_eq!(at(&w), None);
    press(&mut w, Key::Escape);
    assert!(w.state.part::<State>().unwrap().full.is_none());
}

#[test]
fn one_beside_others_opens_the_viewer_on_itself() {
    let mut w = snapshot::window(beside);
    wait(&mut w);
    click(&mut w, "play");
    click(&mut w, "Full screen");
    assert_eq!(at(&w), Some(1));
    assert_eq!(plays(&w, &inline()), Some(false), "paused behind it");
    assert!(w.state.part::<State>().unwrap().full.is_none());
}

#[test]
fn a_path_that_holds_no_video_draws_nothing() {
    let mut w = snapshot::window(|app| {
        alone(app);
        app.answers(&[("read_file", json!({ "kind": "text", "path": "/a.mp4" }))]);
    });
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), None);
    assert!(w.find("video").is_none());
}

#[test]
fn a_seek_lands_where_the_reader_let_go() {
    let mut w = snapshot::window(alone);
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
    let mut w = snapshot::window(alone);
    wait(&mut w);
    click(&mut w, "play");
    for _ in 0..5 {
        wait(&mut w);
    }
    assert_eq!(plays(&w, &inline()), Some(false), "it ended");
    crate::clips::seek(&mut w.state, &inline(), 0.5);
    wait(&mut w);
    assert_eq!(plays(&w, &inline()), Some(false));
    let (at, _) = w.state.part::<State>().unwrap().clips.times(&inline());
    assert!((at - 0.5).abs() < 0.05, "{at}");
}
