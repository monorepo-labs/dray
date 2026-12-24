use std::collections::HashMap;

use base64::Engine;
use rune::{Color, El, Pixels, SurfaceFit, Tx, el, icon, image};
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::{App, error_text, icons::lucide};

use crate::launch::native;

/// Twice an icon's 16 points on a 2x screen, and what the core reads them at.
const ICON_PX: u32 = 64;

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
    #[serde(skip)]
    pub(crate) picture: Option<Pixels>,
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
    // Icons are decoded off the UI thread; one already decoded is kept, or every
    // opening of the menu would upload the lot again.
    let had: Vec<_> = held.apps.iter().flatten().cloned().collect();
    let read = move |list: Value| {
        let mut list: Vec<ExternalApp> = serde_json::from_value(list).map_err(|e| e.to_string())?;
        for app in &mut list {
            let kept = had.iter().find(|a| a.path == app.path && a.icon == app.icon);
            app.picture = match kept {
                Some(kept) => kept.picture.clone(),
                None => app.icon.as_deref().and_then(picture),
            };
        }
        Ok(list)
    };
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

/// The picture in a `data:` URL, PNG or SVG, small enough to hold for good.
pub(crate) fn picture(url: &str) -> Option<Pixels> {
    let (head, body) = url.strip_prefix("data:")?.split_once(',')?;
    let mime = head.strip_suffix(";base64")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(body).ok()?;
    let decoded = if mime == "image/svg+xml" {
        image::svg_rgba_with_options(&bytes, &image::SvgRasterOptions::new(ICON_PX))
    } else {
        image::raster_rgba_contain(&bytes, ICON_PX, ICON_PX, image::ImageLimits::new())
    };
    match decoded {
        Ok((width, height, rgba)) => Some(Pixels::from_rgba(width, height, rgba)),
        Err(e) => {
            log::warn!("an app's icon would not draw: {e}");
            None
        }
    }
}

/// `AppIcon.tsx`: the app's own icon, or a window glyph in the text's colour where it has none.
pub fn app_icon(app: &ExternalApp, size: f32, ink: Color) -> El {
    match &app.picture {
        Some(picture) => el().size(size, size).pixels_fit(picture, SurfaceFit::Fit).a11y_hidden(),
        None => icon(&lucide::APP_WINDOW, size).color(ink),
    }
}
