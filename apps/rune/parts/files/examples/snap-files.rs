//! `./snap files`

#[path = "../fixtures/repo.rs"]
mod repo;

use rune::{El, Tx};
use ui_base::{Action, App, Page, Place, View, fixture, json, snapshot};

/// The sheet of a 1147 by 684 window with its sidebar out.
const SHEET: (f32, f32) = (900.0, 640.0);

fn stage(app: &mut App) {
    app.use_parts(&[&part_files::Files]);
    repo::serve(app);
    app.nav.page = Page::Task;
    app.nav.session = Some("working".into());
    app.nav.view = View::Files;
    app.stage(SHEET, view);
}

/// On the sheet the shell lays under it.
fn view(app: &App) -> El {
    let files = app.draw(Place::View(View::Files, "working"));
    rune::col()
        .size(SHEET.0, SHEET.1)
        .fill(app.look().sheet())
        .children(files)
}

fn open(app: &mut App, path: &str, line: Option<u32>) {
    let (session, path) = ("working".into(), format!("{}/{path}", repo::CWD));
    app.act(Action::OpenFile { session, path, line }, &mut Tx::default());
}

fn with(app: &mut App, path: &str) {
    stage(app);
    open(app, path, None);
}

fn main() {
    snapshot::run(&[
        ("files-tree", stage),
        ("files-viewer", |app| with(app, "src/lib/theme.ts")),
        ("files-viewer-line", |app| {
            stage(app);
            open(app, "src/lib/big.ts", Some(2500));
        }),
        ("files-markdown", |app| with(app, "docs/theming.md")),
        ("files-image", |app| with(app, "public/logo.png")),
        ("files-svg", |app| with(app, "public/icon.svg")),
        ("files-folder", |app| with(app, "src")),
        ("files-folder-empty", |app| with(app, "public/empty")),
        ("files-unreadable", |app| with(app, "public/blob.bin")),
        ("files-video", |app| with(app, "public/demo.mp4")),
        ("files-short", |app| with(app, "src/three.txt")),
        ("files-filter", |app| {
            with(app, "src/lib/theme.ts");
            part_files::filter(app, "working", "the");
        }),
        ("files-filter-none", |app| {
            stage(app);
            part_files::filter(app, "working", "zzz");
        }),
        ("files-list-hidden", |app| {
            stage(app);
            app.prefs.set("ade.filesListShown", false);
            open(app, "src/lib/theme.ts", None);
        }),
        ("files-list-left", |app| {
            stage(app);
            app.prefs.set("ade.filesListSide", "left");
            open(app, "src/lib/theme.ts", None);
        }),
        ("files-reading", |app| {
            stage(app);
            // Nobody lists it, so the tree is still waiting.
            app.answers(&[]);
        }),
        ("files-empty", |app| {
            app.use_parts(&[&part_files::Files]);
            fixture::world(app);
            app.answers(&[
                ("list_dir", json!([])),
                ("warm_file_index", json!(null)),
                ("watch_docs", json!(null)),
            ]);
            app.stage(SHEET, view);
        }),
    ]);
}
