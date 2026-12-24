//! Attaching by picker, paste and drop, the tray, uploads to another machine.
//!
//! What is attached, and its way over, is `ui-attachments`, which the composer
//! and the transcript read too. This draws it.

mod drop;
mod tray;

use rune::{El, KeyEvent, Tx};
use ui_base::{App, Page, Part, Place, Shortcut, Value, pressed};

pub struct Attachments;

impl Part for Attachments {
    fn id(&self) -> &'static str {
        "attachments"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Attachments(of) => Some(tray::draw(app, of)),
            Place::DropToAttach => drop::hint(app),
            Place::Overlay => drop::target(app),
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        if name == "upload_progress" {
            ui_attachments::progress_event(app, payload);
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        // Settings takes every chord but its own few.
        if app.nav.page == Page::Settings || !pressed(app, Shortcut::Attach, key, tx) {
            return false;
        }
        let to = composer(app);
        ui_attachments::pick(to.as_deref(), tx);
        true
    }
}

/// The composer last on screen, which files dropped or picked go to: over a
/// page, that is still the one behind it.
#[derive(Default)]
struct Composer(Option<Shown>);

struct Shown {
    key: Option<String>,
    new_task: bool,
}

fn composer(app: &App) -> Option<String> {
    let shown = app.part::<Composer>().and_then(|c| c.0.as_ref());
    match app.nav.page {
        Page::Task => app.nav.session.clone(),
        // An open draft has a key of its own, which only its composer names.
        Page::NewTask => shown.filter(|s| s.new_task).and_then(|s| s.key.clone()),
        _ => shown.map_or_else(|| app.nav.session.clone(), |s| s.key.clone()),
    }
}
