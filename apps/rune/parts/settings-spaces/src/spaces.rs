//! Settings › Spaces (`SpacesSettings.tsx`): the spaces, where one is made,
//! renamed, ordered or removed, and every project and bot, to file into one.

use rune::{El, Key, KeyEvent, Side, TextEdit, Tx, col, el, icon, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::projects::Project;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Entry, Item, Menu, Size, Variant, input, menu_trigger};
use ui_base::{App, Report, faces, type_};
use ui_settings_rows::{ConfirmOrKeep, IconTile, Moved, RowReorder, Section, card, note, notes};

use crate::servers::OWN_PROFILE;
use crate::space::{display_path, split_path};
use crate::{State, ops, rows, servers, state};

#[derive(Default)]
pub struct Spaces {
    /// The space being named: empty for a new one, else the one being renamed.
    naming: Option<String>,
    field: TextEdit,
    /// The space, and the project, asked about before it goes.
    removing: Option<String>,
    detaching: Option<String>,
}

const FIELD: &str = "spaces/field";

fn mine(app: &mut App) -> &mut Spaces {
    &mut app.part_mut::<State>().spaces
}

/// Puts the field up on `name`, or empty for a new space.
pub fn start_naming(app: &mut App, name: String, tx: &mut Tx) {
    let s = mine(app);
    s.removing = None;
    // Asked for again, it keeps what is typed in it.
    if s.naming.as_ref() == Some(&name) {
        return;
    }
    s.field = TextEdit::new(name.clone());
    s.naming = Some(name);
    tx.focus_when_shown(format!("{FIELD}/text"), false);
}

fn commit(app: &mut App) {
    let s = mine(app);
    let to = s.field.text.trim().to_string();
    let Some(from) = s.naming.take() else { return };
    if to.is_empty() || to == from {
        return;
    }
    if from.is_empty() {
        // One some project already carries as a tag is no new space to the reader.
        if !ops::spaces(app).contains(&to) {
            app.report(Report::Feature("space_created"));
        }
        ops::create(app, to);
    } else {
        ops::rename(app, from, to);
    }
}

/// The tab's body.
pub fn tab(app: &App) -> El {
    let look = app.look();
    let spaces = ops::spaces(app);
    let new = rows::quiet_button(look, "spaces/add", &lucide::PLUS, "New space")
        .on_press(|app: &mut App, tx: &mut Tx| start_naming(app, String::new(), tx));
    let mut lines = vec![
        (
            "A space shows only what's in it. The rest keep running, out of sight",
            &lucide::LAYERS2,
        ),
        (
            "Drag to reorder. The switcher, composer and sidebar follow this order",
            &lucide::GRIP_VERTICAL,
        ),
    ];
    if state(app).known.profiles.is_some() {
        lines.push((
            "A space's browser profile is where its tasks open pages, unless a task picks another",
            &lucide::USER_ROUND,
        ));
    }
    let lines = lines.into_iter().map(|(line, glyph)| note(look, glyph, line));
    let mut sections = vec![
        Section::new("Spaces")
            .action(new)
            .child(card(look, space_blocks(app, &spaces)))
            .build(look),
    ];
    if !app.store.bots.is_empty() {
        let rows = card(look, app.store.bots.iter().map(|bot| bot_row(app, bot, &spaces)));
        sections.push(Section::new("Bots").child(rows).build(look));
    }
    let projects = card(look, [project_block(app, &spaces)]);
    sections.push(Section::new("Projects").child(projects).build(look));
    sections.push(notes(lines));
    rows::page("tab/spaces", sections)
}

