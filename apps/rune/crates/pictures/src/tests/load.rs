//! What `usePictureView` and `ProofImage` do between the budget and the page,
//! drawn by Rune's own runtime with nothing on a thread of its own.

use base64::Engine;
use rune::{Env, Runtime, col};
use ui_base::{Value, json};

use super::*;
use crate::{Media, MediaSet, proof_image};

/// A file in the folder tests take for Dray's own.
pub(crate) fn fixture(name: &str) -> String {
    format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A `read_file` reply holding fixture `name`.
pub(crate) fn reply(name: &str) -> Value {
    let bytes = std::fs::read(fixture(name)).unwrap();
    let body = base64::engine::general_purpose::STANDARD.encode(bytes);
    json!({ "kind": "image", "dataUrl": format!("data:image/png;base64,{body}") })
}

pub(crate) fn frames(rt: &mut Runtime<App>, count: usize) {
    for _ in 0..count {
        rt.frame(1.0 / 60.0);
    }
}

/// Changes the app as something arriving from the server would.
pub(crate) fn on_screen(rt: &mut Runtime<App>, change: impl FnOnce(&mut App)) {
    rt.update(|app, _| change(app));
}

impl Pictures {
    /// Has no picture read, as while a server is slow.
    pub(crate) fn hold_reads(&mut self, hold: bool) {
        self.probing = hold;
        self.held_reads = hold;
    }
}

/// Holds every read and decode back until [`let_through`].
fn hold_work(app: &mut App) {
    app.part_mut::<Pictures>().held_work = Some(VecDeque::new());
}

/// Lets what is held now finish, in turn, and says how much that was. What it
/// starts is held in its place.
fn let_through(app: &mut App) -> usize {
    let held = app.part_mut::<Pictures>().held_work.replace(VecDeque::new());
    let held = held.unwrap_or_default();
    let count = held.len();
    held.into_iter().for_each(|work| work(app));
    count
}

/// Lets everything finish, and says how much that was.
fn settle_all(app: &mut App) -> usize {
    let counts: Vec<_> = (0..20).map(|_| let_through(app)).collect();
    assert_eq!(counts.last(), Some(&0), "it never stops asking");
    counts.iter().sum()
}

fn proof(app: &App, path: String) -> rune::El {
    let missing = || Some(rune::text("gone").key("missing"));
    let drawn = proof_image(app, "p", None, &Picture::file(path), &MediaSet::default(), missing);
    col().size(600.0, 600.0).items_start().child(drawn)
}

fn run(app: App, view: fn(&App, &mut rune::Cx<App>) -> rune::El) -> Runtime<App> {
    let mut rt = Runtime::new(app, view, (600.0, 600.0), Env::new(true, 1.0));
    frames(&mut rt, 3);
    rt
}

fn size_of(rt: &Runtime<App>, key: &str) -> [f32; 2] {
    let [_, _, w, h] = rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0;
    [w.round(), h.round()]
}

#[test]
fn draws_drays_own_file_and_learns_its_size() {
    let rt = run(App::bare(), |app, _| proof(app, fixture("wide.png")));
    let key = fixture("wide.png");
    let seen = shown(&rt.state, &key);
    assert!(seen.image.is_some());
    assert_eq!(seen.size, Some(Size { w: 1600, h: 1000 }));
    // 288 of picture at 1.6, in a 1px border.
    assert_eq!(size_of(&rt, &format!("picture/p/{key}")), [463.0, 290.0]);
    assert!(!rt.state.part::<Pictures>().unwrap().cache.was_refused(&key));
}

#[test]
fn reads_any_other_file_through_the_server_and_remembers_it_was_refused() {
    let mut app = App::bare();
    app.answers(&[("read_file", reply("tall.png"))]);
    let rt = run(app, |app, _| proof(app, "/tmp/shot.png".into()));
    let seen = shown(&rt.state, "/tmp/shot.png");
    assert!(seen.image.is_some());
    assert_eq!(seen.size, Some(Size { w: 780, h: 1688 }));
    assert_eq!(rt.state.prefs.get(REFUSED_KEY), Some(&json!(["/tmp/shot.png"])));
}

#[test]
fn draws_the_fallback_where_neither_route_finds_a_picture() {
    let mut app = App::bare();
    app.answers(&[("read_file", json!({ "kind": "text", "text": "hello" }))]);
    let mut rt = run(app, |app, _| proof(app, "/tmp/notes.png".into()));
    assert!(shown(&rt.state, "/tmp/notes.png").failed);
    assert!(rt.presented("missing").is_some());
    // And stays there, asking for it no more.
    let before = version(&rt.state);
    frames(&mut rt, 10);
    assert_eq!(version(&rt.state), before);
}

#[test]
fn draws_the_fallback_for_a_file_that_is_no_picture_inside() {
    let mut app = App::bare();
    app.answers(&[("read_file", reply("broken.png"))]);
    let rt = run(app, |app, _| proof(app, fixture("broken.png")));
    assert!(shown(&rt.state, &fixture("broken.png")).failed);
    assert!(rt.presented("missing").is_some());
}

/// Agents retake `/tmp/shot.png` under one name.
#[test]
fn a_file_rewritten_since_is_drawn_afresh_on_coming_back() {
    let mut app = App::bare();
    app.answers(&[("read_file", reply("wide.png"))]);
    let picture = Picture::file("/tmp/shot.png");
    mount(&mut app, &picture, "a", None, View::Visible, true);
    assert_eq!(shown(&app, "/tmp/shot.png").size, Some(Size { w: 1600, h: 1000 }));
    unmount(&mut app, "a");
    // Kept, so a switch back paints in its first frame.
    assert!(shown(&app, "/tmp/shot.png").image.is_some());

    mount(&mut app, &picture, "a", None, View::Visible, true);
    let same = version(&app);
    unmount(&mut app, "a");
    app.answers(&[("read_file", reply("square.png"))]);
    mount(&mut app, &picture, "a", None, View::Visible, true);
    assert_eq!(shown(&app, "/tmp/shot.png").size, Some(Size { w: 900, h: 900 }));
    assert!(version(&app) > same);
}

#[test]
fn a_recheck_that_fails_leaves_the_picture_as_it_was() {
    let mut app = App::bare();
    app.answers(&[("read_file", reply("wide.png"))]);
    let picture = Picture::file("/tmp/shot.png");
    mount(&mut app, &picture, "a", None, View::Visible, true);
    unmount(&mut app, "a");
    app.answers(&[]);
    mount(&mut app, &picture, "a", None, View::Visible, true);
    let seen = shown(&app, "/tmp/shot.png");
    assert!(seen.image.is_some() && !seen.failed);
}

#[test]
fn a_missing_picture_is_asked_for_again_once_it_is_drawn_anew() {
    let mut app = App::bare();
    let picture = Picture::file("/tmp/late.png");
    mount(&mut app, &picture, "a", None, View::Visible, true);
    assert!(shown(&app, "/tmp/late.png").failed);
    unmount(&mut app, "a");
    app.answers(&[("read_file", reply("wide.png"))]);
    mount(&mut app, &picture, "a", None, View::Visible, true);
    assert!(shown(&app, "/tmp/late.png").image.is_some());
}

#[test]
fn a_picture_with_no_path_draws_from_its_address() {
    let mut app = App::bare();
    let url = reply("small.png")["dataUrl"].as_str().unwrap().to_string();
    let picture = Picture::url(&url);
    mount(&mut app, &picture, "a", None, View::Visible, true);
    let seen = shown(&app, &picture.key);
    assert!(seen.image.is_some());
    assert_eq!(seen.size, Some(Size { w: 120, h: 60 }));
    unmount(&mut app, "a");
    let broken = Picture::url("data:image/png;base64,AAAA");
    mount(&mut app, &broken, "b", None, View::Visible, true);
    assert!(shown(&app, &broken.key).failed);
}

#[test]
fn a_picture_far_off_holds_no_pixels_but_learns_its_size() {
    let mut app = App::bare();
    app.part_mut::<Pictures>()
        .roots
        .insert("chat".into(), [0.0, 0.0, 600.0, 300.0]);
    let (picture, root) = (Picture::file(fixture("wide.png")), Root::new("chat"));
    mount(&mut app, &picture, "a", Some(&root), View::Unreported, true);
    let at = |app: &mut App, y: f32| {
        laid_out(app, "a", [0.0, y, 463.0, 290.0]);
        let seen = shown(app, &picture.key);
        assert_eq!(seen.size, Some(Size { w: 1600, h: 1000 }));
        seen.image.is_some()
    };
    assert!(!at(&mut app, 2000.0));
    assert!(at(&mut app, 850.0), "near, so drawn ahead of the reader");
    assert!(at(&mut app, 100.0));
    assert!(!at(&mut app, -2000.0));
}

#[test]
fn a_scroll_that_crosses_nothing_changes_nothing() {
    let mut app = App::bare();
    app.part_mut::<Pictures>()
        .roots
        .insert("chat".into(), [0.0, 0.0, 600.0, 300.0]);
    let (picture, root) = (Picture::file(fixture("wide.png")), Root::new("chat"));
    mount(&mut app, &picture, "a", Some(&root), View::Unreported, true);
    assert!(laid_out(&mut app, "a", [0.0, 100.0, 463.0, 290.0]));
    assert!(!laid_out(&mut app, "a", [0.0, 50.0, 463.0, 290.0]));
}

#[test]
fn a_picture_just_sent_draws_from_what_the_composer_held() {
    let mut app = App::bare();
    let url = reply("small.png")["dataUrl"].as_str().unwrap().to_string();
    let typed = Picture::url(&url);
    mount(&mut app, &typed, "composer", None, View::Visible, false);
    carry(&mut app, &typed, "/home/ada/.dray/attachments/s/1.png");
    assert!(shown(&app, "/home/ada/.dray/attachments/s/1.png").image.is_some());
}

#[test]
fn a_folder_of_media_is_named_by_its_files() {
    assert_eq!(Media::Video("/a/b/run.mp4".into()).name(), "run.mp4");
    assert_eq!(Media::Picture(Picture::file("/a/b.png")).name(), "b.png");
}

/// The agent names a file, then writes it, then names it again.
#[test]
fn a_file_named_again_once_written_draws_where_it_is_named_again() {
    let mut app = App::bare();
    let picture = Picture::file("/tmp/shot.png");
    mount(&mut app, &picture, "first", None, View::Visible, true);
    assert!(shown(&app, "/tmp/shot.png").failed);
    app.answers(&[("read_file", reply("wide.png"))]);
    mount(&mut app, &picture, "again", None, View::Visible, true);
    assert!(copy_failed(&app, "first") && !copy_failed(&app, "again"));
    let seen = shown(&app, "/tmp/shot.png");
    assert!(seen.image.is_some() && !seen.failed);
}

/// The place that found the file goes, and the one that never did stays.
#[test]
fn a_picture_that_came_is_not_lost_with_the_copy_that_found_it() {
    let mut app = App::bare();
    let picture = Picture::file("/tmp/shot.png");
    mount(&mut app, &picture, "first", None, View::Visible, true);
    app.answers(&[("read_file", reply("wide.png"))]);
    mount(&mut app, &picture, "again", None, View::Visible, true);
    unmount(&mut app, "again");
    let seen = shown(&app, "/tmp/shot.png");
    assert!(seen.image.is_some() && !seen.failed);
    // Scrolled far off for long enough, it holds no pixels to say so.
    app.part_mut::<Pictures>().pic("/tmp/shot.png").image = None;
    assert!(!shown(&app, "/tmp/shot.png").failed);
}

/// A row kept by its version would go on saying there is none.
#[test]
fn the_version_moves_when_a_failed_picture_is_asked_for_again() {
    let mut app = App::bare();
    let picture = Picture::file("/tmp/gone.png");
    mount(&mut app, &picture, "a", None, View::Visible, true);
    hold_work(&mut app);
    let failed = version(&app);
    unmount(&mut app, "a");
    let left = version(&app);
    mount(&mut app, &picture, "a", None, View::Visible, true);
    assert!(failed < left && !shown(&app, "/tmp/gone.png").failed);
}

#[test]
fn a_missing_file_whose_chat_is_left_mid_read_is_asked_for_no_more() {
    let mut app = App::bare();
    let picture = Picture::file("/tmp/gone.png");
    hold_work(&mut app);
    mount(&mut app, &picture, "a", None, View::Visible, false);
    // The disk has refused it, and the server is being asked.
    assert_eq!(let_through(&mut app), 1);
    unmount(&mut app, "a");
    assert_eq!(settle_all(&mut app), 1);
}

#[test]
fn a_picture_that_failed_while_its_chat_was_away_is_asked_for_on_coming_back() {
    let mut app = App::bare();
    let picture = Picture::file("/tmp/shot.png");
    hold_work(&mut app);
    mount(&mut app, &picture, "a", None, View::Visible, false);
    let_through(&mut app);
    unmount(&mut app, "a");
    settle_all(&mut app);
    app.answers(&[("read_file", reply("wide.png"))]);
    mount(&mut app, &picture, "a", None, View::Visible, false);
    settle_all(&mut app);
    assert!(shown(&app, "/tmp/shot.png").image.is_some());
}

#[test]
fn one_that_unmounts_far_off_and_then_fails_leaves_nothing_behind() {
    let mut app = App::bare();
    let picture = Picture::url("data:image/png;base64,AAAA");
    hold_work(&mut app);
    mount(&mut app, &picture, "a", None, View::Viewing, false);
    unmount(&mut app, "a");
    settle_all(&mut app);
    assert!(app.part_mut::<Pictures>().pics.is_empty());
}

/// `joins reads of one path already running`
#[test]
fn two_copies_of_one_path_read_it_once() {
    let mut app = App::bare();
    app.answers(&[("read_file", reply("wide.png"))]);
    app.prefs.set(REFUSED_KEY, json!(["/tmp/a.png"]));
    let picture = Picture::file("/tmp/a.png");
    hold_work(&mut app);
    mount(&mut app, &picture, "a", None, View::Visible, false);
    mount(&mut app, &picture, "b", None, View::Visible, false);
    // One read, then one decode.
    assert_eq!((let_through(&mut app), settle_all(&mut app)), (1, 1));
    assert!(shown(&app, "/tmp/a.png").image.is_some());
}

/// `drops a read that lands after its picture went far`, and reads it again.
#[test]
fn a_read_that_lands_once_its_picture_is_far_is_dropped_and_asked_for_again() {
    let mut app = App::bare();
    app.answers(&[("read_file", reply("wide.png"))]);
    app.prefs.set(REFUSED_KEY, json!(["/tmp/a.png"]));
    let picture = Picture::file("/tmp/a.png");
    hold_work(&mut app);
    mount(&mut app, &picture, "a", None, View::Visible, false);
    see(&mut app, "a", View::Far);
    settle(&mut app);
    assert_eq!(settle_all(&mut app), 1);
    assert!(shown(&app, "/tmp/a.png").image.is_none());
    see(&mut app, "a", View::Visible);
    settle(&mut app);
    assert_eq!(settle_all(&mut app), 2);
    assert!(shown(&app, "/tmp/a.png").image.is_some());
}

/// `learns the nearest unknown picture first`, one at a time.
#[test]
fn sizes_are_asked_one_at_a_time() {
    let mut app = App::bare();
    let root = Root::new("chat");
    hold_work(&mut app);
    for name in ["wide.png", "tall.png", "square.png"] {
        let picture = Picture::file(fixture(name));
        mount(&mut app, &picture, name, Some(&root), View::Unreported, true);
    }
    assert_eq!([let_through(&mut app), let_through(&mut app)], [1, 1]);
    assert_eq!(settle_all(&mut app), 1);
}

#[test]
fn one_on_the_web_waits_to_be_near() {
    let mut app = App::bare();
    app.part_mut::<Pictures>()
        .roots
        .insert("chat".into(), [0.0, 0.0, 600.0, 300.0]);
    let (picture, root) = (Picture::url("https://example.invalid/a.png"), Root::new("chat"));
    hold_work(&mut app);
    mount(&mut app, &picture, "a", Some(&root), View::Unreported, true);
    let waiting = |app: &mut App| app.part_mut::<Pictures>().held_work.as_ref().unwrap().len();
    laid_out(&mut app, "a", [0.0, 2000.0, 0.0, 0.0]);
    assert_eq!(waiting(&mut app), 0);
    laid_out(&mut app, "a", [0.0, 700.0, 0.0, 0.0]);
    assert_eq!(waiting(&mut app), 1);
}

#[test]
fn a_picture_just_sent_is_still_there_on_coming_back() {
    let mut app = App::bare();
    let url = reply("small.png")["dataUrl"].as_str().unwrap().to_string();
    let typed = Picture::url(&url);
    mount(&mut app, &typed, "composer", None, View::Visible, false);
    let sent = Picture::file(fixture("small.png"));
    carry(&mut app, &typed, &sent.key);
    for _ in 0..3 {
        mount(&mut app, &sent, "row", None, View::Unreported, false);
        assert!(shown(&app, &sent.key).image.is_some());
        see(&mut app, "row", View::Visible);
        settle(&mut app);
        unmount(&mut app, "row");
        assert!(shown(&app, &sent.key).image.is_some());
    }
}

/// A full page's screenshot, longer than a texture goes.
#[test]
fn a_very_long_picture_draws() {
    let mut app = App::bare();
    let mut long = Vec::from(*b"BM");
    let (w, h) = (4u32, 9000u32);
    let len = 54 + w * h * 3;
    long.extend([len, 0, 54, 40, w, h].iter().flat_map(|n| n.to_le_bytes()));
    long.extend([1, 0, 24, 0]);
    long.extend([0; 24]);
    long.resize(len as usize, 0x80);
    let body = base64::engine::general_purpose::STANDARD.encode(long);
    let picture = Picture::url(&format!("data:image/bmp;base64,{body}"));
    mount(&mut app, &picture, "a", None, View::Visible, false);
    assert!(shown(&app, &picture.key).image.is_some());
}

/// The sides of the pixels held for `key`.
fn held(app: &App, key: &str) -> Option<[f32; 2]> {
    shown(app, key)
        .image
        .map(|image| image.size().unwrap().map(|n| n as f32))
}

#[test]
fn a_picture_is_held_little_larger_than_a_retina_screen_draws_it() {
    let key = fixture("wide.png");
    let rt = run(App::bare(), |app, _| proof(app, fixture("wide.png")));
    let [w, h] = held(&rt.state, &key).unwrap();
    assert!(w <= 1383.0 && h <= 864.0, "{w}×{h}");
    assert!(w >= 1382.0, "{w}: half as many again as such a screen has");
    assert_eq!(shown(&rt.state, &key).size, Some(Size { w: 1600, h: 1000 }));
}

#[test]
fn a_viewer_has_every_pixel_and_gives_them_back() {
    let key = fixture("wide.png");
    let mut rt = run(App::bare(), |app, _| proof(app, fixture("wide.png")));
    let (picture, id) = (Picture::file(key.as_str()), copy_id("p", &key));
    on_screen(&mut rt, |app| {
        laid_out(app, &id, [0.0, 0.0, 202.0, 127.0]);
        assert_eq!(held(app, &picture.key).unwrap()[0], 600.0);
        mount(app, &picture, "viewer", None, View::Viewing, false);
        assert_eq!(held(app, &picture.key), Some([1600.0, 1000.0]));
        unmount(app, "viewer");
        assert_eq!(held(app, &picture.key).unwrap()[0], 600.0);
    });
}

/// The small one stays up till the large one is in, so opening blanks nothing.
#[test]
fn the_pixels_held_stay_until_the_larger_ones_are_in() {
    let key = fixture("wide.png");
    let mut rt = run(App::bare(), |app, _| proof(app, fixture("wide.png")));
    let small = held(&rt.state, &key);
    let picture = Picture::file(key.as_str());
    on_screen(&mut rt, |app| {
        hold_work(app);
        mount(app, &picture, "viewer", None, View::Viewing, false);
        assert_eq!(held(app, &picture.key), small);
        settle_all(app);
        assert_eq!(held(app, &picture.key), Some([1600.0, 1000.0]));
    });
}

/// A message is one row of its chat, however many pictures it names.
#[test]
fn a_long_message_holds_the_pictures_near_the_window_alone() {
    fn message(_: &App, _: &mut rune::Cx<App>) -> rune::El {
        let room = crate::Room::Within(f32::INFINITY, 288.0);
        let near = crate::placed(
            rune::el().size(400.0, 288.0),
            "near",
            &Picture::file(fixture("wide.png")),
            room,
        );
        let far = crate::placed(
            rune::el().size(400.0, 288.0),
            "far",
            &Picture::file(fixture("tall.png")),
            room,
        );
        let asks = [fixture("wide.png"), fixture("tall.png")].map(|path| crate::ask("m", &Picture::file(path), room));
        let page = col()
            .children(asks)
            .child(near)
            .child(rune::el().h(3000.0).w(10.0))
            .child(far);
        col()
            .size(600.0, 600.0)
            .key("page")
            .scroll(rune::ScrollSpec::default())
            .child(page)
    }
    let mut rt = run(App::bare(), message);
    let (near, far) = (fixture("wide.png"), fixture("tall.png"));
    frames(&mut rt, 5);
    assert!(held(&rt.state, &near).is_some());
    assert!(held(&rt.state, &far).is_none());
    assert!(shown(&rt.state, &far).size.is_some(), "its place is known all the same");
    rt.update(|_, tx| tx.scroll_to_instant("page", 0.0, 3000.0));
    frames(&mut rt, 5);
    assert!(held(&rt.state, &far).is_some());
    assert!(held(&rt.state, &near).is_none());
}

/// Zooming in, or moving to a sharper display.
#[test]
fn a_denser_window_brings_the_pixels_it_needs() {
    let key = fixture("wide.png");
    let mut rt = run(App::bare(), |app, _| proof(app, fixture("wide.png")));
    for density in [1.0, 1.5, 2.0, 1.0] {
        on_screen(&mut rt, |app| {
            let scale = density;
            app.window.set(ui_base::WindowFacts {
                scale,
                ..app.window.get()
            });
            see_display(app);
        });
        let [_, h] = held(&rt.state, &key).unwrap();
        assert!((h - 288.0 * 1.5 * density).abs() <= 1.0, "{h} at {density}");
    }
}

#[test]
fn a_narrower_column_holds_fewer_pixels_and_a_wider_one_all_it_needs() {
    let key = fixture("wide.png");
    let mut rt = run(App::bare(), |app, _| proof(app, fixture("wide.png")));
    let id = copy_id("p", &key);
    on_screen(&mut rt, |app| {
        laid_out(app, &id, [0.0, 0.0, 202.0, 127.0]);
        assert_eq!(held(app, &key).unwrap()[0], 600.0);
        laid_out(app, &id, [0.0, 0.0, 182.0, 114.0]);
        assert_eq!(held(app, &key).unwrap()[0], 600.0, "near enough");
        laid_out(app, &id, [0.0, 0.0, 302.0, 189.0]);
        assert_eq!(held(app, &key).unwrap()[0], 900.0);
    });
}

/// Its machine may be out of reach by the time the viewer asks for all of it.
#[test]
fn a_picture_that_cannot_be_read_larger_stays_as_it_is() {
    let key = fixture("wide.png");
    let mut rt = run(App::bare(), |app, _| proof(app, fixture("wide.png")));
    let small = held(&rt.state, &key);
    let of = Picture::file(key.as_str());
    on_screen(&mut rt, |app| {
        hold_work(app);
        mount(app, &of, "viewer", None, View::Viewing, false);
        app.part_mut::<Pictures>().held_work = None;
        decoded(app, &of.key, Source::File, None);
    });
    frames(&mut rt, 3);
    let seen = shown(&rt.state, &key);
    assert!(!seen.failed);
    assert_eq!(held(&rt.state, &key), small);
}

/// How the pixels held for `key` were made.
fn pixels<'a>(app: &'a App, key: &str) -> Option<&'a Pixels> {
    app.part::<Pictures>()?.pics.get(key)?.image.as_ref()
}

