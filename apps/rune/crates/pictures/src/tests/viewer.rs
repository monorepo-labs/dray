use super::*;
use crate::Picture;
use crate::load::tests::{fixture, reply};
use crate::load::{mount, shown, unmount};

fn items(names: &[&str]) -> Vec<Media> {
    let one = |name: &&str| match name.ends_with(".mp4") {
        true => Media::Video(fixture(name)),
        false => Media::Picture(Picture::file(fixture(name))),
    };
    names.iter().map(one).collect()
}

fn state(app: &App) -> &Viewer {
    &app.part::<Pictures>().unwrap().viewer
}

fn loaded(app: &App, name: &str) -> bool {
    shown(app, &fixture(name)).image.is_some()
}

/// `parts/media` steps, going round at either end, and says where it is now.
#[test]
fn goes_where_the_reader_steps_to() {
    let mut app = App::bare();
    Viewer::open(&mut app, items(&["wide.png", "late.mp4", "tall.png"]), 0, "open/a");
    let mut step = |name: &str| {
        let to = Action::Viewer(Some(fixture(name)));
        assert!(PictureViewer.act(&to, &mut app, &mut Tx::default()));
        state(&app).at
    };
    assert_eq!([step("tall.png"), step("late.mp4"), step("none.png")], [2, 1, 1]);
    assert!(PictureViewer.act(&Action::Viewer(None), &mut app, &mut Tx::default()));
    assert!(!state(&app).open);
    assert!(!PictureViewer.act(&Action::Viewer(None), &mut app, &mut Tx::default()));
}

#[test]
fn it_is_drawn_over_the_window_while_open() {
    struct Probe;
    impl Part for Probe {
        fn id(&self) -> &'static str {
            "media"
        }
        fn draw(&self, place: Place, _: &App) -> Option<El> {
            let Place::Viewer(items, at) = place else { return None };
            let names: Vec<_> = items.iter().map(|i| (i.name.as_str(), i.video)).collect();
            assert_eq!((names, at), (vec![("wide.png", false), ("late.mp4", true)], 1));
            Some(rune::el())
        }
    }
    let mut app = App::with_parts(&[&PictureViewer, &Probe]);
    assert_eq!(app.draw_all(Place::Overlay).len(), 0);
    Viewer::open(&mut app, items(&["wide.png", "late.mp4"]), 1, "open/a");
    assert_eq!(app.draw_all(Place::Overlay).len(), 1);
}

/// One with an address is asked for by it, not by the key it is kept under.
#[test]
fn a_picture_in_the_message_is_shown_by_its_own_bytes() {
    let url = "data:image/png;base64,aGk=";
    let shown = Media::Picture(Picture::url(url)).shown();
    assert_eq!((shown.src.as_str(), shown.video), (url, false));
}

#[test]
fn holds_the_one_on_show_and_a_step_either_way() {
    let mut app = App::bare();
    let all = ["wide.png", "tall.png", "square.png", "banner.png", "small.png"];
    Viewer::open(&mut app, items(&all), 0, "open/a");
    let held = |app: &App| all.map(|name| loaded(app, name));
    assert_eq!(held(&app), [true, true, false, false, true]);
    Viewer::show(&mut app, &fixture("square.png"));
    assert_eq!(held(&app)[1..4], [true; 3]);
}

#[test]
fn shut_it_keeps_what_it_showed_and_gives_the_focus_back() {
    let mut app = App::bare();
    Viewer::open(&mut app, items(&["wide.png", "tall.png"]), 1, "open/a");
    let mut tx = Tx::default();
    Viewer::close(&mut app, &mut tx);
    let viewer = state(&app);
    let kept = &app.part::<Pictures>().unwrap().kept["viewer"];
    assert!(!viewer.open);
    assert_eq!((viewer.at, viewer.items.len()), (1, 2));
    assert!(kept.is_empty());
    assert!(loaded(&app, "tall.png"), "it is still there to fade out");
}

#[test]
fn a_messages_viewer_leaves_out_a_picture_that_is_missing() {
    let mut app = App::bare();
    let set = MediaSet::default();
    for item in items(&["wide.png", "none.png", "tall.png"]) {
        set.add("p", item);
    }
    // It is on the page, drawn as its fallback.
    mount(
        &mut app,
        &Picture::file(fixture("none.png")),
        &copy_id("p", &fixture("none.png")),
        None,
        View::Visible,
        false,
    );
    // The place a player is given counts only what is in its list.
    let place = |at| set.shown(&app, at).map(|(items, at)| (items.len(), at));
    assert_eq!((place(0), place(1), place(2)), (Some((2, 0)), None, Some((2, 1))));
    set.open(&mut app, 1, "open/b");
    assert!(!app.part::<Pictures>().unwrap().viewer.open);
    set.open(&mut app, 2, "open/c");
    assert_eq!((state(&app).at, state(&app).items.len()), (1, 2));
}

#[test]
fn one_found_missing_while_open_goes_and_the_first_shows() {
    let mut app = App::bare();
    let set = MediaSet::default();
    for item in items(&["wide.png", "tall.png", "none.png"]) {
        set.add("p", item);
    }
    set.open(&mut app, 1, "open/b");
    // The one beside it was read, and found missing.
    let names: Vec<_> = state(&app).items.iter().map(|i| i.media.name()).collect();
    assert_eq!((names, state(&app).at), (vec!["wide.png", "tall.png"], 1));
}

/// A row of its own pictures shows a broken one as broken.
#[test]
fn a_rows_viewer_keeps_a_missing_picture_in_its_place() {
    let mut app = App::bare();
    Viewer::open(&mut app, items(&["wide.png", "none.png"]), 0, "open/a");
    assert_eq!(state(&app).items.len(), 2);
}

#[test]
fn a_picture_on_the_page_too_outlives_the_viewer() {
    let mut app = App::bare();
    app.answers(&[("read_file", reply("wide.png"))]);
    let picture = Picture::file("/tmp/a.png");
    mount(&mut app, &picture, "p", None, View::Visible, false);
    Viewer::open(&mut app, vec![Media::Picture(picture.clone())], 0, "open/p");
    Viewer::close(&mut app, &mut Tx::default());
    assert!(shown(&app, "/tmp/a.png").image.is_some());
    unmount(&mut app, "p");
}

/// Its own copies are of what the page shows, which only the page asks for again.
#[test]
fn opening_it_reads_no_file_again() {
    let mut app = App::bare();
    app.answers(&[("read_file", reply("wide.png"))]);
    let picture = Picture::file("/tmp/a.png");
    mount(&mut app, &picture, "p", None, View::Visible, false);
    let before = shown(&app, "/tmp/a.png").size;
    app.answers(&[("read_file", reply("tall.png"))]);
    Viewer::open(&mut app, vec![Media::Picture(picture)], 0, "open/p");
    assert_eq!(shown(&app, "/tmp/a.png").size, before);
}
