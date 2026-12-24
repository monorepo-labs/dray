//! `./snap notices`

use ui_base::{Action, fixture, snapshot};

fn main() {
    snapshot::run(&[("line", |app| {
        app.use_parts(&[&part_notices::Notices]);
        fixture::world(app);
        app.act(
            Action::Notice("Could not settle the task: the server is offline.".into()),
            &mut rune::Tx::default(),
        );
        app.stage((480.0, 160.0), |_| rune::el());
    })]);
}