fn mount_room(app: &mut App, key: &str, id: &str, room: Room, asks: bool) {
    let (probe, border) = (asks, 0.0);
    let drawing = Drawing {
        room,
        probe,
        asks,
        border,
    };
    mount_in(app, &Picture::file(key), id, None, View::Visible, drawing);
}

/// What draws it comes a frame later, and would read and decode it all again.
#[test]
fn what_asked_for_a_picture_holds_it_till_something_draws_it() {
    let mut app = App::bare();
    let (key, room) = (fixture("wide.png"), Room::Within(f32::INFINITY, 288.0));
    mount_room(&mut app, &key, "ask", room, true);
    assert!(shown(&app, &key).size.is_some());
    assert!(held(&app, &key).is_some(), "though nothing draws it yet");
    app.now += HANDS_OVER_MS;
    settle(&mut app);
    assert!(held(&app, &key).is_none(), "and nothing did");
    mount_room(&mut app, &key, "again", room, true);
    assert!(held(&app, &key).is_none(), "its size was known all along");
}

#[test]
fn a_picture_shown_small_and_large_at_once_has_smaller_copies_of_itself() {
    let mut app = App::bare();
    let key = fixture("wide.png");
    mount_room(&mut app, &key, "reply", Room::Within(f32::INFINITY, 288.0), false);
    assert!(!pixels(&app, &key).unwrap().mips);
    mount_room(&mut app, &key, "tile", Room::Square(80.0), false);
    assert!(pixels(&app, &key).unwrap().mips);
    assert_eq!(held(&app, &key).unwrap()[1], 864.0);
}

