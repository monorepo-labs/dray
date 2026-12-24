//! `./snap pr-panel`

use ui_base::{PanelTab, Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_pr_panel::PrPanel]);
        fixture::world(app);
        app.stage((320.0, 640.0), |app| {
            app.draw(Place::Panel(PanelTab::Pull, "working"))
                .unwrap_or_else(rune::el)
        });
    })]);
}
