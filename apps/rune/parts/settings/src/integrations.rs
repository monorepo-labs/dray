use rune::{El, Side, SurfaceFit, TextStyle, Tx, el, icon, row, text};
use serde_json::json;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Entry, Item, Look, Menu, Size, Variant, spinner};
use ui_base::{App, error_text, type_};

use crate::chromium::Chromium;
use crate::open_with::{self, Kind, OPEN_FILE_KEY};
use crate::rows::{Row, cancel_or_confirm, card as rows_card, detail};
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
    read_apps(app);
    let seen = app.part_mut::<State>().chromium_events;
    app.call("chromium_status", json!({}), move |app, reply, _| {
        let state = app.part_mut::<State>();
        if state.chromium_events == seen {
            // A build with no browser refuses, and has no row.
            state.chromium = reply.ok().as_ref().and_then(Chromium::read);
        }
    });
}

/// An editor installed while Dray runs is found the next time this is asked.
fn read_apps(app: &mut App) {
    app.call("list_open_apps", json!({}), |app, reply, _| {
        let read = reply
            .map_err(|e| error_text(&e))
            .and_then(|v| serde_json::from_value::<Vec<open_with::App>>(v).map_err(|e| e.to_string()));
        let held = &mut app.part_mut::<State>().apps;
        match read {
            Ok(apps) => *held = Some(apps.into_iter().map(open_with::App::decoded).collect()),
            Err(e) => {
                log::warn!("the apps that open a path: {e}");
                held.get_or_insert_default();
            }
        }
    });
}

fn open_files_row(app: &App) -> El {
    let look = app.look();
    let held = state(app).apps.as_deref();
    let apps = held.unwrap_or_default();
    let choices = open_with::choices(apps);
    let pick = open_with::pick(apps, app.prefs.str(OPEN_FILE_KEY));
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
        .children(pick.map(|a| app_icon(look, a)))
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
            read_apps(app);
        });

    if let Some(open) = open {
        let mut entries: Vec<Entry<App>> = Vec::new();
        let mut last = None;
        for a in &choices {
            if last.is_some_and(|kind| kind != a.kind) {
                entries.push(Entry::Dotted);
            }
            last = Some(a.kind);
            let path = a.path.clone();
            let mut item = Item::new(a.name.as_str())
                .leading(app_icon(look, a))
                .on_select(move |app: &mut App, _| app.prefs.set(OPEN_FILE_KEY, path.as_str()));
            if pick.is_some_and(|p| p.path == a.path) {
                item = item.trailing(icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground")));
            }
            entries.push(item.into());
        }
        app.float(|layer| {
            Menu::new(format!("{MENU}/menu"), open.at.clone(), entries)
                .align_end()
                .hug()
                .build(look, layer, |app, _| app.menu = None)
        });
    }
    Row::new("open-with", &dray::DOCUMENT, "Open files with")
        .description(look, reason)
        .build(look, Some(button))
}

/// The app's own icon, or a plain window where none could be read.
fn app_icon(look: &Look, app: &open_with::App) -> El {
    match &app.picture {
        Some(picture) => el().size(16.0, 16.0).pixels_fit(picture, SurfaceFit::Fit),
        None => icon(&lucide::APP_WINDOW, 16.0).color(look.c.foreground),
    }
}

fn browser_row(app: &App) -> Option<El> {
    let look = app.look();
    let state = state(app);
    let status = state.chromium.as_ref()?;
    let c = look.c;
    let row = Row::new("chromium", &dray::GLOBE, "Browser");
    let row = match &state.remove_error {
        Some(e) => row.description_el(Some(detail(e.as_str()).color(c.destructive))),
        None if state.removing => row.description(
            look,
            Some("Chromium will be downloaded again the next time Dray starts."),
        ),
        None => row.description(look, Some(status.describe())),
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
            (row, cancel_or_confirm(look, "chromium", "Remove", true, keep, remove))
        }
        Chromium::Ready { .. } => (row.on_label(ask), button("Remove").on_press(ask)),
        Chromium::Failed { .. } => (row.on_label(download), button("Retry").on_press(download)),
        Chromium::Absent => (row.on_label(download), button("Download").on_press(download)),
    };
    Some(row.build(look, Some(control)))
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
