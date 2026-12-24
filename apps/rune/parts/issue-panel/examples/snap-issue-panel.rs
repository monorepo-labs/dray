//! `./snap issue-panel`

use ui_base::{PanelTab, Place, fixture, snapshot};

fn main() {
    snapshot::run(&[("default", |app| {
        app.use_parts(&[&part_issue_panel::IssuePanel]);
        fixture::world(app);
        app.stage((320.0, 640.0), |app| {
            app.draw(Place::Panel(PanelTab::Issue, "working"))
                .unwrap_or_else(rune::el)
        });
    })]);
}
