//! `./snap sidebar`

use ui_base::kit::At;
use ui_base::{App, Place, fixture, json, snapshot};

fn setup(app: &mut App) {
    app.use_parts(&[&part_sidebar::Sidebar]);
    fixture::world(app);
    app.nav.page = ui_base::Page::Task;
    app.nav.session = Some("idle".into());
    app.stage((280.0, 764.0), |app| app.draw(Place::Sidebar).unwrap_or_else(rune::el));
}

fn main() {
    snapshot::run(&[
        ("live", setup),
        ("menu", |app| {
            setup(app);
            app.open_menu("session/idle", At::Point(60.0, 380.0));
        }),
        ("empty", |app| {
            setup(app);
            app.store.land_sessions(json!([]));
            app.store.land_bots(json!([]));
        }),
    ]);
}
