//! Asks for a star on GitHub after a merge made in the app (`StarCard.tsx`).

use std::time::Duration;

use rune::{El, Tx, col, icon, row, text};
use ui_base::icons::hero;
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, json, type_};
use ui_updates::star;

const REPO_URL: &str = "https://github.com/monorepo-labs/dray";
/// How long the thanks stays before the card goes.
const THANKS: Duration = Duration::from_millis(1800);

/// Where the reader is with the card.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Phase {
    #[default]
    Ask,
    Starring,
    Thanks,
}

/// The card, while it is up.
pub fn view(app: &App) -> Option<El> {
    if !star::prompted(app) {
        return None;
    }
    let look = app.look();
    let line = |words: &str| {
        text(words)
            .font(type_::medium(type_::UI))
            .color(look.c.foreground)
            .wrap()
    };
    let card = col().w(288.0).role("region").label("Star Dray on GitHub");
    let phase = app.part::<Phase>().copied().unwrap_or_default();
    if phase == Phase::Thanks {
        let mark = icon(&hero::STAR, 14.0).color(look.c.accent_command);
        let thanks = row()
            .items_center()
            .gap(6.0)
            .padding(12.0)
            .child(mark)
            .child(line("Thanks for the star!"));
        return Some(crate::surface(app, card.child(thanks)));
    }
    let starring = phase == Phase::Starring;
    let no = Button::new("star/not-now")
        .label("Not now")
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(look)
        .on_press(|app: &mut App| {
            track(app, "github_star_dismissed");
            close(app);
        });
    let yes = Button::new("star/star")
        .label(if starring { "Starring…" } else { "Star" })
        .trailing(icon(&hero::STAR, 14.0).color(look.c.button_primary_foreground))
        .size(Size::Sm)
        .disabled(starring)
        .build(look)
        .pr(7.0)
        .on_press(give);
    let card = card
        .child(
            row()
                .px(12.0)
                .pt(10.0)
                .child(line("Liking Dray so far? A star would help us.")),
        )
        .child(crate::card::two_buttons(no, yes));
    Some(crate::surface(app, card))
}

fn close(app: &mut App) {
    star::close(app);
    *app.part_mut::<Phase>() = Phase::Ask;
}

fn track(app: &mut App, feature: &str) {
    app.call("track_feature", json!({ "feature": feature }), |_, _, _| {});
}

fn give(app: &mut App) {
    *app.part_mut::<Phase>() = Phase::Starring;
    star::star(app, |app, starred, tx: &mut Tx| {
        if starred {
            *app.part_mut::<Phase>() = Phase::Thanks;
            return ui_updates::after(app, THANKS, |app, _| close(app));
        }
        // The system browser, where the reader's GitHub login is: the click still
        // lands a star one more click away.
        match tx.open_url(REPO_URL) {
            Ok(()) => track(app, "github_star_fallback_opened"),
            Err(e) => log::warn!("could not open the repo page: {e:?}"),
        }
        close(app);
    });
}
