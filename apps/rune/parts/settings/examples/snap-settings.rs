//! `./snap settings`

use ui_base::{Page, Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_settings::Settings]);
        fixture::world(app);
        app.stage((860.0, 640.0), |app| {
            app.draw(Place::Page(Page::Settings)).unwrap_or_else(rune::el)
        });
    })]);
}
