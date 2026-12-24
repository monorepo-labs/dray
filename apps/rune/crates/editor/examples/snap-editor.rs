//! `./snap editor`. One editor in the composer's own column, in each state.

#[path = "../fixtures/draft.rs"]
mod draft;

use std::rc::Rc;

use rune::{El, Pixels, col};
use ui_base::{App, snapshot};
use ui_editor::{Editor, Field};

const TASK: &str = "&Port the settings page (0195f2a1-8c3d-7e4b-9f11-2ab7c0d3e5f6)";

/// Stands in for the part that would own the editor.
#[derive(Default)]
struct Held(Option<Editor>);

/// The glyph the React app serves, where its dev server has staged one.
fn glyph(path: &str) -> Option<Pixels> {
    let name = match path.rsplit('.').next()? {
        "ts" => "typescript",
        "rs" => "rust",
        "md" => "markdown",
        _ => "document",
    };
    let file = format!(
        "{}/../../../desktop/public/file-icons/{name}.svg",
        env!("CARGO_MANIFEST_DIR")
    );
    let svg = std::fs::read(file).ok()?;
    let (w, h, rgba) = rune::image::svg_rgba(&svg, 64).ok()?;
    Some(Pixels::from_rgba(w, h, rgba))
}

fn draw(app: &App) -> El {
    let Some(editor) = app.part::<Held>().and_then(|held| held.0.as_ref()) else {
        return col();
    };
    let field = Field::new("editor", editor, editor_of)
        .placeholder("Follow-up. @files. /skills. &tasks. #issues and PRs.")
        .padding(4.0, 4.0)
        .file_icon(glyph)
        .build(app.look());
    col().w_full().padding(12.0).fill(app.look().c.background).child(field)
}

fn editor_of(app: &mut App) -> Option<&mut Editor> {
    app.part_mut::<Held>().0.as_mut()
}

fn show(app: &mut App, size: (f32, f32), draft: &str) {
    app.part_mut::<Held>().0 = Some(Editor::with(Rc::new(draft::parse), draft));
    app.stage(size, draw);
}

fn main() {
    snapshot::run(&[
        ("empty", |app| show(app, (640.0, 56.0), "")),
        ("empty-narrow", |app| show(app, (200.0, 56.0), "")),
        ("chips", |app| {
            let draft = format!(
                "/caveman read @src/lib/richText.ts and @crates/editor/src/lib.rs, then ask {TASK} \
                 about #DRA-269 Composer chips before you start on #DRA-900 Replace the mirrored \
                 overlay with real inline chips"
            );
            show(app, (640.0, 124.0), &draft);
        }),
        ("chips-stacked", |app| {
            show(app, (640.0, 124.0), "@a/one.ts x\n@b/two.rs x\n@c/three.md x\nplain")
        }),
        ("long-names", |app| {
            let draft = format!("@src/{}.ts and @docs/ and @\"my notes/to do.md\" end", "a".repeat(60));
            show(app, (420.0, 80.0), &draft);
        }),
        ("ten-rows", |app| {
            let lines: Vec<_> = (1..=16).map(|i| format!("line {i}")).collect();
            show(app, (640.0, 250.0), &lines.join("\n"));
        }),
    ]);
}
