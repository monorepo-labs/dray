//! `./snap tabs`

use ui_base::{Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_tabs::Tabs]);
        fixture::world(app);
        app.stage((860.0, 36.0), |app| app.draw(Place::Titlebar).unwrap_or_else(rune::el));
    })]);
}
