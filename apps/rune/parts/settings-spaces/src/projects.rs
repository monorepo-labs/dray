//! Settings › Projects (`ProjectsSettings.tsx`, #1861): where each project's
//! bot tasks start. The composer and the phone keep their own last pick.

use rune::{El, Icon, Side, TextStyle, Tx, col, icon, row, text};
use ui_base::dray_core::projects::Project;
use ui_base::icons::{Ink, ServerKind, dray, kind_glyph, lucide};
use ui_base::kit::{At, Button, Entry, Item, Size, Variant, spinner};
use ui_base::{App, type_};

use ui_plugins::sandbox_icon;
use ui_settings_rows::{CardRow, IconTile, card};

use crate::servers::{self, Stage};
use crate::space::github_slug;
use crate::{ops, rows, spaces, state};

/// The tab's body, its title with it.
pub fn tab(app: &App) -> El {
    let look = app.look();
    let projects = ops::projects(app);
    let rows = if projects.is_empty() {
        vec![rows::empty_row(look, &dray::FOLDER, "No projects").build(look)]
    } else {
        projects.iter().map(|p| project_row(app, p)).collect()
    };
    rows::page("tab/projects", vec![card(look, rows)])
}

/// Somewhere a project's bot tasks can start.
struct Choice {
    /// `None` is the project's own machine.
    id: Option<String>,
    label: String,
    mark: Mark,
}

#[derive(Clone)]
enum Mark {
    Machine(&'static Icon),
    /// A sandbox provider's, by its id.
    Sandbox(String),
}

fn project_row(app: &App, project: &Project) -> El {
    let look = app.look();
    let choices = choices(app, project);
    let here = &choices[0];
    let picked = choices.iter().find(|c| c.id == project.runs_on);
    // A machine since forgotten is still what is set, so it says its id.
    let label = match (picked, &project.runs_on) {
        (Some(c), _) => &c.label,
        (None, Some(id)) => id,
        (None, None) => &here.label,
    };
    let shown = picked.unwrap_or(here);
    let id = format!("runs-on/{}", project.path);
    let open = app.menu(&id).is_some();
    let trigger = row()
        .gap(4.0)
        .items_center()
        .child(mark(app, shown, 14.0, look.c.foreground, look.c.foreground))
        .child(text(label.clone()).font(BUTTON).color(look.c.foreground))
        .child(
            icon(&lucide::CHEVRON_DOWN, 12.0)
                .icon_stroke_scale(1.1)
                .color(look.c.foreground),
        );
    let at = id.clone();
    let trigger = Button::new(id.clone())
        .name(label.clone())
        .variant(Variant::Outline)
        .size(Size::Sm)
        .trailing(trigger)
        .menu_open(open)
        .build(look)
        .on_press(move |app: &mut App| app.open_menu(at.clone(), At::Key(at.clone(), Side::Bottom)));
    if open {
        let entries = choices.into_iter().map(|c| choice_row(app, project, c)).collect();
        spaces::float(app, &id, |menu| menu.width(224.0), entries);
    }
    let old = project.runs_on.as_deref().filter(|id| servers::too_old(app, id));
    let mut e = CardRow::new(project.name.as_str())
        .icon(IconTile::new(&dray::FOLDER).build(look))
        .child(rows::detail(look, "Bot tasks"))
        .child(trigger);
    if let Some(slug) = github_slug(project.remote.as_deref()) {
        e = e.detail(slug);
    }
    if let Some(id) = old {
        e = e.below(update_line(app, &project.path, id));
    }
    e.build(look)
}

/// The small button's own text.
const BUTTON: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(12.8, 500.0)
};

fn choice_row(app: &App, project: &Project, choice: Choice) -> Entry<App> {
    let look = app.look();
    let ink = look.var("--popover-foreground");
    let lit = look.var("--accent-foreground");
    let on = choice.id == project.runs_on;
    let old = choice.id.as_deref().is_some_and(|id| servers::too_old(app, id));
    let words = text(choice.label.clone()).font(type_::UI).color(ink).wrap();
    let inside = row()
        .gap(8.0)
        .items_center()
        .child(mark(app, &choice, 16.0, look.c.muted_foreground, lit))
        .child(words.grow(1.0).shrink())
        .children(old.then(|| rows::detail(look, "Needs update").group_color(lit)))
        .children(on.then(|| icon(&lucide::CHECK, 14.0).color(ink)));
    let path = project.path.clone();
    Item::new(choice.label)
        .drawn(inside.px(6.0).py(4.0))
        .on_select(move |app: &mut App, _: &mut Tx| {
            if !on {
                ops::set_runs_on(app, &path, choice.id.as_deref());
            }
        })
        .into()
}

