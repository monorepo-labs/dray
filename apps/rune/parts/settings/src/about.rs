use std::sync::OnceLock;

use rune::{Cursor, El, Icon, Pixels, Side, SurfaceFit, Tx, el, image, row, text};
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Button, Look, Size, Variant, spinner, switch};
use ui_base::store::LOCAL;
use ui_base::{Action, App, ManualCheck, UpdateStatus, Updater, error_text, radius, type_};
use ui_settings_rows::{CancelOrConfirm, IconTile, LinkRow, Section, SettingRow, card, note, notes};

use crate::composer::unread;
use crate::{Analytics, State, pick, state};

const CONTACT_URL: &str = "https://x.com/yogesharc";
/// The privacy page's list of every analytics event, error reports included.
const TRACKED_URL: &str = "https://www.drayhq.com/docs/reference/privacy#what-is-sent";
const REPO_URL: &str = "https://github.com/monorepo-labs/dray";
const ISSUES_URL: &str = "https://github.com/monorepo-labs/dray/issues/new";
const SPONSOR_URL: &str = "https://www.drayhq.com/support";

const CHANNEL_KEY: &str = "ade.updateChannel";
/// The beta switch, and the question that takes its place.
const CHANNEL: &str = "settings/beta";

/// Shipped rather than fetched, so the row is whole offline.
pub fn avatar() -> Option<Pixels> {
    let bytes = include_bytes!("../../../../desktop/src/assets/avatars/rauchg.jpg");
    let picture = image::raster_rgba_contain(bytes, 96, 96, image::ImageLimits::new());
    let (width, height, rgba) = picture
        .inspect_err(|e| log::warn!("the supporter's picture: {e}"))
        .ok()?;
    Some(Pixels::from_rgba(width, height, rgba))
}

/// Dray's own version, read where the React app reads it.
fn version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| {
        let conf = include_str!("../../../../desktop/src-tauri/tauri.conf.json");
        let conf: Value = serde_json::from_str(conf).unwrap_or_default();
        conf["version"].as_str().unwrap_or_default().to_owned()
    })
}

pub fn cards(app: &App) -> Vec<El> {
    let look = app.look();
    vec![
        card(
            look,
            [updates_row(app), beta_row(app), changelog_row(look), analytics_row(app)],
        ),
        Section::new("Support").child(card(look, support(app))).build(look),
        Section::new("Feedback").child(card(look, feedback(look))).build(look),
        notes([
            note(
                look,
                &lucide::CHART_COLUMN,
                "Analytics are anonymous counts. Never your prompts or code",
            ),
            note(look, &lucide::STAR, made_by(look)),
        ]),
    ]
}

fn outline(look: &Look, key: &str, label: &str) -> El {
    Button::new(format!("settings/{key}"))
        .label(label)
        .variant(Variant::Outline)
        .size(Size::Sm)
        .build(look)
}

/// The one button's label, which is the whole of the updater's state.
fn update_label(updater: &Updater) -> String {
    match (&updater.status, updater.manual) {
        (Some(UpdateStatus::Ready { version, .. }), _) => format!("Restart to update (v{version})"),
        (Some(UpdateStatus::Downloading { percent: None, .. }), _) => "Downloading…".into(),
        (Some(UpdateStatus::Downloading { percent: Some(n), .. }), _) => format!("Downloading {n}%"),
        (None, ManualCheck::Checking) => "Checking…".into(),
        (None, ManualCheck::UpToDate) => "Up to date".into(),
        (None, ManualCheck::Failed) => "Couldn't check".into(),
        (None, _) => "Check for updates".into(),
    }
}

/// It draws whatever the updater is doing, not only what this button started.
fn updates_row(app: &App) -> El {
    let look = app.look();
    let quiet = Updater::default();
    let updater = app.part::<Updater>().unwrap_or(&quiet);
    let ready = matches!(updater.status, Some(UpdateStatus::Ready { .. }));
    let checking = updater.manual == ManualCheck::Checking;
    // Installing starts the app again, which would end a turn on this machine.
    let blocked = ready && turn_running(app);
    let still = !ready && (checking || updater.status.is_some());

    let label = update_label(updater);
    let button = Button::new("settings/updates")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .disabled(still);
    let button = if checking && !ready {
        let style = type_::medium(rune::TextStyle {
            size: 12.8,
            line_height: 20.0,
            ..type_::UI
        });
        let words = text(label.as_str()).font(style).color(look.c.foreground);
        let face = row()
            .items_center()
            .gap(4.0)
            .child(spinner(14.0, look.c.foreground))
            .child(words);
        button.name(label).trailing(face)
    } else {
        button.label(label)
    }
    .build(look);
    let press = move |app: &mut App, tx: &mut Tx| {
        if !ready {
            app.act(Action::CheckUpdates { by_hand: true }, tx);
        } else if !blocked {
            app.act(Action::InstallUpdate, tx);
        }
    };
    let button = if blocked {
        // Dimmed but not disabled, which would take the tooltip saying why.
        button
            .dim(0.5)
            .aria_disabled(true)
            .cursor(Cursor::Default)
            .help("Waiting for the turn running on this machine to finish.")
            .help_side(Side::Top)
    } else {
        button
    };
    let row = SettingRow::new("settings/updates/label", "Updates")
        .icon(&dray::REFRESH)
        .description(updater.manual.failure().unwrap_or(version()));
    let row = if still { row } else { row.on_label(press) };
    row.child(button.on_press(press)).build(look)
}

