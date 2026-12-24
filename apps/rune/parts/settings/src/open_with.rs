//! Which app a filename opens in (`openWith.ts`). `ui-open-with` is where the
//! openers belong; until it is written this holds what the setting's row needs.

use base64::Engine;
use rune::{ImageCache, Pixels};
use serde::Deserialize;

/// Which app a *filename* in the transcript opens in, by its path.
pub const OPEN_FILE_KEY: &str = "ade.openFileWith";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Editor,
    Files,
    #[serde(other)]
    Other,
}

/// An installed app a path can be handed to, as `list_open_apps` names it.
#[derive(Clone, Deserialize)]
pub struct App {
    pub path: String,
    pub name: String,
    pub kind: Kind,
    #[serde(default)]
    icon: Option<String>,
    /// The icon decoded, once, when the list lands.
    #[serde(skip)]
    pub picture: Option<Pixels>,
}

impl App {
    /// Reads the `data:` PNG the icon comes as. One that fails draws the plain glyph.
    pub fn decoded(mut self) -> App {
        let data = self.icon.take();
        self.picture = data
            .as_deref()
            .and_then(|url| url.split_once("base64,"))
            .and_then(|(_, data)| base64::engine::general_purpose::STANDARD.decode(data).ok())
            .and_then(|bytes| pixels(&bytes));
        self
    }
}

/// A PNG or JPEG decoded.
pub fn pixels(bytes: &[u8]) -> Option<Pixels> {
    let image = ImageCache::new(std::sync::Arc::new(|| {})).load(bytes);
    image.wait().ok()?;
    Some(image.pixels().clone())
}

/// The apps worth offering for a single file: editors, and the file manager.
/// A terminal has no answer to one.
pub fn choices(apps: &[App]) -> Vec<&App> {
    apps.iter()
        .filter(|a| matches!(a.kind, Kind::Editor | Kind::Files))
        .collect()
}

/// Which of those a filename opens in. An editor no longer installed falls back
/// to the file manager, never to whichever editor leads the list.
pub fn pick<'a>(apps: &'a [App], stored: Option<&str>) -> Option<&'a App> {
    let choices = choices(apps);
    let stored = choices.iter().find(|a| Some(a.path.as_str()) == stored);
    stored.or(choices.iter().find(|a| a.kind == Kind::Files)).copied()
}

/// `openWith.test.ts`: the cases of `fileOpenerChoices` and `pickFileOpener`.
#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn detected() -> Vec<App> {
        let app = |name: &str, kind| json!({ "path": format!("/Applications/{name}.app"), "name": name, "kind": kind, "icon": null, "folders": true });
        serde_json::from_value(json!([
            app("Zed", "editor"),
            app("Cursor", "editor"),
            app("Ghostty", "terminal"),
            app("Finder", "files"),
        ]))
        .expect("the wire's shape")
    }

    fn picked(apps: &[App], stored: Option<&str>) -> Option<String> {
        pick(apps, stored).map(|a| a.name.clone())
    }

    #[test]
    fn choices_drop_terminals_and_keep_the_order() {
        let apps = detected();
        let names: Vec<_> = choices(&apps).iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Zed", "Cursor", "Finder"]);
    }

    #[test]
    fn nothing_stored_is_finder() {
        assert_eq!(picked(&detected(), None).as_deref(), Some("Finder"));
    }

    #[test]
    fn the_stored_editor_is_taken() {
        assert_eq!(
            picked(&detected(), Some("/Applications/Cursor.app")).as_deref(),
            Some("Cursor")
        );
    }

    /// Reseating on whichever editor leads the list would open the wrong app in silence.
    #[test]
    fn a_stored_editor_that_is_gone_is_finder() {
        assert_eq!(
            picked(&detected(), Some("/Applications/Uninstalled.app")).as_deref(),
            Some("Finder")
        );
    }

    #[test]
    fn a_stored_terminal_is_ignored() {
        assert_eq!(
            picked(&detected(), Some("/Applications/Ghostty.app")).as_deref(),
            Some("Finder")
        );
    }

    #[test]
    fn nothing_detected_is_none() {
        assert_eq!(picked(&[], Some("/Applications/Zed.app")), None);
    }

    #[test]
    fn an_editor_that_opens_no_folder_still_opens_a_file() {
        let apps: Vec<App> = serde_json::from_value(json!([
            { "path": "/usr/bin/gedit", "name": "Text Editor", "kind": "editor", "icon": null, "folders": false },
            { "path": "/Finder.app", "name": "Finder", "kind": "files", "icon": null, "folders": true },
        ]))
        .expect("reads");
        assert_eq!(picked(&apps, Some("/usr/bin/gedit")).as_deref(), Some("Text Editor"));
    }
}