fn choices(app: &App, project: &Project) -> Vec<Choice> {
    let server = servers::of(&project.path);
    let known = &state(app).known;
    let own = match server {
        None => &dray::LAPTOP,
        Some(id) => kind_glyph(servers::machine(app, id).map(|m| ServerKind::from_wire(&m.kind))),
    };
    let mut choices = vec![Choice {
        id: None,
        label: servers::name(app, server.unwrap_or(servers::LOCAL)),
        mark: Mark::Machine(own),
    }];
    // A machine's id is its own server's, so only this machine's list is known here.
    if server.is_none() {
        let machines = known.machines.iter().filter(|m| !m.hidden && m.id != servers::LOCAL);
        choices.extend(machines.map(|m| Choice {
            id: Some(m.id.clone()),
            label: m.name.clone(),
            mark: Mark::Machine(kind_glyph(Some(ServerKind::from_wire(&m.kind)))),
        }));
    }
    let providers = servers::providers(app).into_iter();
    let usable = providers.filter(|(id, _)| servers::holds(app, server, id) || project.runs_on.as_ref() == Some(id));
    choices.extend(usable.map(|(id, label)| Choice {
        mark: Mark::Sandbox(id.clone()),
        id: Some(id),
        label,
    }));
    choices
}

/// `lit` is its colour on the menu's highlighted row.
fn mark(app: &App, choice: &Choice, size: f32, ink: rune::Color, lit: rune::Color) -> El {
    let ink = Ink::lit(ink, lit);
    match &choice.mark {
        Mark::Machine(glyph) => ink.on(icon(glyph, size)),
        Mark::Sandbox(id) => sandbox_icon(app, id, &choice.label, size, ink),
    }
}

/// `ServerUpdateLine`: "<Machine> needs an update", and the button for it.
fn update_line(app: &App, at: &str, id: &str) -> El {
    let look = app.look();
    let stage = servers::stage(app, at, id);
    let up = servers::connected(app, id);
    let says = if stage == Stage::Done {
        "is up to date"
    } else {
        "needs an update"
    };
    let line = text(format!("{} {says}", servers::name(app, id)))
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .wrap();
    let end = if stage == Stage::Done {
        icon(&dray::CHECK, 16.0).color(look.c.accent_add)
    } else {
        let updating = stage == Stage::Updating;
        let ink = look.c.button_primary_foreground;
        let (asked, pressed) = (at.to_string(), id.to_string());
        Button::new(format!("update/{at}"))
            .size(Size::Sm)
            .name(if updating { "Updating…" } else { "Update" })
            .trailing(
                row()
                    .gap(4.0)
                    .items_center()
                    .children(updating.then(|| spinner(14.0, ink)))
                    .child(
                        text(if updating { "Updating…" } else { "Update" })
                            .font(BUTTON)
                            .color(ink),
                    ),
            )
            .disabled(updating || !up)
            .build(look)
            .on_press(move |app: &mut App| servers::update(app, &asked, &pressed))
    };
    let said = state(app)
        .updates
        .get(&servers::pressed(at, id))
        .and_then(|u| u.said.as_deref());
    let gone = servers::pressed(at, id);
    col()
        .key(format!("update-line/{at}/{id}"))
        .on_unmount(move |app: &mut App, _| drop(app.part_mut::<crate::State>().updates.remove(&gone)))
        .gap(4.0)
        .child(
            row()
                .min_h(32.0)
                .gap(8.0)
                .items_center()
                .child(line.grow(1.0).shrink())
                .child(end),
        )
        .children(said.map(|said| rows::detail(look, said).wrap()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SettingsSpaces;
    use ui_base::fixture::{self, DRAY};
    use ui_base::json;

    #[test]
    fn a_project_here_can_go_to_any_machine_and_any_key_held_here() {
        let mut app = App::with_parts(&[&SettingsSpaces]);
        fixture::world(&mut app);
        app.answers(&[
            (
                "list_servers",
                json!([
                    { "id": "mini", "name": "Mini", "kind": "mac", "status": "connected" },
                    { "id": "task", "name": "A task's own", "kind": "cloud", "cloud": true },
                    { "id": "far", "name": "Through Mini", "kind": "boat", "via": "mini" },
                ]),
            ),
            ("boat_account", json!({ "connected": true })),
        ]);
        servers::read(&mut app);
        let ids = |project: &Project| -> Vec<_> { choices(&app, project).into_iter().map(|c| c.id).collect() };
        let some = |ids: &[&str]| -> Vec<_> {
            std::iter::once(None)
                .chain(ids.iter().map(|i| Some(i.to_string())))
                .collect()
        };
        let here = ui_base::store::fixture::project(DRAY);
        assert_eq!(ids(&here), some(&["mini", "boat", "instabox", "agent37", "e2b"]));
        // Another machine's own list is not known here, nor which keys it holds.
        let there = Project {
            runs_on: Some("e2b".into()),
            ..ui_base::store::fixture::project("dray://mini/dray")
        };
        assert_eq!(ids(&there), some(&["e2b"]));
    }
}
