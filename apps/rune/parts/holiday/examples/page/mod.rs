//! A new-task page to stand in for the real one, laid out as `ChatInput.tsx` and
//! `AppShell.tsx` have it, that says where its composer lies as the real one will.

use rune::{El, col, el, text};
use ui_base::{Action, App, Landmark, Page, Place, over_backdrop};
use ui_theme::{fade, radius, shell, type_};

static LOGO: rune::Icon = rune::Icon::svg(
    "dray-logo",
    include_str!("../../../../../desktop/public/assets/dray-logo.svg"),
);

/// The new-task page in its sheet, all of the window.
pub fn page(app: &App) -> El {
    let c = &app.look().c;
    let logo = el()
        .w(120.0)
        .h(40.0)
        .mb(16.0)
        .child(
            el().absolute(0.0, -40.0)
                .child(rune::icon(&LOGO, 120.0).color(fade(c.foreground, 0.1))),
        )
        .children(app.draw(Place::OnWordmark));
    let field = col()
        .w_full()
        .h(app.prefs.f32("snap.tall").unwrap_or(116.0))
        .px(14.0)
        .pt(14.0)
        .radius(radius::XXL)
        .fill(c.composer)
        .border(1.0, c.border)
        .child(
            text("What should we work on?")
                .font(type_::UI)
                .color(c.muted_foreground),
        );
    let form = col()
        .key("form")
        .w_full()
        .max_w(shell::COLUMN)
        .child(logo)
        .child(el().h(36.0))
        .child(field)
        .on_layout_tx(|app: &mut App, at, tx| {
            tx.live_only();
            app.act(Action::Lies(Landmark::Composer, Some(at)), tx);
        });
    let down = 117.0;
    let contents = col()
        .w_full()
        .h_full()
        .items_center()
        .child(col().w_full().px(16.0).pt(down).items_center().child(form))
        .children(app.draw(Place::Foot(Page::NewTask)));
    let card = el()
        .w_full()
        .h_full()
        .fill(app.look().sheet())
        .children(app.draw(Place::Backdrop(Page::NewTask)));
    over_backdrop(card.child(contents))
}
