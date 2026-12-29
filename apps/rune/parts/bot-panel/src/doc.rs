//! One of the Library's markdown docs, over the whole More tab (`LibraryDoc`).
//! Its draft is `ui-docs`'s, so it is edited by the Docs tab's rules.

use rune::{El, col, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, spinner};
use ui_base::theme::ScrollBar;
use ui_base::{App, type_};
use ui_docs::{Mode, library_key};
use ui_markdown::{Paths, Whose, markdown_doc};

use crate::{error, state};

/// A bar's own Back, at the left of whatever stands over the tab.
pub fn back(app: &App, key: &str) -> El {
    Button::new(key)
        .name("Back")
        .icon(&lucide::ARROW_LEFT)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .build(app.look())
}

pub fn page(app: &App, session: &str) -> Option<El> {
    let state = state::of(app, session)?;
    let entry = state.open_doc(session)?;
    let look = app.look();
    let c = &look.c;
    let store = library_key(session);
    let doc = ui_docs::find(app, &store, &state::doc_path(&app.store, session, &entry));
    let of = session.to_string();
    let reload = Button::new("doc/reload")
        .name("Reload")
        .icon(&lucide::ROTATE_CW)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look)
        .help("Reload")
        .on_press(|app: &mut App| state::reload_doc(app));
    let bar = row()
        .px(8.0)
        .pt(10.0)
        .pb(4.0)
        .gap(4.0)
        .items_center()
        .child(back(app, "doc/back").on_press(move |app: &mut App| state::open_doc(app, &of, None)))
        .child(
            text(entry.name)
                .font(type_::UI)
                .color(c.foreground)
                .truncate()
                .grow(1.0),
        )
        .children(doc.and_then(|doc| ui_docs::save_button(app, &store, doc)))
        .children(doc.map(|doc| ui_docs::mode_toggle(app, &store, doc)))
        .child(reload);
    let foot = app.nav.panel_foot;
    let held = doc.and_then(|doc| Some((doc, doc.ready()?)));
    let body = match (held, &state.doc_error) {
        (Some((doc, ready)), _) if doc.mode == Mode::View => {
            let key = format!("doc/text/{}", entry.key);
            let page = col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .pl(12.0)
                .pt(4.0)
                .pb(12.0 + foot)
                .child(markdown_doc(app, &key, &ready.draft(), Paths::Off, &Whose::default()));
            app.scrolls(format!("doc/{}", entry.key), 12.0, page)
        }
        (Some((doc, _)), _) => {
            let editor = ui_docs::editor(app, &store, doc, (12.0, 8.0));
            let editor = editor.map(|e| e.scroll_bar_styled(look.scroll_bar()));
            col().w_full().grow(1.0).min_h(0.0).pb(foot).children(editor)
        }
        (None, Some(e)) => col().px(12.0).pt(4.0).child(error(look, e)),
        (None, None) => row().px(12.0).pt(4.0).child(spinner(16.0, c.muted_foreground)),
    };
    let stale = doc.and_then(|doc| ui_docs::stale_strip(app, &store, doc));
    Some(
        col()
            .key("doc")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(bar)
            .children(stale)
            // Keyed, or the strip coming and going takes the caret out of the text.
            .child(col().key("doc/body").w_full().grow(1.0).min_h(0.0).child(body)),
    )
}