/// A bot and the space it is filed under, whose menu a server too old to file
/// one goes without.
fn bot_row(app: &App, bot: &Bot, spaces: &[String]) -> El {
    let look = app.look();
    let face = faces::bot_face(look, &faces::Avatar::of(bot), 16.0, faces::Mood::Idle);
    let id = bot.id.clone();
    // Not `bot/…`: the sidebar draws its own menu for an open one of that name.
    let pick = bot.takes_space.then(|| {
        space_pick(
            app,
            format!("spaces/bot/{id}"),
            bot.space.as_deref(),
            spaces,
            move |app, to| ops::set_bot_space(app, &id, to),
        )
    });
    row()
        .key(format!("spaces/bot/{}/row", bot.id))
        .w_full()
        .min_h(48.0)
        .padding(8.0)
        .gap(8.0)
        .items_center()
        .child(IconTile::new(face).build(look))
        .child(rows::name(look, &bot.name).pl(4.0).grow(1.0).shrink())
        .children(pick)
}

fn space_blocks(app: &App, spaces: &[String]) -> Vec<El> {
    let look = app.look();
    let naming = state(app).spaces.naming.as_deref();
    let mut blocks = Vec::new();
    if naming == Some("") {
        blocks.push(col().padding(8.0).child(name_field(app, "New space", "Create")));
    }
    if spaces.is_empty() && naming.is_none() {
        blocks.push(ui_settings_rows::empty_row(look, &dray::SPACES, "No spaces yet").build(look));
    }
    if !spaces.is_empty() {
        let list = RowReorder::new(app, "spaces", spaces.iter().cloned(), |app, moved: Moved, _| {
            ops::move_space(app, &moved.key, moved.delta as isize);
        });
        let rows = list.shown().iter().enumerate().map(|(i, &at)| {
            let name = &spaces[at];
            if naming == Some(name) {
                let field = name_field(app, &format!("Rename {name}"), "Save");
                let e = row().min_h(48.0).padding(8.0).gap(8.0).items_center();
                let e = e.child(el().w(16.0)).child(tile(app, &dray::SPACES));
                return list.slot(i, e.child(field.grow(1.0)));
            }
            let grip = list.grip(look, i, format!("Reorder {name}"));
            list.row(look, i, std::iter::once(grip).chain(space_cells(app, name)))
        });
        blocks.push(list.list(look, rows));
    }
    blocks
}

fn space_cells(app: &App, name: &str) -> Vec<El> {
    let look = app.look();
    let key = format!("space/{name}");
    let owned = || name.to_string();
    let end = if state(app).spaces.removing.as_deref() == Some(name) {
        let gone = owned();
        ConfirmOrKeep::new(key, format!("Remove {name}"), format!("Keep {name}")).build(
            look,
            move |app, _| {
                mine(app).removing = None;
                ops::remove(app, gone.clone());
            },
            |app, _| mine(app).removing = None,
        )
    } else {
        let (renamed, asked) = (owned(), owned());
        row()
            .gap(2.0)
            .items_center()
            .children(profile_pick(app, name))
            .child(
                rows::icon_button(look, format!("{key}/rename"), &lucide::PENCIL, format!("Rename {name}"))
                    .on_press(move |app: &mut App, tx: &mut Tx| start_naming(app, renamed.clone(), tx)),
            )
            .child(
                rows::icon_button(look, format!("{key}/remove"), &lucide::TRASH2, format!("Remove {name}"))
                    .on_press(move |app: &mut App| mine(app).removing = Some(asked.clone())),
            )
    };
    vec![tile(app, &dray::SPACES), rows::name(look, name).pl(4.0).grow(1.0), end]
}

fn project_block(app: &App, spaces: &[String]) -> El {
    let look = app.look();
    let projects = ops::projects(app);
    if projects.is_empty() {
        return ui_settings_rows::empty_row(look, &dray::FOLDER, "No projects attached yet")
            .detail("Attach one from the composer, then file it into a space here.")
            .build(look);
    }
    let paths = projects.iter().map(|p| p.path.clone());
    let list = RowReorder::new(app, "projects", paths, |app, moved: Moved, _| {
        ops::move_project(app, &moved.key, moved.delta as isize, moved.writing);
    });
    let rows = list.shown().iter().enumerate().map(|(i, &at)| {
        let project = &projects[at];
        let grip = list.grip(look, i, format!("Reorder {}", project.name));
        let cells = project_cells(app, project, spaces);
        list.row(look, i, std::iter::once(grip).chain(cells))
    });
    list.list(look, rows)
}

