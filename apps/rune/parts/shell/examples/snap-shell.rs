//! `./snap shell`. The other places are stand-ins: a part draws only itself.

use ui_base::{App, Part, Place, fixture, snapshot, stand_in};

struct Rest;

impl Part for Rest {
    fn id(&self) -> &'static str {
        "rest"
    }

    fn draw(&self, place: Place, app: &App) -> Option<rune::El> {
        let name = match place {
            Place::Sidebar => "The sidebar",
            Place::Page(_) | Place::View(..) => "The main column",
            Place::RightPanel(_) => "The panel",
            _ => return None,
        };
        Some(stand_in(app.look(), name))
    }
}

fn setup(app: &mut App) {
    app.use_parts(&[&part_shell::Shell, &Rest]);
    fixture::world(app);
    app.stage((1200.0, 800.0), |app| app.draw(Place::Frame).unwrap_or_else(rune::el));
}

fn main() {
    snapshot::run(&[
        ("default", setup),
        ("sidebar-shut", |app| {
            setup(app);
            app.prefs.set("ade.sidebarCollapsed", true);
        }),
        ("panel", |app| {
            setup(app);
            app.open("idle");
            app.nav.panel = Some(ui_base::PanelTab::Tasks);
        }),
    ]);
}
