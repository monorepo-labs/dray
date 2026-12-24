//! `./snap vault-settings`

use ui_base::{Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_vault_settings::VaultSettings]);
        fixture::world(app);
        app.stage((860.0, 640.0), |app| {
            app.draw(Place::SettingsTab("secrets")).unwrap_or_else(rune::el)
        });
    })]);
}