fn project_cells(app: &App, project: &Project, spaces: &[String]) -> Vec<El> {
    let look = app.look();
    let key = format!("project/{}", project.path);
    let owned = || project.path.clone();
    let place = match split_path(&project.path).0 {
        Some(server) => format!("{} · {}", servers::name(app, server), display_path(&project.path)),
        None => display_path(&project.path).to_string(),
    };
    let words = col()
        .gap(2.0)
        .pl(4.0)
        .grow(1.0)
        .shrink()
        .child(rows::name(look, &project.name))
        .child(rows::detail(look, &place).truncate());
    let end = if state(app).spaces.detaching.as_ref() == Some(&project.path) {
        let gone = owned();
        let name = &project.name;
        ConfirmOrKeep::new(key, format!("Remove {name}"), format!("Keep {name}")).build(
            look,
            move |app, _| {
                mine(app).detaching = None;
                ops::remove_project(app, &gone);
            },
            |app, _| mine(app).detaching = None,
        )
    } else {
        let asked = owned();
        row()
            .gap(2.0)
            .items_center()
            .child(project_space(app, project, spaces))
            .child(
                rows::icon_button(
                    look,
                    format!("{key}/remove"),
                    &lucide::TRASH2,
                    format!("Remove {}", project.name),
                )
                .on_press(move |app: &mut App| mine(app).detaching = Some(asked.clone())),
            )
    };
    vec![tile(app, &dray::FOLDER), words, end]
}

/// Which space a project is filed under.
fn project_space(app: &App, project: &Project, spaces: &[String]) -> El {
    let path = project.path.clone();
    space_pick(
        app,
        format!("project/{path}/space"),
        project.space.as_deref(),
        spaces,
        move |app, to| ops::set_project_space(app, &path, to),
    )
}

/// The menu a project or a bot is filed from: no space, or one of `spaces`.
fn space_pick(
    app: &App,
    id: String,
    filed: Option<&str>,
    spaces: &[String],
    file: impl Fn(&mut App, Option<String>) + Clone + 'static,
) -> El {
    let look = app.look();
    let label = filed.unwrap_or("No space");
    let open = app.menu(&id).is_some();
    if open {
        let picks = std::iter::once(None).chain(spaces.iter().cloned().map(Some));
        let entries = picks
            .map(|pick| {
                let (on, file) = (pick.as_deref() == filed, file.clone());
                let label = pick.clone().unwrap_or_else(|| "No space".into());
                Item::new(label)
                    .checked(on)
                    .truncate()
                    // The one ticked too: it may only be shown, from another copy of the project.
                    .on_select(move |app: &mut App, _: &mut Tx| file(app, pick.clone()))
                    .into()
            })
            .collect();
        float(app, &id, |menu| menu.ui_text(), entries);
    }
    let at = id.clone();
    menu_trigger(
        rows::pick_trigger(look, id.clone(), None, None, label, open),
        move |app: &mut App, _| app.open_menu(at.clone(), At::Key(at.clone(), Side::Bottom)),
    )
}

