use rune::{Env, Runtime};

use super::*;
use crate::Pictures;
use crate::load::tests::{fixture, frames};

const ALL: [&str; 5] = ["wide.png", "tall.png", "square.png", "banner.png", "small.png"];

fn pictures(count: usize) -> Vec<Picture> {
    ALL.iter()
        .take(count)
        .map(|name| Picture::file(fixture(name)))
        .collect()
}

fn run(view: fn(&App, &mut rune::Cx<App>) -> El) -> Runtime<App> {
    let mut rt = Runtime::new(App::bare(), view, (600.0, 900.0), Env::new(true, 1.0));
    frames(&mut rt, 3);
    rt
}

fn page(e: Option<El>) -> El {
    col().size(600.0, 900.0).children(e)
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .0
        .map(f32::round)
}

fn viewer(rt: &Runtime<App>) -> &Viewer {
    &rt.state.part::<Pictures>().unwrap().viewer
}

#[test]
fn sent_pictures_are_three_squares_and_a_count_hanging_off_the_right() {
    let mut rt = run(|app, _| page(image_row(app, "s", None, &pictures(5), Side::Sent)));
    let xs = ["open/s/0", "open/s/1", "open/s/2", "open/s/more"].map(|key| rect(&rt, key));
    assert_eq!(xs[0], [262.0, 0.0, 80.0, 80.0]);
    assert_eq!(xs[3], [520.0, 0.0, 80.0, 80.0]);
    // The count opens on the first picture it stands for.
    rt.click("open/s/more");
    assert_eq!((viewer(&rt).at(), viewer(&rt).items().len()), (3, 5));
}

#[test]
fn returned_pictures_keep_their_shape_under_both_caps() {
    let mut rt = run(|app, _| page(image_row(app, "r", None, &pictures(4), Side::Returned)));
    let [_, _, w, h] = rect(&rt, "open/r/0");
    assert_eq!([w, h], [511.0, 320.0]);
    let [_, _, w, h] = rect(&rt, "open/r/1");
    assert_eq!([w, h], [149.0, 320.0]);
    assert!(rt.find_by_role("button", "+1 more image").is_ok());
    rt.click("open/r/more");
    assert_eq!(viewer(&rt).at(), 3);
}

#[test]
fn a_wide_picture_shrinks_to_its_column() {
    let rt = run(|app, _| {
        let banner = [Picture::file(fixture("banner.png"))];
        page(image_row(app, "r", None, &banner, Side::Returned))
    });
    let [x, _, w, h] = rect(&rt, "open/r/0");
    assert_eq!([x, w], [0.0, 600.0]);
    assert!((h - 107.0).abs() <= 1.0, "{h}");
}

#[test]
fn no_pictures_draw_no_row() {
    let app = App::bare();
    assert!(image_row(&app, "s", None, &[], Side::Sent).is_none());
    assert!(media_row(&app, "s", None, &[]).is_none());
}

#[test]
fn one_thing_a_stretch_made_draws_as_its_own_row_would() {
    let rt = run(|app, _| page(media_row(app, "m", None, &[Media::Picture(pictures(1).remove(0))])));
    assert_eq!(rect(&rt, "open/m/0")[3], 320.0);
}

#[test]
fn more_are_tiles_then_a_count() {
    let mut rt = run(|app, _| {
        let mut media: Vec<_> = pictures(4).into_iter().map(Media::Picture).collect();
        media.insert(1, Media::Video(fixture("late.mp4")));
        page(media_row(app, "m", None, &media))
    });
    assert_eq!(rect(&rt, "open/m/1"), [86.0, 0.0, 80.0, 80.0]);
    for name in ["Open wide.png", "Play late.mp4", "Open tall.png", "Show 2 more"] {
        assert!(rt.find_by_role("button", name).is_ok(), "{name}");
    }
    rt.click("open/m/1");
    assert_eq!(viewer(&rt).items().nth(viewer(&rt).at()).unwrap().name(), "late.mp4");
}

#[test]
fn a_messages_pictures_open_one_viewer_wherever_they_sit_in_it() {
    let mut rt = run(|app, _| {
        let (set, all) = (MediaSet::default(), pictures(3));
        let tile = |i: usize| gallery_picture(app, &format!("t{i}"), None, &all[i], &set, || None);
        let run = gallery([tile(0), tile(1)]);
        page(Some(col().w_full().items_start().child(run).child(proof_image(
            app,
            "p",
            None,
            &all[2],
            &set,
            || None,
        ))))
    });
    // 288 tall at most in a run, and 288 inside its border alone.
    assert_eq!(rect(&rt, "open/t0")[2..], [460.0, 288.0]);
    assert_eq!(rect(&rt, "open/p")[2..], [290.0, 290.0]);
    rt.click("open/p");
    assert_eq!((viewer(&rt).at(), viewer(&rt).items().len()), (2, 3));
}

