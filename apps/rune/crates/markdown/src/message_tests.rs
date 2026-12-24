//! Whole messages, drawn and pressed as a reader would.

use std::path::PathBuf;

use rune::{El, Runtime, Tx, col};
use ui_base::{Action, App, Part, Shown, json, offscreen};

use crate::picture::{self, Picture};
use crate::{Markdown, Paths, Reading, Whose};

/// Stands in for what a message asks of the rest of the app.
struct Hears;

#[derive(Default)]
struct Heard {
    /// What a message is given, for a scene that is only a `fn`.
    source: String,
    streaming: bool,
    opener: &'static str,
    opened: Vec<String>,
    viewed: Vec<(Vec<Shown>, usize)>,
}

impl Part for Hears {
    fn id(&self) -> &'static str {
        "hears"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let Action::ViewMedia { items, at } = action else {
            return false;
        };
        app.part_mut::<Heard>().viewed.push((items.clone(), *at));
        true
    }
}

fn message(app: &App) -> El {
    let heard = app.part::<Heard>().unwrap();
    let whose = Whose {
        cwd: Some("/repo".into()),
        local: true,
        ..Whose::default()
    };
    if heard.source.is_empty() {
        return col();
    }
    let who = heard.opener;
    let said = Markdown::new("m", heard.source.clone())
        .paths(Paths::Found)
        .whose(whose)
        .streaming(heard.streaming)
        .on_open(move |app, path, _, _| app.part_mut::<Heard>().opened.push(format!("{who} {path}")))
        .render(app);
    col().w_full().child(said)
}

fn window(source: String) -> Runtime<App> {
    let mut app = App::with_parts(&[]);
    app.use_parts(&[&Hears]);
    app.answer_with(&["read_file"], |_, args| match args["path"].as_str() {
        Some(path) if path.ends_with("run.mp4") => Ok(json!({ "kind": "video", "path": path })),
        _ => Err(json!("No such file.")),
    });
    app.part_mut::<Heard>().source = source;
    app.part_mut::<Heard>().opener = "first";
    app.stage((700.0, 500.0), message);
    let mut window = offscreen(app);
    wait(&mut window);
    window
}

fn wait(window: &mut Runtime<App>) {
    // Long enough that the next click is no double click.
    for _ in 0..10 {
        window.frame(0.1);
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dray-markdown-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A drawing `w` by `h`, as a file.
fn drawing(w: u32, h: u32) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect width="9" height="9"/></svg>"#)
}

fn size(app: &App, path: &str) -> Option<(f32, f32)> {
    match app.part::<Reading>()?.pictures.get(path) {
        Picture::Ready { size, .. } => Some(size),
        _ => None,
    }
}

#[test]
fn a_picture_is_read_again_each_time_it_comes_on_screen() {
    let dir = folder("again");
    let file = dir.join("shot.svg");
    let path = file.to_string_lossy().into_owned();
    let mut app = App::with_parts(&[]);
    app.answers(&[("read_file", json!(null))]);
    let visit = |app: &mut App| {
        picture::show(app, &path);
        picture::hide(app, &path);
        size(app, &path)
    };
    // Named before it is taken, taken, taken again, then gone.
    assert_eq!(visit(&mut app), None);
    assert!(matches!(
        app.part::<Reading>().unwrap().pictures.get(&path),
        Picture::Failed
    ));
    std::fs::write(&file, drawing(20, 10)).unwrap();
    assert_eq!(visit(&mut app), Some((20.0, 10.0)));
    std::fs::write(&file, drawing(30, 40)).unwrap();
    assert_eq!(visit(&mut app), Some((30.0, 40.0)));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(visit(&mut app), Some((30.0, 40.0)));
}

#[test]
fn a_file_off_this_machine_comes_from_its_server() {
    let mut app = App::with_parts(&[]);
    let url = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI3IiBoZWlnaHQ9IjUiPjxyZWN0IHdpZHRoPSI3IiBoZWlnaHQ9IjUiLz48L3N2Zz4=";
    app.answers(&[("read_file", json!({ "kind": "image", "dataUrl": url }))]);
    picture::show(&mut app, "/far/away.svg");
    assert_eq!(size(&app, "/far/away.svg"), Some((7.0, 5.0)));
}

#[test]
fn only_a_plain_file_is_read() {
    let mut app = App::with_parts(&[]);
    app.answers(&[("read_file", json!(null))]);
    for path in ["/dev/zero", "/"] {
        picture::show(&mut app, path);
        assert_eq!(size(&app, path), None, "{path}");
    }
}

#[test]
fn a_link_opens_with_the_newest_opener() {
    let mut w = window("See [it](/repo/a.rs).".into());
    let press = |w: &mut Runtime<App>| {
        w.click("file:0:/repo/a.rs");
        wait(w);
    };
    press(&mut w);
    w.update(|app, _| app.part_mut::<Heard>().opener = "second");
    wait(&mut w);
    press(&mut w);
    let heard = w.state.part::<Heard>().unwrap();
    assert_eq!(heard.opened, ["first /repo/a.rs", "second /repo/a.rs"]);
}

#[test]
fn a_picture_opens_the_viewer_on_all_the_message_shows() {
    let dir = folder("view");
    let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
    std::fs::write(at("a.svg"), drawing(60, 40)).unwrap();
    std::fs::write(at("b.svg"), drawing(60, 40)).unwrap();
    let said = format!(
        "![b first]({b})\n\nand {} then {}\n\n![gone]({}) ![web](https://x.y/w.png) ![one]({})\n\n![two]({b})",
        at("run.mp4"),
        at("missing.mp4"),
        at("gone.svg"),
        at("a.svg"),
        b = at("b.svg"),
    );
    let mut w = window(said);
    w.click("m/picture/7");
    wait(&mut w);
    let viewed = &w.state.part::<Heard>().unwrap().viewed;
    let [(items, 4)] = viewed.as_slice() else {
        panic!("{viewed:?}")
    };
    let names: Vec<_> = items.iter().map(|s| (s.name.as_str(), s.video)).collect();
    assert_eq!(
        names,
        [
            ("b.svg", false),
            ("run.mp4", true),
            ("web", false),
            ("a.svg", false),
            ("b.svg", false)
        ]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_fold_opens_and_stays_open_out_of_sight() {
    let mut w = window("<details><summary>More</summary>\n\n```\nhidden\n```\n\n</details>".into());
    assert!(w.find("m/2/copy").is_none());
    w.click("m/1/summary");
    wait(&mut w);
    assert!(w.find("m/2/copy").is_some());
    let said = std::mem::take(&mut w.state.part_mut::<Heard>().source);
    w.update(|_, _| {});
    wait(&mut w);
    w.state.part_mut::<Heard>().source = said;
    w.update(|_, _| {});
    wait(&mut w);
    assert!(w.find("m/2/copy").is_some());
}

#[test]
fn a_growing_block_keeps_its_newest_line_in_view() {
    let mut w = window("```ts\nline 0\n".into());
    w.state.part_mut::<Heard>().streaming = true;
    let mut grow = |to: usize| {
        let lines: String = (0..to).map(|n| format!("line {n}\n")).collect();
        w.state.part_mut::<Heard>().source = format!("```ts\n{lines}");
        w.update(|_, _| {});
        wait(&mut w);
        w.scroll_offset_f64("m/1/scroll").map_or(0.0, |(_, y)| y)
    };
    assert_eq!(grow(10), 0.0);
    let (past, further) = (grow(25), grow(40));
    assert!(past > 0.0 && further > past, "{past} {further}");
}