/// Any session mid-turn on this machine, not only the open one.
fn turn_running(app: &App) -> bool {
    let store = &app.store;
    let held = store.sessions.iter().chain(store.settled.iter().flatten());
    held.into_iter()
        .any(|i| store.status(i) == SessionStatus::InProgress && store.server_of(&i.session_id) == LOCAL)
}

/// The switch only asks: the app starts fetching another build on its own once it moves.
fn beta_row(app: &App) -> El {
    let look = app.look();
    let row = SettingRow::new("settings/beta/label", "Beta updates").icon(&dray::FLASK);
    if let Some(next) = state(app).channel {
        let line = match next {
            "beta" => "Get new versions early, before they're fully tested.",
            _ => "Back to stable releases.",
        };
        let ask = CancelOrConfirm::new(CHANNEL, "Confirm").harmless();
        return row
            .description(line)
            .child(ask.build(look, move_channel, keep_channel))
            .build(look);
    }
    let on = app.prefs.str(CHANNEL_KEY) == Some("beta");
    let ask = move |app: &mut App, tx: &mut Tx| {
        app.part_mut::<State>().channel = Some(if on { "stable" } else { "beta" });
        CancelOrConfirm::focus(tx, CHANNEL);
    };
    let toggle = switch(look, CHANNEL, "Beta updates", on).on_press(ask);
    row.on_label(ask).child(toggle).build(look)
}

fn keep_channel(app: &mut App, _: &mut Tx) {
    app.part_mut::<State>().channel = None;
}

fn move_channel(app: &mut App, tx: &mut Tx) {
    if let Some(next) = app.part_mut::<State>().channel.take() {
        app.prefs.set(CHANNEL_KEY, next);
        app.act(Action::CheckUpdates { by_hand: false }, tx);
    }
}

fn changelog_row(look: &Look) -> El {
    let open = |app: &mut App, _: &mut Tx| pick(app, "changelog");
    SettingRow::new("settings/changelog/label", "What's new")
        .icon(&dray::CHANGELOG)
        .on_label(open)
        .child(outline(look, "changelog", "View changelog").on_press(open))
        .build(look)
}

pub fn read(app: &mut App) {
    app.call("analytics_setting", json!({}), |app, reply, _| land(app, reply));
}

fn land(app: &mut App, reply: ui_base::Reply) {
    let read = reply
        .map_err(|e| error_text(&e))
        .and_then(|v| Analytics::deserialize(v).map_err(|e| e.to_string()));
    match read {
        Ok(now) => app.part_mut::<State>().analytics = Some(now),
        Err(e) => log::warn!("analytics setting: {e}"),
    }
}

/// The analytics opt-out, which the server owns. Drawn from its answer, so a
/// failed write leaves the switch where the truth is.
fn analytics_row(app: &App) -> El {
    let look = app.look();
    let held = state(app).analytics;
    let on = held.is_some_and(|a| a.enabled);
    let locked = held.is_some_and(|a| a.locked);
    let tracked = Button::new("settings/tracked")
        .label("What's tracked")
        .icon(&lucide::EXTERNAL_LINK)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .muted()
        .build(look)
        .pl(8.0)
        .on_press(|_: &mut App, tx: &mut Tx| open_url(TRACKED_URL, tx));
    let set = move |app: &mut App, _: &mut Tx| {
        app.call("set_analytics_enabled", json!({ "on": !on }), |app, reply, _| {
            land(app, reply)
        });
    };
    let toggle = switch(look, "settings/analytics", "Share usage analytics", on);
    let mut row = SettingRow::new("settings/analytics/label", "Share usage analytics")
        .icon(&dray::CHART)
        .trailing(tracked);
    if locked {
        row = row.description("Turned off by DRAY_NO_ANALYTICS.");
    }
    if held.is_none() || locked {
        return row.child(unread(toggle)).build(look);
    }
    row.on_label(set).child(toggle.on_press(set)).build(look)
}