#[test]
fn an_animation_costs_the_same_whether_or_not_it_is_held() {
    let mut app = App::bare();
    let gif = std::fs::read(fixture("moves.gif")).unwrap();
    let body = base64::engine::general_purpose::STANDARD.encode(gif);
    let picture = Picture::url(&format!("data:image/gif;base64,{body}"));
    let small = Room::Square(1.0);
    let drawing = Drawing {
        room: small,
        probe: false,
        asks: false,
        border: 0.0,
    };
    mount_in(&mut app, &picture, "a", None, View::Visible, drawing);
    let price = |app: &App| {
        let p = app.part::<Pictures>().unwrap();
        drawn_size(&p.sizes, &p.pics, &p.copies, &picture.key)
    };
    let whole = shown(&app, &picture.key).size;
    assert_eq!(price(&app), whole);
    app.part_mut::<Pictures>().pic(&picture.key).image = None;
    assert_eq!(price(&app), whole);
}

#[test]
fn a_pane_being_dragged_has_pictures_decoded_once_it_stops() {
    let need = |scale: f32| Some(Need { scale, varied: false });
    let mut resizing = Resizing::default();
    assert_eq!(resizing.when(need(0.5), 1000), When::Now, "the first at once");
    assert_eq!(resizing.when(need(0.5), 1010), When::Now, "while that is on its way");
    assert_eq!(resizing.when(need(0.6), 1100), When::In(HOLDS_STILL_MS));
    assert_eq!(resizing.when(need(0.7), 1200), When::In(HOLDS_STILL_MS));
    assert_eq!(resizing.when(need(0.7), 1350), When::Then);
    assert_eq!(resizing.when(need(0.7), 1450), When::Now);
    assert_eq!(resizing.when(need(1.0), 5000), When::Now);
}

