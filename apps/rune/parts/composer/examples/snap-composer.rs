//! `./snap composer`

use ui_base::{Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("empty", |app| {
        app.use_parts(&[&part_composer::Composer]);
        fixture::world(app);
        app.stage((800.0, 140.0), |app| {
            app.draw(Place::Composer(Some("idle"))).unwrap_or_else(rune::el)
        });
    })]);
}
