//! `./snap changes`

use ui_base::{Place, View, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_changes::Changes]);
        fixture::world(app);
        app.stage((860.0, 640.0), |app| {
            app.draw(Place::View(View::Changes, "working")).unwrap_or_else(rune::el)
        });
    })]);
}
