//! `./snap cloud-bots`

use ui_base::{Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_cloud_bots::CloudBots]);
        fixture::world(app);
        app.stage((860.0, 640.0), |app| {
            app.draw(Place::SettingsTab("cloud")).unwrap_or_else(rune::el)
        });
    })]);
}
