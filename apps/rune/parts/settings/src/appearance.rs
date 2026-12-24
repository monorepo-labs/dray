use chrono::{Datelike, Local, TimeZone};
use rune::{El, Tx, el, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{segmented_radio, switch};
use ui_base::{App, Shortcut, type_};

use crate::rows::{Row, card, section, shortcut_keys};
use crate::swatches::swatches;

const MODES: [(&str, &str); 3] = [("system", "System"), ("light", "Light"), ("dark", "Dark")];
const SIDES: [(&str, &str); 2] = [("left", "Left"), ("right", "Right")];

/// The mode as chosen, never as drawn: System reads Dark today and Light tonight.
pub fn mode(app: &App) -> &'static str {
    let chosen = app.prefs.str("ade.mode");
    MODES
        .iter()
        .map(|(id, _)| *id)
        .find(|id| chosen == Some(id))
        .unwrap_or("dark")
}

pub fn cards(app: &App) -> Vec<El> {
    let look = app.look();
    let theme = el().w_full().padding(12.0).child(swatches(app));
    let mut looks = vec![mode_row(app), zoom_row(app)];
    looks.extend(holiday_row(app));
    vec![
        section(
            look,
            "Theme",
            shortcut_keys(app, Shortcut::ThemeNext),
            card(look, [theme]),
        ),
        card(look, looks),
        card(look, [auto_hide_row(app), side_row(app)]),
    ]
}

/// A palette with no light half has nothing to pick, so the control gives way to that fact.
fn mode_row(app: &App) -> El {
    let look = app.look();
    let row = Row::new("mode", &dray::MOON, "Mode");
    if !look.palette.has_light() {
        return row
            .description(look, Some("This theme is dark only."))
            .build(look, None);
    }
    let pick = radio(app, "mode", "Mode", &MODES, mode(app), |app, id| {
        app.prefs.set("ade.mode", id)
    });
    row.trailing(shortcut_keys(app, Shortcut::ModeToggle))
        .build(look, Some(pick))
}

/// The chords only: zoom has no control of its own.
fn zoom_row(app: &App) -> El {
    let c = app.look().c;
    let hints = [
        ("In", Shortcut::ZoomIn),
        ("Out", Shortcut::ZoomOut),
        ("Reset", Shortcut::ZoomReset),
    ];
    let hint = |(word, chord)| {
        let keys = shortcut_keys(app, chord)?;
        let word = text(word).font(type_::UI).color(c.muted_foreground);
        Some(row().items_center().gap(6.0).child(word).child(keys))
    };
    let hints = row()
        .items_center()
        .gap(12.0)
        .children(hints.into_iter().filter_map(hint));
    Row::new("zoom", &dray::ZOOM, "Zoom").build(app.look(), Some(hints))
}

/// The new task page's scene, on the holiday days and gone after.
fn holiday_row(app: &App) -> Option<El> {
    let today = Local.timestamp_millis_opt(app.now).single()?;
    let on = app.prefs.bool("dray.holidayMode").unwrap_or(true);
    let days = in_days((today.month(), today.day()), FIRST_DAY, LAST_DAY);
    days.then(|| {
        switch_row(
            app,
            Row::new("holiday", &lucide::SNOWFLAKE, HOLIDAY),
            HOLIDAY,
            "dray.holidayMode",
            on,
        )
    })
}

const HOLIDAY: &str = "Holiday mode";

/// A row whose switch is a preference of this app's own.
fn switch_row(app: &App, row: Row, label: &str, pref: &'static str, on: bool) -> El {
    let look = app.look();
    let flip = move |app: &mut App, _: &mut Tx| app.prefs.set(pref, !on);
    let toggle = switch(look, &format!("settings/{pref}"), label, on);
    row.on_label(flip).build(look, Some(toggle.on_press(flip)))
}

type Day = (u32, u32);
const FIRST_DAY: Day = (12, 24);
const LAST_DAY: Day = (1, 3);

/// Whether `today` falls from `first` through `last`, which may run over new year
/// (`holiday.ts`, whose own port is the holiday job's).
fn in_days(today: Day, first: Day, last: Day) -> bool {
    if first <= last {
        (first..=last).contains(&today)
    } else {
        today >= first || today <= last
    }
}

fn auto_hide_row(app: &App) -> El {
    let pref = "ade.autoHidePanelInBrowser";
    let on = app.prefs.bool(pref).unwrap_or(true);
    let label = "Auto-hide side panel outside Chat";
    switch_row(app, Row::new("auto-hide", &dray::SIDE_PANEL, label), label, pref, on)
}

fn side_row(app: &App) -> El {
    let side = match app.prefs.str("ade.panelSide") {
        Some("left") => "left",
        _ => "right",
    };
    let pick = radio(app, "panel-side", "Panel side", &SIDES, side, |app, id| {
        app.prefs.set("ade.panelSide", id)
    });
    Row::new("panel-side", &dray::PANEL_SIDE, "Panel side")
        .trailing(shortcut_keys(app, Shortcut::PanelSide))
        .build(app.look(), Some(pick))
}

fn radio(
    app: &App,
    key: &str,
    name: &str,
    options: &'static [(&'static str, &'static str)],
    value: &str,
    pick: fn(&mut App, &'static str),
) -> El {
    let labels: Vec<_> = options.iter().map(|(_, label)| *label).collect();
    let at = options.iter().position(|(id, _)| *id == value).unwrap_or(0);
    segmented_radio(app.look(), &format!("settings/{key}"), name, &labels, at, |i, e| {
        e.on_press(move |app: &mut App| pick(app, options[i].0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `holiday.test.ts`, the cases of `inDays`.
    #[test]
    fn the_days_run_over_new_year_both_ends_included() {
        let on = |day| in_days(day, FIRST_DAY, LAST_DAY);
        for day in [(12, 24), (12, 31), (1, 1), (1, 3)] {
            assert!(on(day), "{day:?}");
        }
        for day in [(12, 23), (1, 4), (7, 1)] {
            assert!(!on(day), "{day:?}");
        }
    }
}
