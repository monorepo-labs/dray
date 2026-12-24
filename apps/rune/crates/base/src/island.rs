//! What the rest of the app asks of Dray Island. Its settings are `parts/settings-extras`.

use serde_json::json;

use crate::App;

pub const ENABLED: &str = "ade.islandEnabled";

/// The reader's switch. It says nothing of an island they quit: ask [`takes`] for that.
pub fn enabled(app: &App) -> bool {
    app.prefs.bool(ENABLED).unwrap_or(true)
}

/// Whether the island is up to take what would be a banner. A failed ask reads
/// as no island, so a banner is never the one lost to doubt.
///
/// `local`: the session lives on this computer. Off a Mac the island reads no
/// other machine's, so theirs keep their banner.
pub fn takes(app: &mut App, local: bool, land: impl FnOnce(&mut App, bool) + Send + 'static) {
    if !(cfg!(target_os = "macos") || local) || !enabled(app) {
        return land(app, false);
    }
    app.call("island_running", json!({}), |app, reply, _| {
        land(app, reply.is_ok_and(|up| up == true))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(app: &mut App, local: bool) -> bool {
        let (send, got) = std::sync::mpsc::channel();
        takes(app, local, move |_, up| send.send(up).unwrap());
        got.try_recv().unwrap()
    }

    #[test]
    fn a_banner_goes_to_an_island_that_is_up() {
        let mut app = App::bare();
        assert!(!asks(&mut app, true), "a failed ask is no island");
        app.answers(&[("island_running", json!(true))]);
        assert!(asks(&mut app, true));
        assert_eq!(asks(&mut app, false), cfg!(target_os = "macos"));
        app.prefs.set(ENABLED, false);
        assert!(!asks(&mut app, true));
    }
}