/// A row that opens `url` in the reader's own browser.
fn link(look: &Look, row: LinkRow, url: &'static str) -> El {
    row.build(look)
        .on_press(move |_: &mut App, tx: &mut Tx| open_url(url, tx))
}

fn page(look: &Look, glyph: &'static Icon, title: &str, url: &'static str) -> El {
    let tile = IconTile::new(glyph).build(look);
    link(look, LinkRow::new(format!("settings/link/{title}"), tile, title), url)
}

fn open_url(url: &str, tx: &mut Tx) {
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open {url}: {e:?}");
    }
}

struct Supporter {
    name: &'static str,
    note: &'static str,
    url: &'static str,
}

/// Who sponsors Dray, the landing page's "Supported by" list, kept in step by hand.
const SUPPORTER: Supporter = Supporter {
    name: "Guillermo Rauch",
    note: "Vercel CEO · OSS Grants",
    url: "https://x.com/rauchg",
};

fn support(app: &App) -> [El; 3] {
    let look = app.look();
    let face = match &state(app).avatar {
        Some(picture) => el()
            .size(32.0, 32.0)
            .shrink_by(0.0)
            .radius(radius::LG)
            .pixels_fit(picture, SurfaceFit::Fill),
        None => {
            let letters = text(initials(SUPPORTER.name)).font(type_::medium(type_::XS));
            IconTile::new(letters.color(look.c.foreground)).build(look)
        }
    };
    let Supporter { name, note, url } = SUPPORTER;
    [
        page(look, &dray::HEART, "Sponsor", SPONSOR_URL),
        page(look, &dray::STAR, "Star on GitHub", REPO_URL),
        link(
            look,
            LinkRow::new("settings/link/supporter", face, name).detail(note),
            url,
        ),
    ]
}

/// "Guillermo Rauch" → "GR", for a supporter with no picture.
fn initials(name: &str) -> String {
    let firsts = name.split_whitespace().take(2).filter_map(|w| w.chars().next());
    firsts.flat_map(char::to_uppercase).collect()
}

/// An issue leads, since the next person with the same bug can find one.
fn feedback(look: &Look) -> [El; 2] {
    [
        page(look, &dray::ISSUE, "Open an issue", ISSUES_URL),
        page(look, &dray::CHAT, "Message me", CONTACT_URL),
    ]
}

fn made_by(look: &Look) -> El {
    let words = |s: &str| text(s).font(type_::XS);
    let line = el()
        .h(1.0)
        .fill(look.c.foreground)
        .pin(Some(0.0), None, Some(0.0), Some(-1.0))
        .group_opacity(0.0, 1.0);
    let name = row()
        .key("settings/yogesh")
        .role("button")
        .label("Yogesh")
        .cursor(Cursor::Pointer)
        .hover_group_pointer()
        .child(words("Yogesh").color(look.c.foreground))
        .child(line)
        .on_press(|_: &mut App, tx: &mut Tx| open_url(CONTACT_URL, tx));
    row()
        .child(words("Dray is free and open source. Made by ").color(look.c.muted_foreground))
        .child(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_supporter_with_no_picture_has_initials() {
        assert_eq!(initials("Guillermo Rauch"), "GR");
        assert_eq!(initials("ada"), "A");
    }

    #[test]
    fn the_button_says_what_the_updater_is_doing() {
        let label = |status, manual| update_label(&Updater { status, manual });
        let version = String::from("0.53.0");
        let loading = |percent| {
            Some(UpdateStatus::Downloading {
                version: version.clone(),
                percent,
            })
        };
        let ready = Some(UpdateStatus::Ready {
            version: version.clone(),
            notes: None,
        });
        assert_eq!(label(ready, ManualCheck::Checking), "Restart to update (v0.53.0)");
        assert_eq!(label(loading(None), ManualCheck::Checking), "Downloading…");
        assert_eq!(label(loading(Some(42)), ManualCheck::Idle), "Downloading 42%");
        assert_eq!(label(None, ManualCheck::Checking), "Checking…");
        assert_eq!(label(None, ManualCheck::UpToDate), "Up to date");
        assert_eq!(label(None, ManualCheck::Failed), "Couldn't check");
        for rest in [
            ManualCheck::Idle,
            ManualCheck::InstallFailed,
            ManualCheck::RelaunchFailed,
        ] {
            assert_eq!(label(None, rest), "Check for updates");
        }
    }

    #[test]
    fn the_version_is_the_apps() {
        assert_eq!(version().split('.').count(), 3, "{}", version());
    }
}
