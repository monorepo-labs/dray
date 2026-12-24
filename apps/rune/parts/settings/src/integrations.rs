use rune::{El, Side, TextStyle, Tx, el, icon, row, text};
use serde_json::json;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{self, At, Button, Entry, Item, Menu, Size, Variant, spinner};
use ui_base::{App, error_text, fade, type_};
use ui_open_with::{Kind, OPEN_FILE_KEY, app_icon, file_opener_choices, pick_file_opener};
use ui_settings_rows::{CancelOrConfirm, SettingRow, card as rows_card};

use crate::chromium::Chromium;
use crate::{State, state};

const MENU: &str = "settings/open-with";
/// `text-[0.8rem]` at the button's normal weight.
const VALUE: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(12.8, 400.0)
};
const FILES: &str = if cfg!(target_os = "macos") {
    "Finder"
} else {
    "the file manager"
};

pub fn card(app: &App) -> El {
    let rows = [Some(open_files_row(app)), browser_row(app)];
    rows_card(app.look(), rows.into_iter().flatten())
}

pub fn read(app: &mut App) {
    ui_open_with::refresh(app);
    let seen = app.part_mut::<State>().chromium_events;
    app.call("chromium_status", json!({}), move |app, reply, _| {
        let state = app.part_mut::<State>();
        if state.chromium_events == seen {
            // A build with no browser refuses, and has no row.
            state.chromium = reply.ok().as_ref().and_then(Chromium::read);
        }
    });
}

fn open_files_row(app: &App) -> El {
    let look = app.look();
    let held = ui_open_with::apps(app);
    let apps = held.unwrap_or_default();
    let choices = file_opener_choices(apps);
    let pick = pick_file_opener(apps, app.prefs.str(OPEN_FILE_KEY));
    let no_editor = held.is_some() && !choices.iter().any(|a| a.kind == Kind::Editor);
    let reason = no_editor.then(|| {
        let files = choices.iter().find(|a| a.kind == Kind::Files);
        let files = files.map_or(FILES, |a| a.name.as_str());
        format!("No editor Dray knows about is installed, so filenames open in {files}.")
    });

    let ink = look.c.foreground;
    let name = pick.map_or("None", |a| a.name.as_str());
    let face = row()
        .items_center()
        .gap(6.0)
        .children(pick.map(|a| app_icon(a, 16.0, ink)))
        .child(text(name).font(VALUE).color(ink));
    let face = row()
        .items_center()
        .gap(4.0)
        .child(face)
        .child(icon(&lucide::CHEVRON_DOWN, 12.0).color(ink).opacity(0.6));
    let open = app.menu(MENU);
    let button = Button::new(MENU)
        .name("Open files with")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .trailing(face)
        .menu_open(open.is_some())
        .disabled(held.is_none() || no_editor)
        .build(look)
        .on_press(|app: &mut App| {
            app.open_menu(MENU, At::Key(MENU.into(), Side::Bottom));
            // An editor installed since is found as the menu opens.
            ui_open_with::refresh(app);
        });

    if let Some(open) = open {
        let mut entries: Vec<Entry<App>> = Vec::new();
        let mut last = None;
        for a in &choices {
            if last.is_some_and(|kind| kind != a.kind) {
                let rule = kit::dotted(fade(look.c.border, 0.8));
                entries.push(Entry::El(el().mx(8.0).my(4.0).role("separator").child(rule)));
            }
            last = Some(a.kind);
            let path = a.path.clone();
            let mut item = Item::new(a.name.as_str())
                .lead(app_icon(a, 16.0, ink))
                .pointer()
                .on_select(move |app: &mut App, _| app.prefs.set(OPEN_FILE_KEY, path.as_str()));
            if pick.is_some_and(|p| p.path == a.path) {
                item = item.trail(icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground")));
            }
            entries.push(item.into());
        }
        app.float(|layer| {
            Menu::new(format!("{MENU}/menu"), open.at.clone(), entries)
                .align_end()
                .auto_width()
                .min_width(0.0)
                .build(look, layer, |app, _| app.menu = None)
        });
    }
    let row = SettingRow::new("settings/open-with/label", "Open files with")
        .icon(&dray::DOCUMENT)
        .child(button);
    match reason {
        Some(reason) => row.description(reason).build(look),
        None => row.build(look),
    }
}

fn browser_row(app: &App) -> Option<El> {
    let look = app.look();
    let state = state(app);
    let status = state.chromium.as_ref()?;
    let c = look.c;
    let row = SettingRow::new("settings/chromium/label", "Browser").icon(&dray::GLOBE);
    let row = match &state.remove_error {
        Some(e) => row.description(text(e.as_str()).font(type_::XS).color(c.destructive).wrap()),
        None if state.removing => row.description("Chromium will be downloaded again the next time Dray starts."),
        None => row.description(status.describe()),
    };
    let button = |label: &str| {
        Button::new("settings/chromium")
            .label(label)
            .variant(Variant::Outline)
            .size(Size::Sm)
            .build(look)
    };
    let (row, control) = match status {
        Chromium::Downloading { .. } => {
            let percent = text(format!("{}%", status.percent()))
                .font(TextStyle {
                    features: "'tnum' 1",
                    ..type_::UI
                })
                .color(c.muted_foreground);
            (row, percent)
        }
        Chromium::Extracting => (row, spinner(16.0, c.muted_foreground)),
        Chromium::Ready { .. } if state.removing => {
            let ask = CancelOrConfirm::new("settings/chromium", "Remove");
            (row, ask.build(look, remove, keep))
        }
        Chromium::Ready { .. } => (row.on_label(ask), button("Remove").on_press(ask)),
        Chromium::Failed { .. } => (row.on_label(download), button("Retry").on_press(download)),
        Chromium::Absent => (row.on_label(download), button("Download").on_press(download)),
    };
    Some(row.child(control).build(look))
}

fn ask(app: &mut App, _: &mut Tx) {
    app.part_mut::<State>().removing = true;
}

fn keep(app: &mut App, _: &mut Tx) {
    let state = app.part_mut::<State>();
    state.removing = false;
    state.remove_error = None;
}

/// A refusal stays in the row: once the browser has loaded Chromium the way out
/// is to quit and open Dray again.
fn remove(app: &mut App, _: &mut Tx) {
    app.call("chromium_remove", json!({}), |app, reply, tx| match reply {
        Ok(_) => keep(app, tx),
        Err(e) => app.part_mut::<State>().remove_error = Some(error_text(&e)),
    });
}

fn download(app: &mut App, _: &mut Tx) {
    app.call("chromium_download", json!({}), |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("chromium: {}", error_text(&e));
        }
    });
}
