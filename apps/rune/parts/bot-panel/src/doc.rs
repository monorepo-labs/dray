//! One of the Library's markdown docs, over the whole More tab (`LibraryDoc`).
//!
//! Read only: editing one wants `ui-docs`' drafts, filed under [`state::doc_store`].

use rune::{El, ScrollSpec, col, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant, spinner};
use ui_base::{App, type_};
use ui_markdown::markdown::Markdown;
use ui_text::marks::web_link;

use crate::{error, follow, state};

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
    let store = state::doc_store(session);
    let held = state.docs.get(&(store.clone(), entry.target.clone()));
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
        .child(reload);
    let body = match (held, &state.doc_error) {
        (Some(text), _) => {
            let key = format!("doc/text/{}", entry.key);
            col()
                .key(format!("doc/{}", entry.key))
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                // The pane's own inset and the document's inside it.
                .px(12.0 + 12.0)
                .pt(4.0 + 8.0)
                .pb(8.0 + 12.0 + app.nav.panel_foot)
                .child(document(look, key, text))
        }
        (None, Some(e)) => col().px(12.0).pt(4.0).child(error(look, e)),
        (None, None) => row().px(12.0).pt(4.0).child(spinner(16.0, c.muted_foreground)),
    };
    Some(col().key("doc").grow(1.0).min_h(0.0).child(bar).child(body))
}

fn document(look: &Look, key: String, text: &str) -> El {
    Markdown::new(text)
        .key(key)
        .selectable(true)
        .on_link_tx(|app: &mut App, url, tx| {
            if let Some(url) = web_link(url) {
                follow(app, &url, tx);
            }
        })
        .render(&ui_markdown::style(look))
}
