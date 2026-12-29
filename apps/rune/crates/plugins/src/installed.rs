//! What each server has installed and holds a key for, off the cloud store
//! (`useSandboxPlugins` and `useProvidersOn` of `lib/byoBoat.ts`).

use rune::Tx;
use ui_base::App;

/// Plugin `id` as `server` has it: the marketplace commit it was installed
/// from, or `None` inside for one added from a folder or git. `None` where it isn't.
pub fn copy_on(app: &App, server: &str, id: &str) -> Option<Option<String>> {
    Some(app.cloud.plugin_of(id)?.copy_on(server)?.listed.clone())
}

/// Whether `server` itself holds a key for provider `id`, never another server.
pub fn connected_on(app: &App, server: &str, id: &str) -> bool {
    app.cloud.providers_on(server).iter().any(|p| p == id)
}

/// Reads again what is installed and connected, then runs `done`.
pub fn refresh(app: &mut App, done: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    app.wait(app.cloud.refresh_sandboxes(), |app, _, tx| done(app, tx));
}
