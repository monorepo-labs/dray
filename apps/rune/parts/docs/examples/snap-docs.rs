//! `./snap docs`

use ui_base::{PanelTab, Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_docs::Docs]);
        fixture::world(app);
        app.stage((860.0, 640.0), |app| {
            app.draw(Place::Panel(PanelTab::Docs, "working"))
                .unwrap_or_else(rune::el)
        });
    })]);
}
