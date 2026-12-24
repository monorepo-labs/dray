//! The question a link can ask: here, or in the system browser (`LinkDialog.tsx`).

use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, icon, row};
use ui_base::App;
use ui_icons::lucide;
use ui_kit::{Button, Dialog, Size, Variant};
use ui_theme::{radius, type_};

use crate::state::Reading;

/// Asks the reader where `url` should open. Nothing does today, as in React.
pub fn ask_link(app: &mut App, url: impl Into<String>) {
    app.part_mut::<Reading>().question.ask(url);
}

fn dismiss(app: &mut App, _: &mut Tx) {
    app.part_mut::<Reading>().question.dismiss();
}

fn resolve(app: &mut App, away: bool, tx: &mut Tx) {
    if let Some(link) = app.part_mut::<Reading>().question.resolve(away) {
        crate::render::open_url(app, &link.url, link.external, tx);
    }
}

/// Floats the dialog while a link waits on its answer. One for the whole app.
pub fn link_dialog(app: &App) {
    let Some(url) = app.part::<Reading>().and_then(|r| r.question.pending()) else {
        return;
    };
    let look = app.look();
    let c = &look.c;
    let mono = TextStyle {
        size: type_::UI.size,
        line_height: type_::UI.line_height,
        ..type_::CODE
    };
    let address = col()
        .key("link/url")
        .w_full()
        .max_h(128.0)
        .radius(radius::MD)
        .fill(c.muted)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .padding(12.0)
                .child(broken_anywhere(url).font(mono).color(look.var("--popover-foreground"))),
        );
    let copied = url.to_string();
    let copy = Button::new("link/copy")
        .name("Copy link")
        .icon(&lucide::COPY)
        .variant(Variant::Ghost)
        .size(Size::Icon)
        .build(look)
        .help("Copy link")
        .help_above()
        .on_press(move |app: &mut App, tx: &mut Tx| {
            tx.copy(copied.clone());
            dismiss(app, tx);
        });
    let cancel = Button::new("link/cancel")
        .label("Cancel")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .font(type_::UI)
        .build(look)
        .on_press(dismiss);
    let outside = Button::new("link/outside")
        .label("System browser")
        .icon(&lucide::EXTERNAL_LINK)
        .variant(Variant::Outline)
        .build(look)
        .on_press(|app: &mut App, tx: &mut Tx| resolve(app, true, tx));
    let here = Button::new("link/here")
        .label("Open in Dray")
        .trailing(
            icon(&lucide::CORNER_DOWN_LEFT, 14.0)
                .color(c.button_primary_foreground)
                .opacity(0.7),
        )
        .size(Size::Sm)
        .font(type_::UI)
        .build(look)
        .autofocus()
        .on_press(|app: &mut App, tx: &mut Tx| resolve(app, false, tx));
    app.float(|layer| {
        Dialog::alert("link", "Open this link?")
            .description("In Dray's browser, or in your default browser.")
            .width(480.0)
            .child(address)
            .footer_start(copy)
            // They are not one height, and React centres them.
            .footer([row().items_center().gap(8.0).children([cancel, outside, here])])
            .build(look, layer, dismiss);
    });
}

/// `url` as a text that breaks wherever its line ends.
fn broken_anywhere(url: &str) -> El {
    let mut run = crate::run::Run::default();
    let ink = crate::run::Ink {
        breaks: true,
        ..crate::run::Ink::new(type_::CODE, Color::BLACK)
    };
    run.push(url, &ink);
    run.plain()
}
