use rune::{Align, Color, Runtime, SpanBox, TextStyle, Tx, col};
use ui_base::{App, offscreen};

use super::cuts;
use crate::Markdown;
use crate::run::{Ink, Run, Underline};

const FONT: TextStyle = TextStyle {
    line_height: 24.0,
    ..TextStyle::new(15.0, 400.0)
};

/// A paragraph of `n` sentences with everything in it that takes room or stands
/// for something else, `ends` having some end their line.
fn paragraph(n: usize, ends: bool) -> Run {
    let ink = Ink::new(FONT, Color::BLACK);
    let mut run = Run::default();
    for i in 0..n {
        run.push(&format!("Sentence {i} reads each file and "), &ink);
        let from = run.at();
        run.push(&format!("run_{i}(a, b)"), &Ink { mono: true, ..ink });
        run.boxed(from, SpanBox::new().pad(6.0));
        run.push(" 写下它找到的内容, ", &Ink { weight: 600.0, ..ink });
        let from = run.at();
        run.push("https://example.com/a/very/long/address", &Ink { breaks: true, ..ink });
        run.link(from, "url:x".into(), None, Underline::Always(Color::BLACK));
        let from = run.at();
        run.push(" @src/lib/deep/file.rs", &ink);
        run.face(from + 1, "@file.rs".into());
        run.push(" too.", &ink);
        match ends && i % 7 == 3 {
            true => run.line_break(),
            false => run.push("\n", &ink),
        }
    }
    run
}

#[test]
fn a_paragraph_in_pieces_stands_as_tall_as_whole() {
    for (ends, width) in [
        (false, 260.0),
        (true, 260.0),
        (false, 333.0),
        (true, 333.0),
        (false, 480.0),
        (true, 720.0),
    ] {
        let mut app = App::with_parts(&[]);
        *app.part_mut::<(bool, f32)>() = (ends, width);
        app.stage((900.0, 500.0), |app| {
            let (ends, width) = *app.part::<(bool, f32)>().unwrap();
            let set = |run: Run| run.build(FONT, Color::BLACK, Align::Start, app.look());
            let cuts = cuts(&paragraph(60, ends), FONT, width);
            assert!(cuts.len() > 1, "{cuts:?}");
            let pieces = paragraph(60, ends).cut(&cuts).into_iter();
            let pieces = pieces
                .enumerate()
                .map(|(i, (run, _))| set(run).key(format!("piece{i}")));
            col()
                .child(set(paragraph(60, ends)).w(width).key("whole"))
                .child(col().w(width).children(pieces))
        });
        let all = offscreen(app).elements();
        let tall = |key: &str| {
            let of = all
                .iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(key)));
            of.map(|e| e.rect[3]).sum::<f32>()
        };
        assert_eq!(tall("piece"), tall("whole"), "{width} wide, with ends: {ends}");
    }
}

#[test]
fn a_growing_paragraph_keeps_its_cuts() {
    let all = cuts(&paragraph(150, true), FONT, 480.0);
    for n in (1..150).step_by(4) {
        let so_far = cuts(&paragraph(n, true), FONT, 480.0);
        assert!(all.starts_with(&so_far), "{n}: {so_far:?} of {all:?}");
    }
}

#[test]
fn code_and_links_stay_in_one_piece() {
    let run = paragraph(150, false);
    for at in cuts(&run, FONT, 480.0) {
        assert!(run.parts_at(at, false), "{at}");
    }
}

#[derive(Default)]
struct Said(String, bool);

fn window(said: String, streaming: bool) -> Runtime<App> {
    let mut app = App::with_parts(&[]);
    *app.part_mut::<Said>() = Said(said, streaming);
    app.stage((600.0, 500.0), |app| {
        let Said(said, streaming) = app.part::<Said>().unwrap();
        let drawn = Markdown::new("m", said.clone()).streaming(*streaming).render(app);
        col().w_full().child(drawn)
    });
    let mut window = offscreen(app);
    for _ in 0..5 {
        window.frame(0.1);
    }
    window
}

fn words(n: usize) -> String {
    let line = |i| format!("Line {i} of what it `found_{i}` and **wrote** down\n");
    (0..n).map(line).collect()
}

/// What Ctrl+C puts on the clipboard, and whether as rich text too.
fn copy(w: &mut Runtime<App>) -> (String, bool) {
    let mods = rune::Mods {
        cmd: true,
        ctrl: cfg!(not(target_os = "macos")),
        ..Default::default()
    };
    w.key(rune::KeyEvent {
        key: rune::Key::Command('c'),
        mods,
    });
    w.frame(0.1);
    let copied = w.take_copy_request().expect("something is copied");
    let copied = copied.content();
    (copied.text().trim_end().to_string(), copied.html().is_some())
}

/// Selects everything in the message.
fn select(w: &mut Runtime<App>) -> String {
    w.update(|_, tx: &mut Tx| tx.select_all_text("m"));
    w.frame(0.1);
    selected(w)
}

fn selected(w: &mut Runtime<App>) -> String {
    let held = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let out = held.clone();
    w.update(move |_, tx: &mut Tx| {
        *out.borrow_mut() = tx.text_selection().map(|s| s.text().to_string()).unwrap_or_default()
    });
    held.take()
}

#[test]
fn a_copy_of_a_cut_paragraph_reads_as_one() {
    let mut w = window(words(400), false);
    assert!(w.find("m/t/0/1").is_some(), "it is cut");
    let plain = words(400).replace('`', "").replace("**", "").replace('\n', " ");
    select(&mut w);
    assert_eq!(copy(&mut w), (plain.trim_end().into(), false));

    // Its author's own line ends stay.
    let lines = words(400).replace('\n', "  \n");
    let mut w = window(lines, false);
    let plain = words(400).replace('`', "").replace("**", "");
    select(&mut w);
    assert_eq!(copy(&mut w), (plain.trim_end().into(), false));
}

#[test]
fn a_copy_of_a_whole_paragraph_is_rich() {
    let mut w = window("One **bold** word".into(), false);
    select(&mut w);
    assert_eq!(copy(&mut w), ("One bold word".into(), true));
}

#[test]
fn a_selection_stays_as_its_message_grows() {
    let grow = |w: &mut Runtime<App>, said: String| {
        w.update(move |app, _| app.part_mut::<Said>().0 = said);
        w.frame(0.1);
    };
    let item = |i: usize| format!("- Item {i} of it\n");
    let row = |i: usize| format!("| {i} | Row {i} of it |\n");
    let list = |n: usize| (0..n).map(item).collect::<String>();
    let table = |n: usize| format!("| # | What |\n|---|---|\n{}", (0..n).map(row).collect::<String>());
    let kinds: [&dyn Fn(usize) -> String; 3] = [&words, &list, &table];
    for of in kinds {
        let mut w = window(of(4), true);
        let all = select(&mut w);
        assert!(all.len() > 20, "{all:?}");
        // The last line is still being written, and one selected whole grows no more.
        for n in [5, 30, 33, 70, 200, 500] {
            grow(&mut w, of(n));
            assert_eq!(selected(&mut w), all, "{n}");
        }
        w.update(|app, _| app.part_mut::<Said>().1 = false);
        w.frame(0.1);
        assert_eq!(selected(&mut w), all, "landed");
    }
}
