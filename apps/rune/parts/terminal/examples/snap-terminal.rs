//! `./snap terminal`

mod paper;

use rune::Tx;
use ui_base::store::terminals::NEW_TASK_ROW;
use ui_base::store::{LOCAL, TermTab};
use ui_base::{Action, App, Page, Place, TermAct, Value, View, fixture, json, snapshot};

const ROW: &str = "working";

/// The part on the task's Terminal view, its server answering an open with `data`.
fn stage(app: &mut App, data: &str) {
    app.use_parts(&[&part_terminal::Terminal]);
    part_terminal::use_engine(app, paper::make);
    fixture::world(app);
    app.nav.page = Page::Task;
    app.nav.session = Some(ROW.into());
    app.nav.view = View::Terminal;
    if !data.is_empty() {
        app.answers(&[
            (
                "terminal_open",
                json!({ "data": data, "end": data.len(), "exited": null }),
            ),
            ("terminal_close", Value::Null),
        ]);
    }
    app.stage((860.0, 640.0), |app| {
        let view = app.draw(match app.nav.page {
            Page::NewTask => Place::Page(Page::NewTask),
            _ => Place::View(View::Terminal, ROW),
        });
        view.unwrap_or_else(rune::el)
    });
}

fn open(app: &mut App, row: &str, home: bool) -> TermTab {
    let tab = app.store.new_terminal(row, LOCAL, home, None);
    app.act(
        Action::Terminal(TermAct::Open(row.into(), tab.clone())),
        &mut Tx::default(),
    );
    tab
}

fn work() -> String {
    let lines = [
        "\x1b[32mada@dray\x1b[0m:\x1b[34m~/dray\x1b[0m$ git status -sb",
        "## \x1b[32mport-settings\x1b[0m...\x1b[31morigin/port-settings\x1b[0m [ahead \x1b[32m2\x1b[0m]",
        " \x1b[31mM\x1b[0m apps/desktop/src/lib/transport.ts",
        "\x1b[31m??\x1b[0m apps/desktop/src/lib/wire.test.ts",
        "\x1b[32mada@dray\x1b[0m:\x1b[34m~/dray\x1b[0m$ ",
    ];
    lines.join("\r\n")
}

fn ansi() -> String {
    let cell = |code: u32| format!("\x1b[{code}m {code:>3} text \x1b[0m");
    let line = |codes: std::ops::Range<u32>| codes.map(cell).collect::<String>() + "\r\n";
    [30..38, 90..98, 40..48, 100..108].map(line).concat() + "\x1b[2mdim\x1b[0m default\r\n$ "
}

fn main() {
    snapshot::run(&[
        ("default", |app| {
            stage(app, &work());
            open(app, ROW, false);
        }),
        ("ansi", |app| {
            stage(app, &ansi());
            open(app, ROW, false);
        }),
        ("exited", |app| {
            stage(app, &(work() + "exit\r\n\r\n\x1b[2m[exited 0]\x1b[0m\r\n"));
            open(app, ROW, false);
        }),
        ("attach-error", |app| {
            // No answer for `terminal_open`, so it is refused.
            stage(app, "");
            open(app, ROW, false);
        }),
        // Three in the row, the middle one closed: the lit one stays.
        ("tabs", |app| {
            stage(app, &work());
            open(app, ROW, false);
            let second = open(app, ROW, false);
            let third = open(app, ROW, false);
            app.act(
                Action::Terminal(TermAct::Close(ROW.into(), second.key)),
                &mut Tx::default(),
            );
            assert_eq!(app.store.terminals.lit(ROW), Some(&third));
        }),
        ("new-task", |app| {
            stage(app, "\x1b[32mada@dray\x1b[0m:\x1b[34m~\x1b[0m$ ");
            app.nav.page = Page::NewTask;
            open(app, NEW_TASK_ROW, true);
        }),
        ("wrapped", |app| {
            let url = "https://github.com/monorepo-labs/dray/actions/runs/".to_string() + &"0123456789".repeat(16);
            stage(
                app,
                &format!("$ gh run view --web\r\nOpening {url} in your browser.\r\n$ "),
            );
            open(app, ROW, false);
        }),
    ]);
}