fn drawn_side(app: &App, key: &str) -> u32 {
    let (w, h) = shown(app, key).layers().expect("it is drawn").pixels.size();
    w.max(h)
}

/// The card lets go of them all with the window hidden, and one it has none of is
/// an empty box till it is decoded again.
#[test]
fn a_picture_the_graphics_card_has_none_of_is_drawn_small() {
    let key = fixture("wide.png");
    let mut rt = run(App::bare(), |app, _| proof(app, fixture("wide.png")));
    let whole = drawn_side(&rt.state, &key);
    on_screen(&mut rt, |app| {
        let before = version(app);
        app.part_mut::<Pictures>().gpu = true;
        copies(app);
        assert!(see_gpu(app));
        assert_ne!(version(app), before, "a row kept by it is drawn again");
        assert!(!see_gpu(app), "once");
    });
    assert_eq!(drawn_side(&rt.state, &key), 200);
    assert_eq!(held(&rt.state, &key).unwrap()[0] as u32, whole, "and is still held");
    on_screen(&mut rt, |app| {
        app.part_mut::<Pictures>().gpu = false;
        assert!(see_gpu(app));
    });
    assert_eq!(drawn_side(&rt.state, &key), whole);
}

#[test]
fn a_hidden_window_leaves_its_pictures_for_the_system_to_take() {
    let GpuBudget { resident, volatile } = budget(128 << 20);
    assert!(resident >= 128 << 20);
    assert_eq!(volatile, resident, "with less, the ones in view would go");
}

