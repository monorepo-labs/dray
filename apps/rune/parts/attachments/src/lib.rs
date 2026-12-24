//! Attaching by picker, paste and drop, the tray, uploads to another machine.
//!
//! What is attached, and its way over, is `ui-attachments`, which the composer
//! and the transcript read too. This draws it.

mod drop;
mod tray;

use rune::{El, KeyEvent, Tx};
use ui_base::{App, Page, Part, Place, Shortcut, Value, View, pressed};

pub struct Attachments;

impl Part for Attachments {
    fn id(&self) -> &'static str {
        "attachments"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Attachments(of) => Some(tray::draw(app, of)),
            Place::DropToAttach => drop::hint(app),
            _ => None,
        }
    }

    fn window(&self, window: El, app: &App) -> El {
        drop::target(window, app)
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        if name == "upload_progress" {
            ui_attachments::progress_event(app, payload);
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        // Settings takes every chord but its own few.
        if app.nav.page == Page::Settings {
            return false;
        }
        let Some(to) = composer(app).filter(|_| pressed(app, Shortcut::Attach, key, tx)) else {
            return false;
        };
        ui_attachments::pick(to.as_deref(), tx);
        true
    }
}

/// The composer on screen, or behind Settings, which hides what it covers
/// rather than closing it.
#[derive(Default)]
struct Composer(Option<Shown>);

struct Shown {
    key: Option<String>,
    new_task: bool,
}

/// The tray files dropped or picked go to: `None` where no composer is up, since
/// they would go out unseen with the next prompt.
fn composer(app: &App) -> Option<Option<String>> {
    let shown = app.part::<Composer>().and_then(|c| c.0.as_ref());
    match app.nav.page {
        Page::Task => (app.nav.view == View::Chat).then(|| app.nav.session.clone()),
        // An open draft has a key of its own, which only its composer names.
        Page::NewTask => Some(shown.filter(|s| s.new_task).and_then(|s| s.key.clone())),
        Page::Settings => shown.map(|s| s.key.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
