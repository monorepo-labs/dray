//! `ModelLibraryDialog.tsx`: every model the agent lists, where the picker draws
//! only the ones switched on here. It switches and never picks, or there would be
//! no way to say "next time, this one" without moving the task onto it.

use rune::{El, LoopSpec, ScrollSpec, Side, TextEdit, Tx, col, icon, row, text};
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::Model;
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Dialog, Input, Size, Variant, outline, switch, title};
use ui_base::{App, radius, shortlist, type_};

use crate::State;
use crate::binding::{Binding, For};

const KEY: &str = "model-library";
const ABOUT: &str = "Turn on the ones you work with. Only those show in the picker.";

/// The dialog while it is up.
pub struct Library {
    /// The picker it was opened from, by its menu's id.
    pub of: &'static str,
    pub query: TextEdit,
}

impl Library {
    pub fn new(of: &'static str) -> Library {
        let query = TextEdit::new("");
        Library { of, query }
    }

    /// Puts it up on the search it was last left on.
    pub fn open(app: &mut App, of: &'static str) {
        let state = app.part_mut::<State>();
        let mut library = Library::new(of);
        library.query = state.searched.remove(of).unwrap_or(library.query);
        state.library = Some(library);
    }

    fn close(app: &mut App) {
        let state = app.part_mut::<State>();
        if let Some(shut) = state.library.take() {
            state.searched.insert(shut.of, shut.query);
        }
    }
}

/// Floats it over the picker it belongs to.
pub fn float(app: &App, of: &For, bound: &Binding) {
    let library = app.part::<State>().and_then(|s| s.library.as_ref());
    let Some(library) = library.filter(|l| l.of == of.id()) else {
        return;
    };
    let (look, c) = (app.look(), &app.look().c);
    let title = text("Models")
        .font(type_::medium(type_::UI))
        .color(look.var("--popover-foreground"));
    let about = text(ABOUT).font(type_::UI).color(c.muted_foreground).wrap();
    let id = of.id();
    let height = app.window.get().size.1 * 0.7;
    app.float(|layer| {
        Dialog::new(KEY, "Models")
            .heading(row().px(20.0).pt(20.0).child(title.selectable(true)))
            .described(ABOUT, row().px(20.0).child(about.selectable(true).shrink()))
            .padding(0.0)
            .gap(12.0)
            .width(480.0)
            .max_height(height)
            .child(search(app, of, bound, &library.query))
            .child(list(app, bound, &library.query.text))
            .build(look, layer, move |app: &mut App, _: &mut Tx| {
                Library::close(app);
                // Back in the menu, where what was just switched on waits.
                app.open_menu(id, At::Key(id.into(), Side::Bottom));
            });
    });
}

fn search(app: &App, of: &For, bound: &Binding, query: &TextEdit) -> El {
    let (look, muted) = (app.look(), app.look().c.muted_foreground);
    let glyph = icon(&lucide::REFRESH_CW, 14.0)
        .color(muted)
        .group_color(look.c.foreground);
    let of = of.clone();
    let refresh = Button::new("model-library/refresh")
        .name("Refresh")
        .leading(match bound.loading {
            true => glyph.looping(LoopSpec::rotation(1.0)),
            false => glyph,
        })
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .build(look)
        .size(24.0, 24.0)
        .on_press(move |app: &mut App, _: &mut Tx| of.refresh(app));
    let refresh = title(refresh, "Refresh");
    let field = Input::new("model-library/search", query, "Search models")
        .font(type_::UI)
        .plain();
    let field = field.build(look, |field| {
        field
            .autofocus()
            .select_all_on_focus(true)
            .on_edit_opt(|app: &mut App| Some(&mut app.part_mut::<State>().library.as_mut()?.query))
    });
    row()
        .h(36.0)
        .shrink_by(0.0)
        .px(20.0)
        .gap(8.0)
        .items_center()
        .child(icon(&lucide::SEARCH, 16.0).color(muted))
        .child(field.grow(1.0).min_w(0.0))
        .child(refresh)
}

fn list(app: &App, bound: &Binding, query: &str) -> El {
    let c = &app.look().c;
    let said = |words: String| text(words).font(type_::UI).color(c.muted_foreground);
    let found = bound.models.iter().filter(|m| shortlist::matches_query(m, query));
    let groups = shortlist::by_provider(found);
    let mut all = col()
        .key("model-library/list")
        .w_full()
        .shrink()
        .min_h(0.0)
        .px(8.0)
        .pb(16.0)
        .scroll(ScrollSpec::default());
    if groups.is_empty() {
        let why = match (bound.loading, bound.models.is_empty()) {
            (true, _) => "Reading the model list…".into(),
            (_, true) => "No models reported. Log in and refresh.".into(),
            _ => format!("Nothing matches “{query}”."),
        };
        let why = said(why).align(rune::Align::Center).wrap().w_full();
        return all.child(row().w_full().px(12.0).py(24.0).child(why));
    }
    let stars = shortlist::stars(app, bound.harness);
    let named = groups.len() > 1;
    for (provider, models) in groups {
        let heading = named.then(|| row().px(12.0).pt(8.0).pb(4.0).child(said(provider.into())));
        let rows = models
            .into_iter()
            .map(|m| line(app, bound.harness, m, stars.contains(&m.id)));
        all = all.child(col().w_full().mb(4.0).children(heading).children(rows));
    }
    all
}

/// One model. The whole row is its switch.
fn line(app: &App, harness: Harness, model: &Model, on: bool) -> El {
    let look = app.look();
    let id = model.id.clone();
    let label = text(&model.label)
        .font(type_::UI)
        .color(look.var("--popover-foreground"))
        .truncate()
        .min_w(0.0)
        .shrink();
    let track = switch(look, "track", &model.label, on)
        .tab_index(-1)
        .a11y_hidden()
        .inert();
    let line = row()
        .key(format!("model-library/{}", model.id))
        .role("switch")
        .label(&model.label)
        .checked(on)
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(6.0)
        .items_center()
        .justify_between()
        .radius(radius::MD)
        .hover_fill(look.var("--accent"))
        .hover_group_pointer()
        .child(label)
        .child(track.shrink_by(0.0));
    outline(look, line).on_press(move |app: &mut App, _: &mut Tx| shortlist::toggle_star(app, harness, &id))
}
