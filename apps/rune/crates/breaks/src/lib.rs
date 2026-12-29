//! The break reminder's cards, drawings and settings (`lib/breaks.ts`,
//! `breakScenes.tsx`), shared by the break screen and Settings' Breaks tab.

mod card;
mod reel;
pub mod scenes;
mod settings;

pub use card::{face, ink, tile, title};
pub use reel::Reel;
pub use settings::{BreakSettings, INTERVALS};

use std::time::Duration;

use rune::Tx;
use ui_base::App;

/// A card a break can open on.
pub struct Card {
    /// Also what Settings stores to turn one off, so renaming a card turns it
    /// back on for whoever had it off.
    pub name: &'static str,
    pub text: &'static str,
    pub scene: scenes::Scene,
}

const SPINE: &str = "Your agents can wait. Your spine can't.";

/// Every card, in Settings' order.
pub static CARDS: [Card; 6] = [
    Card {
        name: "Twist",
        text: SPINE,
        scene: scenes::twist,
    },
    Card {
        name: "Pull-ups",
        text: SPINE,
        scene: scenes::pull_up,
    },
    Card {
        name: "Side bend",
        text: "Stretch, you gorgeous workaholic.",
        scene: scenes::side_bend,
    },
    Card {
        name: "Walk",
        text: "Legs exist. Go use them.",
        scene: scenes::strut,
    },
    Card {
        name: "Squats",
        text: "Micro-dose ten squats. No prescription.",
        scene: scenes::squat,
    },
    Card {
        name: "Push-ups",
        text: "Give me ten push\u{2011}ups. Right now.",
        scene: scenes::push_up,
    },
];

#[derive(Default)]
struct Shared {
    due: bool,
    /// The tile under the pointer, the only one that moves.
    tile: Option<(&'static str, Reel)>,
}

/// Whether the break screen is up.
pub fn is_due(app: &App) -> bool {
    app.part::<Shared>().is_some_and(|s| s.due)
}

/// Raises the break screen, or takes it down. Settings' Preview raises it too.
pub fn set_due(app: &mut App, due: bool) {
    app.part_mut::<Shared>().due = due;
}

/// Moves the tile under the pointer. The breaks part calls it every frame.
pub fn frame(clock: f64, app: &mut App, tx: &mut Tx) {
    let still = app.window.get().reduced_motion;
    if let Some((_, reel)) = &mut app.part_mut::<Shared>().tile
        && reel.step(clock, still)
        && tx.window_visible()
    {
        tx.wake_after(Duration::ZERO);
    }
}

fn playing<'a>(app: &'a App, name: &str) -> Option<&'a Reel> {
    let (held, reel) = app.part::<Shared>()?.tile.as_ref()?;
    (*held == name).then_some(reel)
}

fn play(app: &mut App, card: &'static Card, on: bool) {
    let tile = &mut app.part_mut::<Shared>().tile;
    if on {
        *tile = Some((card.name, Reel::new(card.scene)));
    } else if tile.as_ref().is_some_and(|(held, _)| *held == card.name) {
        // Only its own: the next tile's enter can land before this one's leave.
        *tile = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_a_tile_never_stops_the_next_one() {
        let mut app = App::bare();
        play(&mut app, &CARDS[0], true);
        play(&mut app, &CARDS[1], true);
        play(&mut app, &CARDS[0], false);
        assert!(playing(&app, CARDS[1].name).is_some());
        play(&mut app, &CARDS[1], false);
        assert!(playing(&app, CARDS[1].name).is_none());
    }
}
