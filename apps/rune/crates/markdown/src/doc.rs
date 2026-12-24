//! A Markdown document, drawn a few sections at a time (`MarkdownDoc.tsx`), so
//! a long file shows its top at once.

use rune::{El, Tx, col, el};
use ui_base::App;
use ui_text::markdown::{FIRST_SECTIONS, SECTION_STEP, split_markdown_sections};

use crate::state::Reading;
use crate::{Markdown, Whose, tree::Paths};

/// `text` as a document under `key`. With `paths` as [`Paths::Written`] its own
/// links and pictures are files beside it.
pub fn markdown_doc(app: &App, key: &str, text: &str, paths: Paths, whose: &Whose) -> El {
    let sections = split_markdown_sections(text);
    let held = app.part::<Reading>().and_then(|r| r.sections.get(key).copied());
    let shown = held.unwrap_or(FIRST_SECTIONS).min(sections.len());
    let drawn = sections.iter().take(shown).enumerate().map(|(i, section)| {
        let part = Markdown::new(format!("{key}/section-{i}"), *section)
            .paths(paths)
            .whose(whose.clone())
            .render(app);
        if i > 0 { part.mt(16.0) } else { part }
    });
    let mut doc = col()
        .key(key.to_string())
        .w_full()
        .px(12.0)
        .py(8.0)
        .children(drawn.collect::<Vec<_>>());
    if held.is_some() {
        // Opened again, it starts from its top once more.
        let doc_key = key.to_string();
        doc = doc.on_unmount(move |app: &mut App, _: &mut Tx| {
            app.part_mut::<Reading>().sections.remove(&doc_key);
        });
    }
    if shown < sections.len() {
        let doc_key = key.to_string();
        // Mounting is what says the last step is on screen.
        let next = el()
            .key(format!("{key}/more-{shown}"))
            .on_mount(move |app: &mut App, _: &mut Tx| {
                app.part_mut::<Reading>()
                    .sections
                    .insert(doc_key.clone(), shown + SECTION_STEP);
            });
        doc = doc.child(next);
    }
    doc
}
