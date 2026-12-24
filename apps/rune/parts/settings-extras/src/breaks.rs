//! The hourly break reminder: whether it runs, how often, which cards it can
//! show, and a way to see it without waiting the interval out.
//!
//! The clock and the break screen are `parts/breaks`; what a card looks like
//! and the saved settings are `ui-breaks`.

use rune::{Cursor, El, GridTrack, Tx, col, el, row};
use ui_base::kit::{Button, Size, Variant, segmented_radio};
use ui_base::{App, icons::dray, icons::lucide, radius};
use ui_breaks::{BreakSettings, CARDS, Card, INTERVALS, set_due};
use ui_settings_rows::{Section, SettingRow, card, note, notes};

use crate::rows::{body, check, switch_row};

/// A tile's width: a third of the page's column, less the card's padding and
/// gaps. The column is 576px, or what a small window leaves beside the list of
/// tabs, the sheet's margin and the page's own.
fn tile_width(window: f32) -> f32 {
    let column = (window - 240.0 - 8.0 - 64.0).min(576.0);
    (column - 16.0 - 16.0) / 3.0
}

fn change(app: &mut App, change: impl FnOnce(&mut BreakSettings)) {
    let mut breaks = BreakSettings::read(app);
    change(&mut breaks);
    breaks.save(app);
}

/// Only one card is left on, and that one stays.
fn last(breaks: &BreakSettings) -> bool {
    CARDS.iter().filter(|c| breaks.has(c.name)).count() == 1
}

fn turn(breaks: &mut BreakSettings, card: &str) {
    if !breaks.has(card) {
        breaks.off.retain(|n| n != card);
    } else if !last(breaks) {
        breaks.off.push(card.into());
    }
}

/// The tab's body.
pub fn draw(app: &App) -> El {
    let look = app.look();
    let breaks = BreakSettings::read(app);
    let preview = Button::new("breaks/preview")
        .label("Preview")
        .icon(&lucide::EYE)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(look)
        .pl(9.0)
        .on_press(|app: &mut App, _: &mut Tx| set_due(app, true));
    let power = switch_row(
        look,
        "breaks/on",
        &dray::STANDING,
        "Break reminders",
        breaks.on,
        Some(preview),
        |app, on, _| change(app, |b| b.on = on),
    );
    let at = INTERVALS.iter().position(|m| *m == breaks.minutes).unwrap_or(2);
    let labels = INTERVALS.map(|m| format!("{m} min"));
    let labels = labels.each_ref().map(String::as_str);
    let every = segmented_radio(look, "breaks/every", "Remind every", &labels, at, |i, e| {
        e.on_press(move |app: &mut App, _: &mut Tx| change(app, |b| b.minutes = INTERVALS[i]))
    });
    let every = SettingRow::new("breaks/every/label", "Remind every")
        .icon(&dray::CLOCK)
        .child(every)
        .build(look);
    let cards = row()
        .w_full()
        .role("group")
        .label("Cards")
        .padding(8.0)
        .gap(8.0)
        .grid_columns(&[GridTrack::new(0.0, 1.0); 3])
        .children(CARDS.iter().map(|c| tile(app, &breaks, c)));
    let hint = "Click a card to turn it on or off. Each break picks one at random, and the last one on stays on";
    body([
        card(look, [power, every]),
        Section::new("Cards").child(card(look, [cards])).build(look),
        notes([note(look, &lucide::SQUARE_CHECK, hint)]),
    ])
}

fn tile(app: &App, breaks: &BreakSettings, card: &'static Card) -> El {
    let look = app.look();
    let name = card.name;
    let on = breaks.has(name);
    let face = ui_breaks::tile(app, card, tile_width(app.window.get().size.0));
    let e = col()
        .key(format!("breaks/{name}"))
        .min_w(0.0)
        .role("button")
        .label(name)
        .checked(on)
        .radius(radius::LG)
        .focus_ring(2.0, 2.0, look.c.ring);
    if !on {
        let faded = el()
            .w_full()
            .h_full()
            .child(face.h_full())
            .grayscale(1.0)
            .group_opacity(0.35, 0.55);
        return e
            .child(faded)
            .hover_group_pointer()
            .cursor(Cursor::Pointer)
            .on_press(move |app: &mut App, _: &mut Tx| change(app, |b| turn(b, name)));
    }
    let badge = row()
        .pin(None, Some(8.0), Some(8.0), None)
        .size(20.0, 20.0)
        .radius(10.0)
        .center()
        .fill(look.var("--break-ink"))
        .child(check(12.0, 3.0, look.var("--break-card")));
    let e = e.child(face.h_full()).child(badge);
    if last(breaks) {
        return e.disabled(true).cursor(Cursor::NotAllowed);
    }
    e.cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, _: &mut Tx| change(app, |b| turn(b, name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_card_on_stays_on() {
        let mut app = App::bare();
        change(&mut app, |b| b.off.clear());
        for card in &CARDS {
            change(&mut app, |b| turn(b, card.name));
        }
        let breaks = BreakSettings::read(&app);
        assert!(last(&breaks) && breaks.has("Push-ups"));
        change(&mut app, |b| turn(b, "Walk"));
        assert!(BreakSettings::read(&app).has("Walk"));
    }
}
