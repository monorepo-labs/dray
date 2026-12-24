use std::collections::HashMap;

use rune::Tx;
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::{App, error_text};

use crate::launch::native;

/// Which run of the menu an app belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Editor,
    Terminal,
    /// Finder, or what stands for it.
    Files,
}

/// An installed app a path can be handed to.
#[derive(Clone, Deserialize)]
pub struct ExternalApp {
    /// Its address everywhere: two builds of one editor differ by this alone.
    pub path: String,
    pub name: String,
    pub kind: Kind,
    /// Its icon, as a `data:` URL.
    pub icon: Option<String>,
    /// Whether it opens a folder. Some editors take files alone.
    pub folders: bool,
}

type Then = Box<dyn FnOnce(&mut App, &mut Tx) + Send>;

/// What this crate remembers.
#[derive(Default)]
pub(crate) struct OpenWith {
    /// The last list read, or `None` before the first.
    apps: Option<Vec<ExternalApp>>,
    /// Who waits on the scan that is out. `None` while none is.
    waiting: Option<Vec<Then>>,
    /// The buttons whose last press failed a moment ago: which failure it was, and why.
    pub(crate) failed: HashMap<String, (u64, String)>,
    pub(crate) fails: u64,
    /// The button that failed under the pointer or the focus still on it. Its
    /// tooltip stays shut after the failure goes, until that leaves.
    pub(crate) hushed: Option<String>,
}

/// The last list read, `None` until there is one. Never trusted for long: every
/// button asks again when it appears and when its menu opens.
pub fn apps(app: &App) -> Option<&[ExternalApp]> {
    app.part::<OpenWith>()?.apps.as_deref()
}

/// Reads the list again.
pub fn refresh(app: &mut App) {
    load(app, |_, _| {});
}

/// Reads the list again and runs `then`. A read already out answers this one too.
pub fn load(app: &mut App, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let held = app.part_mut::<OpenWith>();
    if let Some(waiting) = &mut held.waiting {
        return waiting.push(Box::new(then));
    }
    held.waiting = Some(vec![Box::new(then)]);
    let read = |list: Value| serde_json::from_value::<Vec<ExternalApp>>(list).map_err(|e| e.to_string());
    if app.handle().is_some() {
        let scan = async move {
            let found = ui_base::dray_core::apps::list_open_apps().await;
            read(serde_json::to_value(found).map_err(|e| e.to_string())?)
        };
        // A task of its own: a scan that panicked must still land, or every later one waits on it.
        let scan = async { tokio::spawn(scan).await.unwrap_or_else(|e| Err(e.to_string())) };
        native(app, scan, land);
    } else {
        app.call("list_open_apps", json!({}), move |app, reply, tx| {
            land(app, reply.map_err(|e| error_text(&e)).and_then(read), tx);
        });
    }
}

fn land(app: &mut App, list: Result<Vec<ExternalApp>, String>, tx: &mut Tx) {
    let held = app.part_mut::<OpenWith>();
    match list {
        Ok(list) => held.apps = Some(list),
        Err(e) => log::warn!("could not list the apps that open a path: {e}"),
    }
    for then in held.waiting.take().unwrap_or_default() {
        then(app, tx);
    }
}