/// Its size is not known yet, and nothing in the message may jump over it.
#[test]
fn a_picture_not_drawn_yet_is_in_its_messages_viewer() {
    let mut app = App::bare();
    app.part_mut::<Pictures>().hold_reads(true);
    let view = |app: &App, _: &mut rune::Cx<App>| {
        let set = MediaSet::default();
        let all = pictures(2);
        let one = |i: usize| proof_image(app, &format!("p{i}"), None, &all[i], &set, || None);
        page(Some(
            col()
                .child(one(0))
                .child(one(1))
                .child(el().key("probe").size(1.0, set.shown(app, 0).map_or(0, |(items, _)| items.len()) as f32)),
        ))
    };
    let mut rt = Runtime::new(app, view, (600.0, 900.0), Env::new(true, 1.0));
    frames(&mut rt, 3);
    assert_eq!(rect(&rt, "probe")[3], 2.0);
}

#[test]
fn words_for_a_missing_picture_sit_where_words_do() {
    let rt = run(|app, _| {
        let set = MediaSet::default();
        let broken = Picture::file(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/broken.png"));
        let words = || Some(el().key("words").size(40.0, 20.0));
        page(Some(proof_image(app, "p", None, &broken, &set, words)))
    });
    assert_eq!(rect(&rt, "words")[1], 0.0);
}

#[test]
fn a_missing_picture_with_no_words_takes_no_room() {
    let rt = run(|app, _| {
        let set = MediaSet::default();
        let broken = Picture::file(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/broken.png"));
        let tile = |id: &str, p: &Picture| gallery_picture(app, id, None, p, &set, || None);
        page(Some(gallery([tile("broken", &broken), tile("whole", &pictures(3)[2])])))
    });
    assert_eq!(rect(&rt, "open/whole")[0], 0.0);
}

#[test]
fn returned_pictures_of_different_heights_sit_middle_to_middle() {
    let rt = run(|app, _| {
        let all = pictures(5);
        page(image_row(
            app,
            "r",
            None,
            &[all[1].clone(), all[4].clone()],
            Side::Returned,
        ))
    });
    let picture = |i: usize, name: &str| rect(&rt, &format!("picture/r/{i}/{}", fixture(name)));
    let (tall, small) = (picture(0, "tall.png"), picture(1, "small.png"));
    assert_eq!((tall[3], small[1], small[3]), (320.0, 129.0, 62.0));
    // All of its height opens it, as a stretched button's does.
    assert_eq!(rect(&rt, "open/r/1")[3], 320.0);
}

#[test]
fn a_picture_drawn_while_the_viewer_is_open_joins_it() {
    struct Count(usize);
    impl Default for Count {
        fn default() -> Count {
            Count(1)
        }
    }
    let view = |app: &App, _: &mut rune::Cx<App>| {
        let (set, all) = (MediaSet::default(), pictures(3));
        let count = app.part::<Count>().map_or(1, |c| c.0);
        // The new one lands above the one on show.
        let shown = (3 - count..3).map(|i| proof_image(app, &format!("p{i}"), None, &all[i], &set, || None));
        page(Some(col().w_full().items_start().children(shown)))
    };
    let mut rt = Runtime::new(App::bare(), view, (600.0, 900.0), Env::new(true, 1.0));
    frames(&mut rt, 3);
    rt.click("open/p2");
    assert_eq!((viewer(&rt).at(), viewer(&rt).items().len()), (0, 1));
    rt.update(|app, _| app.part_mut::<Count>().0 = 2);
    frames(&mut rt, 3);
    assert_eq!((viewer(&rt).at(), viewer(&rt).items().len()), (1, 2));
}

#[test]
fn a_picture_is_called_what_its_markdown_calls_it() {
    let rt = run(|app, _| {
        let set = MediaSet::default();
        let picture = pictures(1)[0].clone().alt("The new sidebar");
        page(Some(proof_image(app, "p", None, &picture, &set, || None)))
    });
    assert!(rt.find_by_role("button", "The new sidebar").is_ok());
}