#[test]
fn the_picture_after_the_one_in_view_is_so_far_off_it() {
    let mut app = App::bare();
    let (key, root) = (fixture("wide.png"), Root::new("chat"));
    let within = |app: &App, off| {
        let p = app.part::<Pictures>().unwrap();
        p.copies.within(&p.roots, off).contains(&key)
    };
    mount(
        &mut app,
        &Picture::file(&key),
        "a",
        Some(&root),
        View::Unreported,
        false,
    );
    assert!(!within(&app, 1e9), "not laid out yet");
    app.part_mut::<Pictures>()
        .roots
        .insert("chat".into(), [0.0, 0.0, 600.0, 400.0]);
    laid_out(&mut app, "a", [0.0, 550.0, 200.0, 100.0]);
    assert!(!within(&app, 149.0));
    assert!(within(&app, 150.0));
    laid_out(&mut app, "a", [0.0, 350.0, 200.0, 100.0]);
    assert!(within(&app, 0.0));
}

/// Drawn, it is read again, and Rune lets go of each at once then: on and on.
#[test]
fn a_window_out_of_sight_draws_the_small_copy_alone() {
    let mut app = App::bare();
    let key = fixture("wide.png");
    mount_room(&mut app, &key, "a", Room::Within(600.0, 288.0), false);
    app.part_mut::<Pictures>().gpu = true;
    copies(&mut app);
    see_gpu(&mut app);
    let whole = |app: &App| shown(app, &key).layers().unwrap().over.is_some();
    assert!(whole(&app), "over the small one, which has it read");
    app.buried(true, &mut Tx::default());
    let before = version(&app);
    window_shown(&mut app, false);
    assert!(!whole(&app));
    assert_ne!(version(&app), before);
    app.buried(false, &mut Tx::default());
    assert!(whole(&app));
}

