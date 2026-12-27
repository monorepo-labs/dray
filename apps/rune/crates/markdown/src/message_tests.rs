//! Whole messages, drawn and pressed as a reader would.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{El, Runtime, Tx, col};
use ui_base::theme::ScrollBar;
use ui_base::{Action, App, Part, Shown, json, offscreen};

use crate::{Markdown, Named, Paths, Whose};

/// A drawing 7 by 5.
const DRAWING: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI3IiBoZWlnaHQ9IjUiPjxyZWN0IHdpZHRoPSI3IiBoZWlnaHQ9IjUiLz48L3N2Zz4=";
const WEB: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="7" height="5"/>"#;

/// Stands in for what a message asks of the rest of the app.
struct Hears;

#[derive(Default)]
struct Heard {
    /// What a message is given, for a scene that is only a `fn`.
    source: String,
    streaming: bool,
    /// The late screenshot is on the disk.
    taken: Arc<AtomicBool>,
    opener: &'static str,
    field: rune::TextEdit,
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
    let taken = Arc::<AtomicBool>::default();
    let late = taken.clone();
    app.answer_with(&["read_file"], move |_, args| match args["path"].as_str() {
        Some("/shots/run.mp4") => Ok(json!({ "kind": "video", "path": "/shots/run.mp4" })),
        Some("/shots/a.svg" | "/shots/b.svg") => Ok(json!({ "kind": "image", "dataUrl": DRAWING })),
        Some("/late/a.svg") if late.load(Ordering::Relaxed) => Ok(json!({ "kind": "image", "dataUrl": DRAWING })),
        _ => Err(json!("No such file.")),
    });
    ui_pictures::supply(&mut app, "https://x.y/w.png", WEB);
    app.part_mut::<Heard>().source = source;
    app.part_mut::<Heard>().taken = taken;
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

#[test]
fn a_picture_named_before_it_is_taken_shows_on_coming_back() {
    let mut w = window("Taken: ![shot](/late/a.svg) here.".into());
    assert!(w.find("m/picture/1").is_none(), "its words stand in for it");
    w.state.part_mut::<Heard>().taken.store(true, Ordering::Relaxed);
    let said = std::mem::take(&mut w.state.part_mut::<Heard>().source);
    w.update(|_, _| {});
    wait(&mut w);
    w.state.part_mut::<Heard>().source = said;
    w.update(|_, _| {});
    wait(&mut w);
    assert!(w.find("m/picture/1").is_some());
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
fn a_link_takes_the_caret_out_of_the_field_it_was_in() {
    let mut w = window("See [it](/repo/a.rs).".into());
    w.state.stage((700.0, 500.0), |app| {
        let heard = app.part::<Heard>().unwrap();
        let field = rune::text_input(&heard.field, ui_base::type_::UI);
        let field = field
            .key("field")
            .on_edit(|app: &mut App| &mut app.part_mut::<Heard>().field);
        col().w_full().child(field).child(message(app))
    });
    w.update(|_, _| {});
    wait(&mut w);
    w.update(|_, tx| tx.focus("field", false));
    wait(&mut w);
    let typing = |w: &Runtime<App>| w.elements().iter().any(|e| e.focused);
    assert!(typing(&w));
    w.click("file:0:/repo/a.rs");
    wait(&mut w);
    assert!(!typing(&w));
}

#[test]
fn a_picture_opens_the_viewer_on_all_the_message_shows() {
    let said = "![b first](/shots/b.svg)\n\nand /shots/run.mp4 then /shots/missing.mp4\n\n\
        ![gone](/shots/gone.svg) ![web](https://x.y/w.png) ![one](/shots/a.svg)\n\n![two](/shots/b.svg)";
    let mut w = window(said.into());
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

/// A pull request's panel is narrower than the chat a picture is measured for.
#[test]
fn a_web_picture_is_no_wider_than_its_message() {
    let mut app = App::with_parts(&[]);
    let wide = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="600"/>"#;
    ui_pictures::supply(&mut app, "https://x.y/wide.png", wide);
    app.stage((400.0, 500.0), |app| {
        let said = Markdown::new("m", "Before.\n\n![wide](https://x.y/wide.png)").render(app);
        col().w_full().child(said)
    });
    let mut w = offscreen(app);
    wait(&mut w);
    let [_, _, width, height] = w.presented("m/picture/1").expect("a picture").0;
    assert_eq!((width, height), (400.0, 200.0));
}

/// A pull request names a picture by a path of its author's, as the chat beside it does.
#[test]
fn a_path_on_no_web_leaves_the_file_of_that_name_alone() {
    let mut app = App::with_parts(&[]);
    app.answer_with(&["read_file"], |_, _| {
        Ok(json!({ "kind": "image", "dataUrl": DRAWING }))
    });
    app.stage((400.0, 500.0), |app| {
        let here = Whose {
            local: true,
            ..Whose::default()
        };
        let said = "![shot](/tmp/shot.png)";
        let chat = Markdown::new("chat", said).paths(Paths::Found).whose(here).render(app);
        col()
            .w_full()
            .child(chat)
            .child(Markdown::new("pull", said).render(app))
    });
    let mut w = offscreen(app);
    wait(&mut w);
    assert!(w.find("chat/picture/1").is_some());
    assert!(w.find("pull/picture/1").is_none());
}

#[test]
fn a_file_named_on_another_machine_is_asked_for_there() {
    let mut app = App::with_parts(&[]);
    app.stage((400.0, 500.0), |app| {
        let there = Whose {
            cwd: Some("dray://box/srv/dray".into()),
            local: true,
            ..Whose::default()
        };
        let said = "![a](/tmp/a.png) and ![b](out/b.png) and /tmp/c.mp4";
        let said = Markdown::new("m", said).paths(Paths::Found).whose(there);
        col().w_full().child(said.render(app))
    });
    let mut w = offscreen(app);
    wait(&mut w);
    for asked in [
        "picture/m/ask/dray://box/tmp/a.png",
        "picture/m/ask/dray://box/srv/dray/out/b.png",
        "m/film/dray://box/tmp/c.mp4",
    ] {
        assert!(w.find(asked).is_some(), "{asked}");
    }
}

/// The panel round a message takes a sideways swipe for its next tab.
#[test]
fn a_wide_block_keeps_a_sideways_wheel_and_passes_on_the_rest() {
    let mut app = App::with_parts(&[]);
    app.stage((300.0, 200.0), |app| {
        let long = "word ".repeat(60);
        let said = format!("```\n{long}\n```\n\n{}", "More.\n\n".repeat(40));
        col()
            .key("page")
            .size(300.0, 200.0)
            .scroll(rune::ScrollSpec::default())
            .on_wheel(|app: &mut App, e: rune::WheelEvent, _: &mut Tx| {
                let across = e.dx.abs() > e.dy.abs();
                if across {
                    app.part_mut::<Heard>().opened.push("swiped".into());
                }
                across
            })
            .child(Markdown::new("m", said).render(app))
    });
    let mut w = offscreen(app);
    wait(&mut w);
    let at = |w: &Runtime<App>| w.presented("m/1").expect("the block").0;
    let start = at(&w);
    let wheel = |w: &mut Runtime<App>, dx: f32, dy: f32| {
        w.wheel_event(rune::WheelEvent::new(dx, dy).at(100.0, 30.0).precise(true));
        wait(w);
    };
    wheel(&mut w, -40.0, 0.0);
    assert!(w.state.part::<Heard>().is_none_or(|h| h.opened.is_empty()));
    assert_eq!(at(&w), start);
    let moved = w.elements().into_iter().any(|e| e.rect[0] < start[0] - 20.0);
    assert!(moved, "what is in it has scrolled");
    wheel(&mut w, 0.0, -40.0);
    assert_eq!(at(&w)[1], start[1] - 40.0, "the page scrolls under it");
}

#[test]
fn a_list_numbered_past_counting_still_draws() {
    let last = i64::MAX;
    let mut w = window(format!(
        "<ol start=\"{last}\"><li>a<li>b</ol>\n\n<ol reversed><li value=\"{}\">c<li>d</ol>\n\n```\nend\n```",
        i64::MIN
    ));
    wait(&mut w);
    assert!(w.find("m/1/copy").is_some());
}

/// A page that scrolls, as a chat does, with a table at its head.
fn page_with_a_table() -> Runtime<App> {
    let mut app = App::with_parts(&[&crate::TableMenu]);
    app.stage((400.0, 300.0), |app| {
        let rows = col()
            .key("rows")
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                1,
                80.0,
                |_, _| "row".into(),
                |app: &App, _| {
                    let said = format!("More.\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n{}", "More.\n\n".repeat(40));
                    Markdown::new("m", said).render(app)
                },
            );
        let page = col().key("page").size(400.0, 300.0).scroll(rune::ScrollSpec::default());
        page.child(rows).scroll_bar_styled(app.look().scroll_bar())
    });
    let mut w = offscreen(app);
    wait(&mut w);
    w
}

#[test]
fn a_tables_menu_opens_under_a_pointer_that_came_in_one_move_and_scrolls_with_it() {
    let mut w = page_with_a_table();
    let rect = |w: &Runtime<App>, key: &str| w.presented(key).map(|(rect, _)| rect);
    let [x, y, wide, high] = rect(&w, "m/1/copy").expect("its button");
    assert_eq!(rect(&w, "m/1/formats"), None);
    w.pointer_move(x + wide / 2.0, y + high / 2.0);
    w.frame(1.0 / 60.0);
    w.frame(1.0 / 60.0);
    let menu = rect(&w, "m/1/formats").expect("its menu");
    assert_eq!(menu[1], y + high);
    w.wheel_event(
        rune::WheelEvent::new(0.0, -10.0)
            .at(x + 2.0, y + high / 2.0)
            .precise(true),
    );
    wait(&mut w);
    let moved = rect(&w, "m/1/copy").expect("its button")[1];
    assert_eq!(moved, y - 10.0);
    assert_eq!(rect(&w, "m/1/formats").expect("its menu")[1], moved + high);
    w.wheel_event(rune::WheelEvent::new(0.0, -2000.0).at(200.0, 200.0).precise(true));
    w.pointer_move(200.0, 200.0);
    wait(&mut w);
    assert_eq!(rect(&w, "m/1/formats"), None);
}

#[test]
fn a_block_makes_room_for_the_bar_under_it_only_where_it_scrolls() {
    let high = |line: String| {
        let w = window(format!("```\n{line}\n```\n"));
        w.presented("m/1").expect("the block").0[3]
    };
    assert_eq!(high("a".repeat(400)), high("a".into()) + 8.0);
}

/// What a description names at `up.test`, by what it is and is called.
fn swapped(source: &str) -> Vec<String> {
    let mut app = App::with_parts(&[&Hears]);
    app.part_mut::<Heard>().source = source.into();
    app.stage((700.0, 500.0), |app| {
        let swaps = |_: &App, key: String, of: Named| {
            let host = "https://up.test/";
            let kind = if of.picture { "picture" } else { "file" };
            let said = format!("{kind} {}: {}", of.url.strip_prefix(host)?, of.name);
            Some((rune::text(said).key(key), 100.0))
        };
        let source = app.part::<Heard>().unwrap().source.clone();
        col()
            .w_full()
            .child(Markdown::new("m", source).plain().swapping(swaps).render(app))
    });
    let mut window = offscreen(app);
    wait(&mut window);
    window.elements().into_iter().filter_map(|e| e.text).collect()
}

/// `IssuePanel.tsx`'s `ASSETS`: a picture by its words, a link by its text or address.
#[test]
fn a_caller_draws_the_ones_it_knows_on_lines_of_their_own() {
    let up = "https://up.test/a";
    assert_eq!(
        swapped(&format!(
            "See ![the **new** `panel`]({up}) and\n\n[my \\[new\\].pdf]({up} \"x\")."
        )),
        ["See", "picture a: the new panel", "and", "file a: my [new].pdf", "."]
    );
    for (source, name) in [
        (format!("[a_b &amp; d.txt]({up})"), "a_b & d.txt"),
        (format!("[the log][1]\n\n[1]: {up}"), "the log"),
        (format!("[**bold**]({up})"), up),
        (format!("[]({up})"), up),
        (format!("<{up}>"), up),
        (up.to_string(), up),
    ] {
        assert_eq!(swapped(&source), [format!("file a: {name}")], "{source}");
    }
    assert_eq!(swapped(&format!("- One [log]({up})")).last().unwrap(), "file a: log");
    assert_eq!(
        swapped(&format!("|a|\n|-|\n|![b]({up})|")).last().unwrap(),
        "picture a: b"
    );
    for code in [format!("`![a]({up})`"), format!("```md\n![a]({up})\n```")] {
        assert!(swapped(&code).iter().all(|t| !t.starts_with("picture")), "{code}");
    }
}

/// A page's own `<img>`: a line of its own, no button, no rounding or room round it.
#[test]
fn a_plain_texts_picture_stands_bare() {
    let mut app = App::with_parts(&[&Hears]);
    ui_pictures::supply(&mut app, "https://x.y/w.png", WEB);
    app.stage((700.0, 500.0), |app| {
        let said = "Before ![web](https://x.y/w.png) after.";
        col().w_full().child(Markdown::new("m", said).plain().render(app))
    });
    let mut w = offscreen(app);
    wait(&mut w);
    let all = w.elements();
    let at = |text: &str| all.iter().find(|e| e.text.as_deref() == Some(text)).unwrap().rect;
    let picture = all
        .iter()
        .find(|e| e.key.as_deref() == Some("m/picture/1"))
        .unwrap()
        .rect;
    assert_eq!(picture[2..], [7.0, 5.0]);
    assert_eq!(picture[1], at("Before")[1] + at("Before")[3]);
    assert_eq!(at("after.")[1], picture[1] + picture[3]);
    assert!(w.find("m/picture/1/save").is_none());
}
