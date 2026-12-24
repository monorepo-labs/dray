//! The plugin marketplace as a server reads it from monorepo-labs/dray-plugins
//! (`lib/pluginMarket.ts`): listing, installing, removing, and how a listing's
//! marks and counts are drawn.
//!
//! One copy for the app. Settings' Sandboxes tab, Settings' trackers and every
//! provider's icon read it, which is why it is not in the part that draws it.

mod count;
mod installed;
mod market;
mod pictures;

pub use count::{count_label, install_count};
pub use installed::{Installed, refresh};
pub use market::{Market, ensure, install, load, remove, show_faces, source};

/// This Mac's own server, as `lib/transport.ts` names it.
pub const LOCAL: &str = "local";

/// `useSyncExternalStore` for a part: what is known now.
pub fn market(app: &ui_base::App) -> Option<&Market> {
    app.part::<Market>()
}

/// Runs `f` on the UI thread after `wait`. Never in a snapshot, which has no clock.
pub fn after(app: &ui_base::App, wait: std::time::Duration, f: impl FnOnce(&mut ui_base::App) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(move |app, _| f(app));
    });
}