/// Which browser profile a space's tasks open pages in. `None` in a build with no browser.
fn profile_pick(app: &App, space: &str) -> Option<El> {
    let known = state(app).known.profiles.as_ref()?;
    let look = app.look();
    let id = format!("space/{space}/profile");
    let open = app.menu(&id).is_some();
    let picked = known.of(space);
    let ink = look.c.muted_foreground;
    let face = |id: &str, ink| match id {
        OWN_PROFILE => icon(&lucide::USER_ROUND, 14.0).color(ink),
        id => faces::marble(id, 14.0),
    };
    let label = |id: Option<&str>| match id {
        None => "Browser setting".to_string(),
        Some(OWN_PROFILE) => "One per task".to_string(),
        Some(id) => known.name(id).unwrap_or_default(),
    };
    if open {
        let ids = known.ids();
        let picks = std::iter::once(None)
            .chain(ids.into_iter().map(Some))
            .chain([Some(OWN_PROFILE.to_string())]);
        let entries = picks
            .map(|pick| {
                let on = pick.as_deref() == picked;
                let label = label(pick.as_deref());
                let lead = pick.as_deref().map(|id| face(id, look.var("--popover-foreground")));
                let space = space.to_string();
                let mut item = Item::new(label);
                if let Some(lead) = lead {
                    item = item.lead(lead);
                }
                item.checked(on)
                    .truncate()
                    // The one ticked too, which clears a pick of a profile since deleted.
                    .on_select(move |app: &mut App, _: &mut Tx| {
                        ops::set_profile(app, &space, pick.as_deref());
                    })
                    .into()
            })
            .collect();
        float(
            app,
            &id,
            |menu| menu.ui_text().auto_width().min_width(160.0).max_width(256.0),
            entries,
        );
    }
    let lead = match picked {
        None => face(OWN_PROFILE, ink).group_color(look.c.foreground),
        Some(OWN_PROFILE) => face(OWN_PROFILE, ink).group_color(look.c.foreground),
        Some(id) => face(id, ink),
    };
    let at = id.clone();
    let name = format!("Browser profile for {space}");
    Some(menu_trigger(
        rows::pick_trigger(look, id, Some(name), Some(lead), &label(picked), open),
        move |app: &mut App, _| app.open_menu(at.clone(), At::Key(at.clone(), Side::Bottom)),
    ))
}

/// Floats the open menu under its trigger, right edges together.
pub fn float(app: &App, id: &str, size: impl FnOnce(Menu<App>) -> Menu<App>, entries: Vec<Entry<App>>) {
    let menu = Menu::new(format!("{id}/menu"), At::Key(id.into(), Side::Bottom), entries).align_end();
    app.float(|layer| {
        size(menu).build(app.look(), layer, |app: &mut App, _| app.menu = None);
    });
}

/// `SpaceNameField`: Enter or the button commits, Escape or Cancel drops, and
/// losing focus does neither.
fn name_field(app: &App, label: &str, action: &str) -> El {
    let look = app.look();
    let edit = &state(app).spaces.field;
    let field = input(look, FIELD, edit, "Space name", |e| {
        e.label(label.to_string())
            .on_edit(|app: &mut App| &mut mine(app).field)
            .on_input_key(|app: &mut App, key: &KeyEvent, _: &mut Tx| match key.key {
                Key::Enter => {
                    commit(app);
                    true
                }
                Key::Escape => {
                    mine(app).naming = None;
                    true
                }
                _ => false,
            })
    });
    let words = |label: &str, ink| text(label.to_string()).font(type_::medium(type_::UI)).color(ink);
    let cancel = Button::new("spaces/cancel")
        .name("Cancel")
        .variant(Variant::Ghost)
        .trailing(words("Cancel", look.c.foreground))
        .build(look)
        .on_press(|app: &mut App| mine(app).naming = None);
    let save = Button::new("spaces/commit")
        .name(action.to_string())
        .size(Size::Default)
        .trailing(words(action, look.c.button_primary_foreground))
        .disabled(edit.text.trim().is_empty())
        .build(look)
        .on_press(commit);
    row()
        .gap(8.0)
        .items_center()
        .child(field.grow(1.0).shrink())
        .child(cancel)
        .child(save)
}

fn tile(app: &App, glyph: &'static rune::Icon) -> El {
    IconTile::new(glyph).build(app.look())
}
