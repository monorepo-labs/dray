//! `./snap base`: what the base draws itself, over a list standing in for the sidebar's.

use ui_base::rune::{self, El, Tx, col, el, row, text};
use ui_base::{Action, App, Cover, Part, Place, fade, fixture, snapshot, stand_in, type_};

struct List;

#[derive(Default)]
struct Broken(bool);

const ROWS: [&str; 6] = ["pinned", "asking", "done", "working", "idle", "site"];

impl Part for List {
    fn id(&self) -> &'static str {
        "list"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Frame = place else { return None };
        assert!(!app.part::<Broken>().is_some_and(|b| b.0), "a scene that cannot draw");
        let look = app.look();
        let line = |id: &&str| {
            let title = app.store.session(id).map_or("", |s| s.title.as_str());
            let picked = app.selected() == Some(*id);
            let id = id.to_string();
            row()
                .key(format!("row/{id}"))
                .w_full()
                .h(32.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(8.0)
                .fill(if picked {
                    fade(look.c.foreground, 0.08)
                } else {
                    rune::Color::TRANSPARENT
                })
                .child(
                    text(title)
                        .font(type_::UI)
                        .color(look.c.foreground)
                        .truncate()
                        .grow(1.0),
                )
                .children(app.jump_badge(&id))
                .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Open(id.clone()), tx))
        };
        let list = col()
            .w(260.0)
            .h_full()
            .px(8.0)
            .py(8.0)
            .fill(look.c.card)
            .children(ROWS.iter().map(line));
        let page = el().grow(1.0).h_full().child(stand_in(look, "The main column"));
        Some(row().w_full().h_full().fill(look.c.background).child(list).child(page))
    }

    fn jump_rows(&self, _: &App) -> Option<Vec<String>> {
        Some(ROWS.map(String::from).to_vec())
    }
}

/// Stands in front of the app, as the sign-in gate does.
struct Gate;

impl Part for Gate {
    fn id(&self) -> &'static str {
        "gate"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Cover).then(|| stand_in(app.look(), "The gate"))
    }

    fn cover(&self, _: &App) -> Option<Cover> {
        Some(Cover::Instead)
    }
}

fn setup(app: &mut App) {
    app.use_parts(&[&List]);
    fixture::world(app);
}

fn main() {
    snapshot::run(&[
        ("default", setup),
        ("jump-badges", |app| {
            setup(app);
            app.show_jump();
        }),
        ("crash", |app| {
            setup(app);
            app.part_mut::<Broken>().0 = true;
        }),
        ("gate", |app| {
            app.use_parts(&[&List, &Gate]);
            fixture::world(app);
        }),
    ]);
}
