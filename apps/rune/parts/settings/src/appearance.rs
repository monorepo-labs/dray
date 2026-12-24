use rune::{El, Icon, Tx, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{kbd, segmented_radio, switch};
use ui_base::theme::{Mode, swatches};
use ui_base::{App, Shortcut, holiday, keycaps, type_};
use ui_settings_rows::{Section, SettingRow, card};

const MODES: [(Mode, &str); 3] = [(Mode::System, "System"), (Mode::Light, "Light"), (Mode::Dark, "Dark")];
const SIDES: [(&str, &str); 2] = [("left", "Left"), ("right", "Right")];

pub fn cards(app: &App) -> Vec<El> {
    let look = app.look();
    let system_dark = app.window.get().system_dark;
    let picker = swatches(look, app.mode(), system_dark, false, App::pick_palette)
        .key("settings/theme")
        .label("Theme")
        .w_full()
        .justify_around();
    let theme = Section::new("Theme").child(card(look, [row().w_full().padding(12.0).child(picker)]));
    let theme = match shortcut_keys(app, Shortcut::ThemeNext) {
        Some(keys) => theme.action(keys),
        None => theme,
    };
    let mut looks = vec![mode_row(app), zoom_row(app)];
    looks.extend(holiday_row(app));
    vec![
        theme.build(look),
        card(look, looks),
        card(look, [auto_hide_row(app), side_row(app)]),
    ]
}

/// `ShortcutKeys.tsx`: a chord's caps, or nothing where the reader unbound it.
fn shortcut_keys(app: &App, shortcut: Shortcut) -> Option<El> {
    let caps = keycaps(app, shortcut);
    let look = app.look();
    let caps = caps.iter().map(|cap| kbd(look, cap));
    (caps.len() > 0).then(|| row().gap(4.0).items_center().children(caps))
}

/// A row whose control a chord drives too.
fn with_keys(app: &App, row: SettingRow, shortcut: Shortcut) -> SettingRow {
    match shortcut_keys(app, shortcut) {
        Some(keys) => row.trailing(keys),
        None => row,
    }
}

/// A palette with no light half has nothing to pick, so the control gives way to that fact.
fn mode_row(app: &App) -> El {
    let look = app.look();
    let row = SettingRow::new("settings/mode/label", "Mode").icon(&dray::MOON);
    if !look.palette.has_light() {
        return row.description("This theme is dark only.").build(look);
    }
    // As chosen, never as drawn: System reads Dark today and Light tonight.
    let pick = radio(app, "mode", "Mode", &MODES, app.mode(), App::pick_mode);
    with_keys(app, row, Shortcut::ModeToggle).child(pick).build(look)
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
    SettingRow::new("settings/zoom/label", "Zoom")
        .icon(&dray::ZOOM)
        .child(hints)
        .build(app.look())
}

/// The new task page's scene, on the holiday days and gone after.
fn holiday_row(app: &App) -> Option<El> {
    let on = holiday::mode(app);
    let flip = move |app: &mut App, _: &mut Tx| holiday::set_mode(app, !on);
    holiday::days(app).then(|| switch_row(app, &lucide::SNOWFLAKE, "Holiday mode", "holiday", on, flip))
}

/// A row whose name presses its switch.
fn switch_row(
    app: &App,
    icon: &'static Icon,
    label: &str,
    key: &str,
    on: bool,
    flip: impl Fn(&mut App, &mut Tx) + Copy + 'static,
) -> El {
    let look = app.look();
    let toggle = switch(look, &format!("settings/{key}"), label, on);
    SettingRow::new(format!("settings/{key}/label"), label)
        .icon(icon)
        .on_label(flip)
        .child(toggle.on_press(flip))
        .build(look)
}

fn auto_hide_row(app: &App) -> El {
    let pref = "ade.autoHidePanelInBrowser";
    let on = app.prefs.bool(pref).unwrap_or(true);
    let label = "Auto-hide side panel outside Chat";
    let flip = move |app: &mut App, _: &mut Tx| app.prefs.set(pref, !on);
    switch_row(app, &dray::SIDE_PANEL, label, "auto-hide", on, flip)
}

fn side_row(app: &App) -> El {
    let side = match app.prefs.str("ade.panelSide") {
        Some("left") => "left",
        _ => "right",
    };
    let pick = radio(app, "panel-side", "Panel side", &SIDES, side, |app, id, _| {
        app.prefs.set("ade.panelSide", id)
    });
    let row = SettingRow::new("settings/panel-side/label", "Panel side").icon(&dray::PANEL_SIDE);
    with_keys(app, row, Shortcut::PanelSide).child(pick).build(app.look())
}

fn radio<T: Copy + PartialEq>(
    app: &App,
    key: &str,
    name: &str,
    options: &'static [(T, &'static str)],
    value: T,
    pick: fn(&mut App, T, &mut Tx),
) -> El {
    let labels: Vec<_> = options.iter().map(|(_, label)| *label).collect();
    let at = options.iter().position(|(id, _)| *id == value).unwrap_or(0);
    segmented_radio(app.look(), &format!("settings/{key}"), name, &labels, at, |i, e| {
        e.on_press(move |app: &mut App, tx: &mut Tx| pick(app, options[i].0, tx))
    })
}
