//! The hourly break reminder: whether it runs, how often, which cards it can
//! show, and a way to see it without waiting the interval out.
//!
//! The clock and the cards' drawings are the `breaks` job's. The two meet at the
//! saved setting, [`Place::BreakTile`] and `Action::ShowBreak`.

use rune::{Cursor, El, GridTrack, Tx, col, el, row, text};
use ui_base::kit::{Button, Look, Size, Variant};
use ui_base::{App, Place, Value, icons::dray, icons::lucide, json, radius, type_};

use crate::rows::{
    body, card, check, heading, note, notes, row_title, section, segmented_radio, setting_row, switch_row,
};
use crate::show_break;

const KEY: &str = "ade.breakReminder";
const INTERVALS: [(i64, &str); 4] = [(30, "30 min"), (45, "45 min"), (60, "60 min"), (90, "90 min")];

/// Each break card's name and line. The hyphen in Push-ups' is the one that never breaks.
const CARDS: [(&str, &str); 6] = [
    ("Twist", "Your agents can wait. Your spine can't."),
    ("Pull-ups", "Your agents can wait. Your spine can't."),
    ("Side bend", "Stretch, you gorgeous workaholic."),
    ("Walk", "Legs exist. Go use them."),
    ("Squats", "Micro-dose ten squats. No prescription."),
    ("Push-ups", "Give me ten push\u{2011}ups. Right now."),
];

/// `off` names the cards the reader turned off, so one added later shows up
/// without them having to find it.
#[derive(Clone, Debug, PartialEq)]
struct Breaks {
    on: bool,
    minutes: i64,
    off: Vec<String>,
}

impl Breaks {
    fn of(app: &App) -> Breaks {
        Breaks::read(app.prefs.get(KEY).unwrap_or(&Value::Null))
    }

    /// Whatever is missing or misshapen reads as its default.
    fn read(raw: &Value) -> Breaks {
        let minutes = raw["minutes"].as_i64().filter(|m| INTERVALS.iter().any(|i| i.0 == *m));
        let off = raw["off"].as_array();
        Breaks {
            on: raw["on"].as_bool().unwrap_or(true),
            minutes: minutes.unwrap_or(60),
            off: match off {
                Some(off) => off.iter().filter_map(Value::as_str).map(String::from).collect(),
                None => vec!["Pull-ups".into(), "Push-ups".into()],
            },
        }
    }

    fn shows(&self, card: &str) -> bool {
        !self.off.iter().any(|n| n == card)
    }

    /// Only one card is left on, and that one stays.
    fn last(&self) -> bool {
        CARDS.iter().filter(|c| self.shows(c.0)).count() == 1
    }

    fn turn(&mut self, card: &str) {
        if !self.shows(card) {
            self.off.retain(|n| n != card);
        } else if !self.last() {
            self.off.push(card.into());
        }
    }
}

fn change(app: &mut App, change: impl FnOnce(&mut Breaks)) {
    let mut breaks = Breaks::of(app);
    change(&mut breaks);
    let Breaks { on, minutes, off } = breaks;
    app.prefs.set(KEY, json!({ "on": on, "minutes": minutes, "off": off }));
}

/// The tab's body.
pub fn draw(app: &App) -> El {
    let look = app.look();
    let breaks = Breaks::of(app);
    let preview = Button::new("breaks/preview")
        .label("Preview")
        .icon(&lucide::EYE)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(look)
        .pl(9.0)
        .on_press(show_break);
    let power = switch_row(
        look,
        "breaks/on",
        &dray::STANDING,
        "Break reminders",
        breaks.on,
        Some(preview),
        |app, on, _| change(app, |b| b.on = on),
    );
    let every = |app: &mut App, minutes, _: &mut Tx| change(app, |b| b.minutes = minutes);
    let every = segmented_radio(
        look,
        "breaks/every",
        "Remind every",
        &INTERVALS,
        breaks.minutes,
        false,
        every,
    );
    let every = setting_row(
        look,
        &dray::CLOCK,
        row_title(look, "Remind every", false),
        None,
        [every],
    );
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
        section(heading(look, "Cards"), None, card(look, [cards])),
        notes([note(look, &lucide::SQUARE_CHECK, hint)]),
    ])
}

fn tile(app: &App, breaks: &Breaks, (name, line): &(&'static str, &str)) -> El {
    let look = app.look();
    let name = *name;
    let on = breaks.shows(name);
    let face = app
        .draw(Place::BreakTile(name))
        .unwrap_or_else(|| plain_tile(look, line));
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
            .on_press(move |app: &mut App, _: &mut Tx| change(app, |b| b.turn(name)));
    }
    let badge = row()
        .pin(None, Some(8.0), Some(8.0), None)
        .size(20.0, 20.0)
        .radius(10.0)
        .center()
        .fill(look.var("--break-ink"))
        .child(check(12.0, 3.0, look.var("--break-card")));
    let e = e.child(face.h_full()).child(badge);
    if breaks.last() {
        return e.disabled(true).cursor(Cursor::NotAllowed);
    }
    e.cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, _: &mut Tx| change(app, |b| b.turn(name)))
}

/// A card with no drawing, until the part that draws them is in: `BreakTile`'s
/// face, its line and the room the scene takes.
fn plain_tile(look: &Look, line: &str) -> El {
    let font = rune::TextStyle {
        size: 13.0,
        line_height: 13.0 * 1.2,
        tracking: -0.02 * 13.0,
        ..type_::UI
    };
    col()
        .w_full()
        .radius(radius::LG)
        .fill(look.var("--break-card"))
        .child(el().h(80.0))
        .child(
            text(line)
                .font(font)
                .color(look.var("--break-ink"))
                .wrap()
                .px(12.0)
                .pt(8.0)
                .pb(12.0),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_never_written_or_misshapen_reads_as_its_default() {
        let fresh = Breaks::read(&Value::Null);
        assert_eq!((fresh.on, fresh.minutes), (true, 60));
        assert_eq!(fresh.off, ["Pull-ups", "Push-ups"]);
        let odd = json!({ "on": "yes", "minutes": 7, "off": ["Walk", 3] });
        let odd = Breaks::read(&odd);
        assert_eq!((odd.on, odd.minutes), (true, 60));
        assert_eq!(odd.off, ["Walk"]);
    }

    #[test]
    fn the_last_card_on_stays_on() {
        let mut app = App::bare();
        for (name, _) in CARDS {
            change(&mut app, |b| b.off.retain(|n| n != name));
        }
        for (name, _) in CARDS {
            change(&mut app, |b| b.turn(name));
        }
        let breaks = Breaks::of(&app);
        assert!(breaks.last() && breaks.shows("Push-ups"));
        change(&mut app, |b| b.turn("Walk"));
        assert!(Breaks::of(&app).shows("Walk"));
    }
}
