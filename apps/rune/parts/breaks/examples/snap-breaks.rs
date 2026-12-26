//! `./snap breaks`

use rune::{El, col, el, row};
use ui_base::{App, Place, fixture, snapshot};
use ui_breaks::{BreakSettings, CARDS, set_due, tile};

/// A break open on one card: the one of that name.
fn open(app: &mut App, card: &str) {
    app.use_parts(&[&part_breaks::Breaks]);
    fixture::world(app);
    BreakSettings {
        off: CARDS
            .iter()
            .map(|c| c.name)
            .filter(|n| *n != card)
            .map(String::from)
            .collect(),
        ..Default::default()
    }
    .save(app);
    set_due(app, true);
    app.stage((1200.0, 800.0), |app| app.draw(Place::Cover).unwrap_or_else(el));
}

/// The six as Settings lays them out: three across, one of them turned off.
fn tiles(app: &App) -> El {
    let settings = BreakSettings::read(app);
    let rows = CARDS.chunks(3).map(|cards| {
        row().gap(8.0).children(cards.iter().map(|card| {
            let tile = tile(app, card, 181.0);
            if settings.has(card.name) {
                tile
            } else {
                tile.opacity(0.35).grayscale(1.0)
            }
        }))
    });
    col().w(575.0).padding(8.0).gap(8.0).children(rows)
}

fn main() {
    snapshot::run(&[
        ("twist", |app| open(app, "Twist")),
        ("pull-ups", |app| open(app, "Pull-ups")),
        ("side-bend", |app| open(app, "Side bend")),
        ("walk", |app| open(app, "Walk")),
        ("squats", |app| open(app, "Squats")),
        ("push-ups", |app| open(app, "Push-ups")),
        ("tiles", |app| {
            app.use_parts(&[&part_breaks::Breaks]);
            app.stage((575.0, 320.0), tiles);
        }),
    ]);
}
