use rune::{Env, Runtime, row};

use super::*;
use crate::Picture;
use crate::load::tests::{fixture, frames, reply};

fn list(names: &'static [&'static str]) -> App {
    let mut app = App::bare();
    app.part_mut::<Names>().0 = names;
    app
}

#[derive(Default)]
struct Names(&'static [&'static str]);

fn view(app: &App, _: &mut rune::Cx<App>) -> El {
    let names = app.part::<Names>().unwrap().0;
    row().children(names.iter().enumerate().map(|(i, name)| {
        let media = match name.ends_with(".mp4") {
            true => Media::Video(fixture(name)),
            false if name.starts_with('/') => Media::Picture(Picture::file(*name)),
            false => Media::Picture(Picture::file(fixture(name))),
        };
        small_thumb(app, &i.to_string(), &media, 24.0).0
    }))
}

fn stills(rt: &Runtime<App>) -> Vec<Option<bool>> {
    let thumbs = &rt.state.part::<Pictures>().unwrap().thumbs;
    let mut all: Vec<_> = thumbs
        .held
        .iter()
        .map(|(name, t)| (name.clone(), t.done.as_ref().map(Option::is_some)))
        .collect();
    all.sort();
    all.into_iter().map(|(_, done)| done).collect()
}

#[test]
fn makes_a_small_still_and_gives_up_on_a_file_it_cannot_read() {
    let mut rt = Runtime::new(
        list(&["broken.png", "wide.png"]),
        view,
        (200.0, 100.0),
        Env::new(true, 1.0),
    );
    frames(&mut rt, 3);
    assert_eq!(stills(&rt), [Some(false), Some(true)]);
    let thumbs = &rt.state.part::<Pictures>().unwrap().thumbs;
    let still = thumbs.held.values().find_map(|t| t.done.clone()?);
    let Some(Still::Picture(image)) = still else {
        panic!("a picture's still")
    };
    // Its short side fills 24 points of a display of two pixels a point.
    assert_eq!(image.size(), Some([77, 48]));
}

#[test]
fn a_still_goes_with_the_last_row_showing_it() {
    let mut rt = Runtime::new(
        list(&["wide.png", "wide.png"]),
        view,
        (200.0, 100.0),
        Env::new(true, 1.0),
    );
    frames(&mut rt, 3);
    assert_eq!(stills(&rt).len(), 1);
    crate::load::tests::on_screen(&mut rt, |app| app.part_mut::<Names>().0 = &["wide.png"]);
    frames(&mut rt, 30);
    assert_eq!(stills(&rt).len(), 1);
    crate::load::tests::on_screen(&mut rt, |app| app.part_mut::<Names>().0 = &[]);
    frames(&mut rt, 30);
    assert_eq!(stills(&rt).len(), 0);
}

#[test]
fn a_still_of_a_file_elsewhere_is_read_by_the_server() {
    let mut app = list(&["/tmp/shot.png"]);
    app.answers(&[("read_file", reply("wide.png"))]);
    let mut rt = Runtime::new(app, view, (200.0, 100.0), Env::new(true, 1.0));
    frames(&mut rt, 3);
    assert_eq!(stills(&rt), [Some(true)]);
}
