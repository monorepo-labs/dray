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
pub use installed::{connected_on, copy_on, refresh};
pub use market::{Market, ensure, install, load, remove, show_faces, source};

use rune::El;
use ui_base::App;
use ui_base::cloud::is_plugin;
use ui_base::icons::{self, Ink};

/// This Mac's own server, as `lib/transport.ts` names it.
pub const LOCAL: &str = "local";

/// `useSyncExternalStore` for a part: what is known now.
pub fn market(app: &App) -> Option<&Market> {
    app.part::<Market>()
}

/// A sandbox provider's mark, `name`d. A plugin's is its marketplace listing's own
/// picture, asked for the first time one is drawn, or its letter (`SandboxIcon.tsx`).
pub fn sandbox_icon(app: &App, provider: &str, name: &str, size: f32, ink: impl Into<Ink>) -> El {
    let picture = market(app).and_then(|m| m.listing(provider)?.icon.as_deref());
    let mark = icons::sandbox_icon(app.look(), provider, name, picture, size, ink);
    if !is_plugin(provider) {
        return mark;
    }
    mark.on_mount(|app: &mut App, _| ensure(app))
}
