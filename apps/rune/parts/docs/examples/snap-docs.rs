//! `./snap docs`

use ui_base::snapshot::Scene;
use ui_base::store::files::{FileBody, FileState};
use ui_base::{App, PanelTab, Place, fixture, json, snapshot};
use ui_docs::{Body, Doc, Mode, Ready, put};

const PLAN: &str = "/home/ada/dray/apps/rune/PLAN.md";
const NOTES: &str = "/home/ada/dray/NOTES.md";
const TEXT: &str = include_str!("../fixtures/plan.md");

fn main() {
    const SCENES: &[Scene] = &[
        ("view", |app| scene(app, |_| {})),
        ("edit", |app| scene(app, |doc| doc.mode = Mode::Edit)),
        ("edit-dirty", |app| scene(app, dirty)),
        ("saving", |app| {
            scene(app, |doc| {
                dirty(doc);
                ready(doc).saving = true;
            });
        }),
        ("stale", |app| scene(app, stale)),
        ("save-failed", |app| {
            scene(app, |doc| {
                stale(doc);
                ready(doc).save_error = Some("Permission denied (os error 13)".into());
            });
        }),
        ("loading", |app| scene(app, |doc| doc.body = Body::Loading)),
        ("error", |app| {
            scene(app, |doc| doc.body = Body::Failed("No file at this path.".into()));
        }),
        ("close-confirm", |app| {
            scene(app, dirty);
            app.stage((1200.0, 800.0), |app| {
                ui_docs::discard_confirm(app, PLAN, |_, _| {}, |_, _| {});
                panel(app)
            });
        }),
        ("bot", |app| {
            scene(app, |_| {});
            show(app, "bot-chat", (512.0, 640.0));
        }),
        ("bot-loading", |app| {
            scene(app, |_| {});
            put(app, "bot-chat", doc(PLAN, Body::Loading));
            show(app, "bot-chat", (512.0, 640.0));
        }),
        ("many", |app| {
            scene(app, |_| {});
            for i in 0..12 {
                let path = format!("/home/ada/dray/docs/a-very-long-name-for-a-chapter-of-the-guide-{i}.md");
                put(app, "working", doc(&path, Body::Ready(Ready::new("# Chapter"))));
            }
        }),
        // Its chips say their step chord on hover: `--script` a move onto one.
        ("on-screen", |app| {
            scene(app, |_| {});
            app.nav.panel = Some(PanelTab::Docs);
        }),
        ("one", |app| {
            scene(app, |_| {});
            ui_docs::close_doc(app, "working", NOTES);
        }),
        ("none", |app| {
            scene(app, |_| {});
            for path in [PLAN, NOTES] {
                ui_docs::close_doc(app, "working", path);
            }
        }),
        ("long", |app| {
            scene(app, |doc| doc.body = Body::Ready(Ready::new(long())));
        }),
        ("long-edit", |app| {
            scene(app, |doc| {
                doc.body = Body::Ready(Ready::new(long()));
                doc.mode = Mode::Edit;
            });
        }),
        ("files", |app| in_files(app, |_| {})),
        ("files-dirty", |app| in_files(app, dirty)),
        ("files-stale", |app| in_files(app, stale)),
        ("files-unread", |app| {
            in_files(app, |doc| {
                dirty(doc);
                doc.mode = Mode::View;
            });
            app.store.files = Default::default();
            app.store.files.open("working", PLAN, None);
            let seq = app.store.files.issue("working", PLAN);
            let gone = FileState::Error("No file at this path.".into());
            app.store.files.land("working", PLAN, seq, gone);
        }),
        ("files-close", |app| {
            in_files(app, dirty);
            ui_docs::hold_file_close(app, "working", PLAN);
            app.stage((1200.0, 800.0), file);
        }),
    ];
    snapshot::run(SCENES);
}

/// Two files open in a task, the first one put into its state by `with`.
fn scene(app: &mut App, with: fn(&mut Doc)) {
    app.use_parts(&[&part_docs::Docs]);
    fixture::world(app);
    app.answers(&[
        ("read_doc", json!(TEXT)),
        ("save_doc", json!("saved")),
        ("watch_docs", json!(null)),
    ]);
    for session in ["working", "bot-chat"] {
        let mut first = doc(PLAN, Body::Ready(Ready::new(TEXT)));
        with(&mut first);
        put(app, session, first);
        put(
            app,
            session,
            doc(NOTES, Body::Ready(Ready::new("# Notes\n\nNothing yet.\n"))),
        );
    }
    show(app, "working", (512.0, 640.0));
}

/// Fills the stage with a session's Docs tab. The panel tab is left alone, or
/// coming on screen would read the file again and undo the state.
fn show(app: &mut App, session: &str, size: (f32, f32)) {
    app.nav.page = ui_base::Page::Task;
    app.nav.session = Some(session.into());
    app.stage(size, panel);
}

fn panel(app: &App) -> rune::El {
    let session = app.nav.session.as_deref().unwrap_or_default();
    rune::col()
        .w_full()
        .h_full()
        .fill(app.look().sheet())
        .children(app.draw(Place::Panel(PanelTab::Docs, session)))
}

/// The same file as the Files view shows it, its draft put into a state by `with`.
fn in_files(app: &mut App, with: fn(&mut Doc)) {
    scene(app, |_| {});
    app.store.files.open("working", PLAN, None);
    let seq = app.store.files.issue("working", PLAN);
    let read = FileState::Ready(FileBody::Text { text: TEXT.into() });
    app.store.files.land("working", PLAN, seq, read);
    let mut held = doc(PLAN, Body::Ready(Ready::new(TEXT)));
    with(&mut held);
    put(app, &ui_docs::files_key("working"), held);
    app.stage((900.0, 640.0), file);
}

fn file(app: &App) -> rune::El {
    rune::col()
        .w_full()
        .h_full()
        .fill(app.look().sheet())
        .children(app.draw(Place::FileDoc("working", PLAN)))
        .children(app.draw(Place::Overlay))
}

fn doc(path: &str, body: Body) -> Doc {
    Doc {
        path: path.into(),
        mode: Mode::View,
        body,
    }
}

fn ready(doc: &mut Doc) -> &mut Ready {
    match &mut doc.body {
        Body::Ready(ready) => ready,
        _ => unreachable!("the scene starts with the text"),
    }
}

fn dirty(doc: &mut Doc) {
    doc.mode = Mode::Edit;
    let draft = TEXT.replacen("Three steps", "Three short steps", 1);
    ready(doc).edit.replace_text(draft);
    ready(doc).edit.set_caret(0);
}

fn stale(doc: &mut Doc) {
    dirty(doc);
    ready(doc).stale = true;
}

/// About the size `MarkdownDoc.tsx` was measured on.
fn long() -> String {
    (0..200).map(|_| TEXT).collect()
}