/// Not the small copy, which can be seen to turn sharp.
#[test]
fn what_was_in_view_comes_back_whole() {
    let mut app = App::bare();
    let (seen, below, root) = (fixture("wide.png"), fixture("square.png"), Root::new("chat"));
    for (key, id, y) in [(&seen, "a", 0.0), (&below, "b", 900.0)] {
        let drawing = Drawing {
            room: Room::Within(600.0, 288.0),
            probe: false,
            asks: false,
            border: 0.0,
        };
        mount_in(&mut app, &Picture::file(key), id, Some(&root), View::Visible, drawing);
        app.part_mut::<Pictures>()
            .roots
            .insert("chat".into(), [0.0, 0.0, 600.0, 400.0]);
        laid_out(&mut app, id, [0.0, y, 200.0, 100.0]);
    }
    let drawn = |app: &App, key: &str| shown(app, key).layers().map(|l| l.pixels.size().0);
    let whole = held(&app, &seen).unwrap()[0] as u32;
    assert!(whole > 200 && held(&app, &below).is_some());

    app.part_mut::<Pictures>().gpu = true;
    app.buried(true, &mut Tx::default());
    window_shown(&mut app, false);
    see_gpu(&mut app);
    assert_eq!(drawn(&app, &seen), Some(200), "nobody sees it");
    app.buried(false, &mut Tx::default());
    window_shown(&mut app, true);
    assert_eq!(drawn(&app, &seen), Some(whole));
    assert_eq!(drawn(&app, &below), Some(200), "one out of view takes no memory");

    // As once the graphics card has it.
    app.part_mut::<Pictures>().gpu = false;
    see_gpu(&mut app);
    let pics = &app.part::<Pictures>().unwrap().pics;
    assert!(pics.values().all(|pic| pic.image.as_ref().unwrap().held.is_none()));
}

