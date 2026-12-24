//! Import, Changelog, Island, Labs and Breaks: five of Settings' tabs.

pub mod breaks;
pub mod changelog;
pub mod import;
pub mod island;
pub mod labs;
mod rows;

use std::time::Duration;

use rune::{El, Tx};
use ui_base::{Action, App, Part, Place};

pub struct SettingsExtras;

impl Part for SettingsExtras {
    fn id(&self) -> &'static str {
        "settings-extras"
    }

    /// Starts the island, or stops it: every launch hands it the reader's key.
    fn init(&self, app: &mut App) {
        island::apply(app);
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let coming = |tab: El, arrive: fn(&mut App), leave: fn(&mut App)| match place {
            Place::SettingsTab(name) => coming(name, tab, arrive, leave),
            _ => tab,
        };
        Some(match place {
            Place::SettingsTab("import") => coming(import::draw(app), import::arrive, import::leave),
            Place::SettingsHeader("import") => import::header(app),
            Place::SettingsTab("changelog") => coming(changelog::draw(app), changelog::load, |_| {}),
            Place::SettingsTab("island") => coming(island::draw(app), island::arrive, island::leave),
            Place::SettingsTab("labs") => coming(labs::draw(app), labs::arrive, labs::leave),
            Place::SettingsTab("breaks") => breaks::draw(app),
            _ => return None,
        })
    }
}

/// A tab that reads as it comes on screen, and forgets as it goes.
/// Keyed by its name, or one tab taking another's place would look like the same one staying.
fn coming(name: &str, tab: El, arrive: fn(&mut App), leave: fn(&mut App)) -> El {
    tab.key(format!("settings/{name}"))
        .on_mount(move |app: &mut App, _: &mut Tx| arrive(app))
        .on_unmount(move |app: &mut App, _: &mut Tx| leave(app))
}

/// Runs `then` on the UI thread after a while. A snapshot's clock stands still, so never there.
fn later(app: &App, wait: Duration, then: impl FnOnce(&mut App) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(move |app, _| then(app));
    });
}

/// Opens a page in the reader's own browser, and not in a task's.
fn open_out(url: &str, tx: &mut Tx) {
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open a link: {e:?}");
    }
}

/// Whose keys, words and rows these are: a Mac's island has some the others lack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    #[default]
    Linux,
}

/// This computer's, or the one a snapshot set.
pub fn os(app: &App) -> Os {
    app.part::<Os>().copied().unwrap_or(if cfg!(target_os = "macos") {
        Os::Mac
    } else if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    })
}

/// The break screen belongs to another part.
fn show_break(app: &mut App, tx: &mut Tx) {
    app.act(Action::ShowBreak, tx);
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime, el};
    use ui_base::json;

    use super::*;

    #[derive(Default)]
    struct Tab(&'static str);

    fn view(app: &App, _: &mut Cx<App>) -> El {
        let tab = app.part::<Tab>().map_or("", |t| t.0);
        let tab = SettingsExtras.draw(Place::SettingsTab(tab), app);
        el().w_full().h_full().children(tab)
    }

    #[test]
    fn one_tab_taking_anothers_place_comes_and_goes() {
        let mut app = App::bare();
        app.answers(&[
            ("island_voice_model", json!({ "state": "ready", "done": 1, "total": 1 })),
            ("island_prefs", json!({ "island.hold": "on" })),
        ]);
        app.part_mut::<Tab>().0 = "island";
        let mut rt = Runtime::new(app, view, (800.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|app, _| {
            assert_eq!(island::pref(app, "island.hold"), Some("on"));
            app.part_mut::<island::Island>().recording = true;
            app.part_mut::<Tab>().0 = "labs";
        });
        rt.frame(0.1);
        rt.update(|app, _| {
            assert!(!app.part_mut::<island::Island>().recording);
            assert!(app.part_mut::<labs::Labs>().model.is_some());
        });
    }
}
