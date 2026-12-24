//! `./snap code`. `DRAY_UI_CODE_THEME=nord` draws them in another code theme.

use std::cell::RefCell;

use rune::{El, Tx, col, row, text};
use serde_json::Value;
use ui_base::{App, snapshot};
use ui_code::{
    CODE_THEME_KEY, CODE_THEMES, CodeLook, EditsOpen, FileEdit, Opened, Press, ReadRange, Sides, Way, code_view,
    diff_view, file_edits,
};

thread_local! {
    /// What the scene has unfolded, so `--script` can press things.
    static OPENED: RefCell<Opened> = RefCell::default();
    static EDITS: RefCell<EditsOpen> = RefCell::default();
}

fn main() {
    snapshot::run(&[
        ("diff-edit", |app| app.stage((752.0, 1000.0), |app| card(app, "edit"))),
        ("diff-new-file", |app| {
            app.stage((752.0, 520.0), |app| card(app, "new-file"))
        }),
        ("diff-narrow", |app| app.stage((360.0, 1100.0), |app| card(app, "edit"))),
        ("diff-split", |app| {
            warm(app);
            app.stage((752.0, 1120.0), |app| pane(app, "split", true));
        }),
        ("diff-split-open", |app| {
            warm(app);
            OPENED.with_borrow_mut(|opened| opened.press(Press::Fold(0, Way::Down)));
            app.stage((752.0, 1000.0), |app| pane(app, "split", true));
        }),
        ("diff-pane", |app| {
            warm(app);
            app.stage((752.0, 1300.0), |app| pane(app, "split", false));
        }),
        ("split-new-file", |app| {
            app.stage((752.0, 400.0), |app| pane(app, "new-file", true))
        }),
        ("long-lines", |app| app.stage((752.0, 700.0), long_lines)),
        ("read-range", |app| app.stage((752.0, 420.0), read)),
        ("codex-edits", |app| {
            EDITS.with_borrow_mut(|open| open.toggle(&edits()[0].key()));
            app.stage((752.0, 460.0), codex);
        }),
        ("themes", |app| app.stage((1180.0, 1150.0), themes)),
        ("stand-ins", |app| app.stage((752.0, 860.0), stand_ins)),
    ]);
}

/// Waits for the worker that has the long one, so its picture is of the diff.
fn warm(app: &App) {
    let before = ui_code::version();
    diff_view::<App>("diff", &look(app), &sides("split"), &Opened::default()).build();
    while ui_code::version() == before {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn scene(name: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("../fixtures/scenes.json")).unwrap();
    all[name].clone()
}

fn string(value: &Value) -> String {
    value.as_str().unwrap_or_default().into()
}

fn sides(name: &str) -> Sides {
    let scene = scene(name);
    Sides {
        path: string(&scene["path"]),
        old: scene["old"].as_str().map(Into::into),
        new: string(&scene["new"]),
    }
}

fn look(app: &App) -> CodeLook<'_> {
    let named = std::env::var("DRAY_UI_CODE_THEME").ok();
    CodeLook::new(app.look(), named.as_deref().or(app.prefs.str(CODE_THEME_KEY)))
}

fn page(app: &App) -> El {
    col()
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(12.0)
        .fill(app.look().c.background)
}

fn press(_: &mut App, press: Press, _: &mut Tx) {
    OPENED.with_borrow_mut(|opened| opened.press(press));
}

fn card(app: &App, name: &str) -> El {
    let view = OPENED.with_borrow(|opened| {
        diff_view("src/diff", &look(app), &sides(name), opened)
            .on_press(press)
            .build()
    });
    page(app).child(view)
}

fn pane(app: &App, name: &str, split: bool) -> El {
    let view = OPENED.with_borrow(|opened| {
        diff_view("src/diff", &look(app), &sides(name), opened)
            .pane(split)
            .on_press(press)
            .build()
    });
    page(app).child(view)
}

fn read(app: &App) -> El {
    let scene = scene("read");
    let range = ReadRange {
        path: string(&scene["path"]),
        text: string(&scene["text"]),
        start_line: scene["start"].as_i64().unwrap_or(1),
    };
    page(app).child(code_view("read", &look(app), &range, &Opened::default(), press))
}

/// A line past the length drawn, cut on one side and shown whole on the other,
/// a tab, and a file with no newline at its end.
fn long_lines(app: &App) -> El {
    let long = |n: usize| format!("let list = [{}];", "1234, ".repeat(n));
    let sides = Sides {
        path: "long.ts".into(),
        old: Some(format!("\tif (a) {{\n{}\n\t\treturn 1;\n}}", long(180))),
        new: format!("\tif (a) {{\n{}\n\t\treturn 2;\n}}\n", long(190)),
    };
    let view = OPENED.with_borrow(|opened| diff_view("diff", &look(app), &sides, opened).on_press(press).build());
    page(app).child(view)
}

fn edits() -> Vec<FileEdit> {
    scene("patch")
        .as_array()
        .into_iter()
        .flatten()
        .map(|edit| FileEdit {
            path: string(&edit["path"]),
            change: string(&edit["change"]),
            unified_diff: edit["unifiedDiff"].as_str().map(Into::into),
        })
        .collect()
}

fn codex(app: &App) -> El {
    let toggle = |_: &mut App, key: &str, _: &mut Tx| EDITS.with_borrow_mut(|open| open.toggle(key));
    page(app).children(EDITS.with_borrow(|open| file_edits(app.look(), &edits(), open, toggle)))
}

fn themes(app: &App) -> El {
    let snippet = Sides {
        path: "a.ts".into(),
        old: Some("// Rows\nconst PAGE = 20;\nexport const n = (rows: Row[]) => rows.length / PAGE;\n".into()),
        new: "// Rows\nconst PAGE = 50;\nexport const n = (rows: Row[]) => Math.ceil(rows.length / PAGE);\n".into(),
    };
    let cell = |theme: &ui_code::CodeTheme| {
        let look = CodeLook::new(app.look(), Some(theme.id));
        let view = diff_view(theme.id, &look, &snippet, &Opened::default())
            .on_press(press)
            .build();
        let name = text(theme.label)
            .font(ui_theme::type_::CHAT)
            .color(app.look().c.muted_foreground);
        col().key(theme.id).w(370.0).gap(6.0).child(name).child(view)
    };
    let rows = CODE_THEMES.chunks(3).enumerate().map(|(at, themes)| {
        row()
            .key(at.to_string())
            .gap(16.0)
            .items_start()
            .children(themes.iter().map(cell))
    });
    page(app).children(rows)
}

/// What a long file shows while a worker has it.
fn stand_ins(app: &App) -> El {
    let many = |from: usize, n: usize| (from..from + n).map(|n| format!("line {n};\n")).collect::<String>();
    let sides = Sides {
        path: format!("stand-in-{}.ts", app.look().version()),
        old: Some(many(0, 8)),
        new: many(4, 3000),
    };
    let range = ReadRange {
        path: format!("stand-in-{}.rs", app.look().version()),
        text: many(0, 3000),
        start_line: 9,
    };
    let look = look(app);
    page(app)
        .child(
            diff_view("diff", &look, &sides, &Opened::default())
                .on_press(press)
                .build(),
        )
        .child(code_view("read", &look, &range, &Opened::default(), press))
}
