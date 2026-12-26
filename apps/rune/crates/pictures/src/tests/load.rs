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
