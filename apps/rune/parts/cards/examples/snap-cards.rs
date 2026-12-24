//! `./snap cards`

use ui_base::{Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_cards::Cards]);
        fixture::world(app);
        app.stage((768.0, 240.0), |app| {
            app.store
                .asks_of("asking")
                .find_map(|a| app.draw(Place::Ask(a)))
                .unwrap_or_else(rune::el)
        });
    })]);
}