/// Sent or read while nobody looks, it is as likely gone by the time somebody does.
#[test]
fn a_picture_read_while_hidden_is_held_too() {
    let mut app = App::bare();
    let (key, root) = (fixture("wide.png"), Root::new("chat"));
    app.part_mut::<Pictures>().gpu = true;
    app.buried(true, &mut Tx::default());
    window_shown(&mut app, false);
    let drawing = Drawing {
        room: Room::Within(600.0, 288.0),
        probe: false,
        asks: false,
        border: 0.0,
    };
    mount_in(&mut app, &Picture::file(&key), "a", Some(&root), View::Visible, drawing);
    app.part_mut::<Pictures>()
        .roots
        .insert("chat".into(), [0.0, 0.0, 600.0, 400.0]);
    let mut held_at = |y: f32| {
        laid_out(&mut app, "a", [0.0, y, 200.0, 100.0]);
        let pic = &app.part::<Pictures>().unwrap().pics[&key];
        let pixels = pic.image.as_ref().unwrap();
        assert!(pixels.unsure);
        pixels.held.is_some()
    };
    assert!(held_at(0.0));
    assert!(!held_at(-900.0), "the chat went on, and it is out of view");
    assert!(held_at(0.0));
}

/// All at once, those in view would wait for the rest.
#[test]
fn back_on_screen_only_pictures_near_are_asked_for() {
    let mut app = App::bare();
    let (key, root) = (fixture("wide.png"), Root::new("chat"));
    mount(&mut app, &Picture::file(&key), "a", Some(&root), View::Visible, false);
    let next = app.window.get().size.1;
    app.part_mut::<Pictures>().gpu = true;
    app.part_mut::<Pictures>()
        .roots
        .insert("chat".into(), [0.0, 0.0, 600.0, 400.0]);
    laid_out(&mut app, "a", [0.0, 0.0, 200.0, 100.0]);
    // One in view, still on its way.
    let seen = fixture("square.png");
    mount(&mut app, &Picture::file(&seen), "b", Some(&root), View::Visible, false);
    laid_out(&mut app, "b", [0.0, 0.0, 200.0, 100.0]);
    let mut asked_at = |off: f32| {
        let at = [0.0, 400.0 + off, 200.0, 100.0];
        app.part_mut::<Pictures>().copies.all.get_mut("a").unwrap().rect = Some(at);
        app.part_mut::<Pictures>().pic(&key).image.as_mut().unwrap().unsure = true;
        see_gpu(&mut app);
        !app.part::<Pictures>().unwrap().pics[&key]
            .image
            .as_ref()
            .unwrap()
            .unsure
    };
    assert!(!asked_at(next + 1.0));
    assert!(asked_at(next));
}
