//! Settings › Spaces (`SpacesSettings.tsx`): the spaces, where one is made,
//! renamed, ordered or removed, and every project, to file into one.

use std::collections::HashMap;

use rune::{Cursor, Curve, El, Key, KeyEvent, Phase, Side, TextEdit, Tx, col, el, icon, row, text};
use ui_base::dray_core::projects::Project;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Item, Look, Menu, Size, Variant, input, shadows};
use ui_base::{App, faces, fade, radius, type_};

use crate::reorder::Drag;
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
    drag: Option<(List, Drag)>,
    /// How wide each project's menu trigger drew, which its menu matches.
    triggers: HashMap<String, f32>,
}

/// The two lists that can be dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Spaces,
    Projects,
}

/// Rows of 13px text on 1.4, with a 12/16 line 2px under it, 8px of padding round either.
const SPACE_ROW: f32 = 48.0;
const PROJECT_ROW: f32 = 13.0 * 1.4 + 2.0 + 16.0 + 16.0;
const FIELD: &str = "spaces/field";

impl List {
    /// What a row is told apart by, in the order drawn.
    fn keys(self, app: &App) -> Vec<String> {
        match self {
            List::Spaces => ops::spaces(app),
            List::Projects => ops::projects(app).into_iter().map(|p| p.path).collect(),
        }
    }

    /// Each row's height, the line under all but the last included.
    fn heights(self, count: usize) -> Vec<f32> {
        let row = match self {
            List::Spaces => SPACE_ROW,
            List::Projects => PROJECT_ROW,
        };
        (1..=count).map(|n| if n < count { row + 1.0 } else { row }).collect()
    }

    fn drop(self, app: &mut App, key: &str, delta: isize) {
        match self {
            List::Spaces => ops::move_space(app, key, delta),
            List::Projects => ops::move_project(app, key, delta),
        }
    }
}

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

fn commit(app: &mut App, tx: &mut Tx) {
    let s = mine(app);
    let to = s.field.text.trim().to_string();
    let Some(from) = s.naming.take() else { return };
    if to.is_empty() || to == from {
        return;
    }
    if from.is_empty() {
        ops::create(app, to);
    } else {
        ops::rename(app, from, to, tx);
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
            "A space shows only its projects. The rest keep running, out of sight",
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
    let lines = lines
        .into_iter()
        .map(|(line, glyph)| rows::note(look, glyph, rows::detail(look, line).wrap()));
    rows::page(
        "tab/spaces",
        vec![
            rows::section(look, "Spaces", Some(new), rows::card(look, space_blocks(app, &spaces))),
            rows::section(
                look,
                "Projects",
                None,
                rows::card(look, vec![project_block(app, &spaces)]),
            ),
            rows::notes(lines),
        ],
    )
}

fn space_blocks(app: &App, spaces: &[String]) -> Vec<El> {
    let look = app.look();
    let naming = state(app).spaces.naming.as_deref();
    let mut blocks = Vec::new();
    if naming == Some("") {
        blocks.push(col().padding(8.0).child(name_field(app, "New space", "Create")));
    }
    if spaces.is_empty() && naming.is_none() {
        blocks.push(rows::empty_row(look, &dray::SPACES, "No spaces yet", None));
    }
    if !spaces.is_empty() {
        let rows = spaces.iter().enumerate().map(|(i, name)| {
            if naming == Some(name) {
                let cells = vec![
                    el().w(16.0),
                    rows::tile(look, &dray::SPACES, false),
                    name_field(app, &format!("Rename {name}"), "Save").grow(1.0),
                ];
                still_row(app, List::Spaces, i, spaces.len(), name, cells)
            } else {
                list_row(app, List::Spaces, i, spaces.len(), name, name, space_cells(app, name))
            }
        });
        blocks.push(col().children(rows));
    }
    blocks
}

fn space_cells(app: &App, name: &str) -> Vec<El> {
    let look = app.look();
    let key = format!("space/{name}");
    let owned = || name.to_string();
    let end = if state(app).spaces.removing.as_deref() == Some(name) {
        let gone = owned();
        rows::confirm_or_keep(
            look,
            &key,
            name,
            move |app, tx| {
                mine(app).removing = None;
                ops::remove(app, gone.clone(), tx);
            },
            |app| mine(app).removing = None,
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
    vec![
        rows::tile(look, &dray::SPACES, false),
        rows::name(look, name).pl(4.0).grow(1.0),
        end,
    ]
}

fn project_block(app: &App, spaces: &[String]) -> El {
    let look = app.look();
    let projects = ops::projects(app);
    if projects.is_empty() {
        return rows::empty_row(
            look,
            &dray::FOLDER,
            "No projects attached yet",
            Some("Attach one from the composer, then file it into a space here."),
        );
    }
    let count = projects.len();
    let rows = projects.iter().enumerate().map(|(i, p)| {
        let cells = project_cells(app, p, spaces);
        list_row(app, List::Projects, i, count, &p.path, &p.name, cells)
    });
    col().children(rows)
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
        rows::confirm_or_keep(
            look,
            &key,
            &project.name,
            move |app, _| {
                mine(app).detaching = None;
                ops::remove_project(app, &gone);
            },
            |app| mine(app).detaching = None,
        )
    } else {
        let asked = owned();
        row()
            .gap(2.0)
            .items_center()
            .child(space_pick(app, project, spaces))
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
    vec![rows::tile(look, &dray::FOLDER, false), words, end]
}

/// Which space a project is filed under.
fn space_pick(app: &App, project: &Project, spaces: &[String]) -> El {
    let look = app.look();
    let path = &project.path;
    let id = format!("project/{path}/space");
    let label = project.space.as_deref().unwrap_or("No space");
    let open = app.menu(&id).is_some();
    if open {
        let picks = std::iter::once(None).chain(spaces.iter().cloned().map(Some));
        let entries = picks
            .map(|pick| {
                let (on, path) = (pick == project.space, path.clone());
                let label = pick.clone().unwrap_or_else(|| "No space".into());
                Item::new(label.clone())
                    .checked(on)
                    .content(rows::radio_row(look, None, &label, on))
                    // The one ticked too: it may only be shown, from another copy of the project.
                    .on_select(move |app: &mut App, _: &mut Tx| {
                        ops::set_project_space(app, &path, pick.clone());
                    })
                    .into()
            })
            .collect();
        let width = state(app).spaces.triggers.get(path).copied().unwrap_or(0.0).max(128.0);
        float(app, &id, |menu| menu.width(width), entries);
    }
    let (at, width_of) = (id.clone(), path.clone());
    rows::pick_trigger(look, id.clone(), None, None, label, open)
        .on_layout(move |app: &mut App, [_, _, w, _]| {
            mine(app).triggers.insert(width_of.clone(), w);
        })
        .on_press(move |app: &mut App| app.open_menu(at.clone(), At::Key(at.clone(), Side::Bottom)))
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
                Item::new(label.clone())
                    .checked(on)
                    .content(rows::radio_row(look, lead, &label, on))
                    // The one ticked too, which clears a pick of a profile since deleted.
                    .on_select(move |app: &mut App, _: &mut Tx| {
                        ops::set_profile(app, &space, pick.as_deref());
                    })
                    .into()
            })
            .collect();
        float(app, &id, |menu| menu.width_between(160.0, 256.0), entries);
    }
    let lead = match picked {
        None => face(OWN_PROFILE, ink).group_color(look.c.foreground),
        Some(OWN_PROFILE) => face(OWN_PROFILE, ink).group_color(look.c.foreground),
        Some(id) => face(id, ink),
    };
    let at = id.clone();
    let name = format!("Browser profile for {space}");
    Some(
        rows::pick_trigger(look, id, Some(name), Some(lead), &label(picked), open)
            .on_press(move |app: &mut App| app.open_menu(at.clone(), At::Key(at.clone(), Side::Bottom))),
    )
}

/// Floats the open menu under its trigger, right edges together.
pub fn float(app: &App, id: &str, size: impl FnOnce(Menu<App>) -> Menu<App>, entries: Vec<ui_base::kit::Entry<App>>) {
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
            .on_input_key(|app: &mut App, key: &KeyEvent, tx: &mut Tx| match key.key {
                Key::Enter => {
                    commit(app, tx);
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

/// A row that keeps its place in the list, moved aside by a drag passing it,
/// but starts none.
fn still_row(app: &App, list: List, i: usize, count: usize, key: &str, cells: Vec<El>) -> El {
    let look = app.look();
    let height = match list {
        List::Spaces => SPACE_ROW,
        List::Projects => PROJECT_ROW,
    };
    let content = row().h(height).px(8.0).gap(8.0).items_center().children(cells);
    let line = (i + 1 < count).then(|| el().h(1.0).fill(look.c.background));
    let mut e = col().key(format!("row/{key}")).child(content).children(line);
    let Some(drag) = dragging(app, list).filter(|d| d.moved) else {
        return e;
    };
    e = e.offset(0.0, drag.offset(i));
    if drag.from == i {
        return held(look, e);
    }
    // Only the rows making room glide, and never the one being renamed.
    if list == List::Spaces && state(app).spaces.naming.as_deref() == Some(key) {
        return e;
    }
    e.animated_changes()
        .offset_motion(Curve::tween(0.15, rune::Easing::cubic(0.0, 0.0, 0.2, 1.0)))
}

/// Lifted out of the card and opaque, or it draws its text over the rows it passes.
fn held(look: &Look, e: El) -> El {
    shadows(e, look.shadow("--shadow-button"))
        .radius(radius::LG)
        .fill(look.c.popover)
        .outline(1.0, 0.0, fade(look.c.foreground, 0.1))
        .raise()
}

fn list_row(app: &App, list: List, i: usize, count: usize, key: &str, name: &str, cells: Vec<El>) -> El {
    let arrows = {
        let key = key.to_string();
        move |app: &mut App, ev: &KeyEvent, _: &mut Tx| {
            let delta = match ev.key {
                Key::Up => -1,
                Key::Down => 1,
                _ => return false,
            };
            if state(app).spaces.drag.is_none() {
                list.drop(app, &key, delta);
            }
            true
        }
    };
    let grip = rows::grip(app.look(), format!("row/{key}/grip"), name, arrows);
    let cells = std::iter::once(grip).chain(cells).collect();
    still_row(app, list, i, count, key, cells)
        .cursor(Cursor::Grab)
        .on_drag(move |app: &mut App, pull: &mut rune::Drag, tx: &mut Tx| pulled(app, list, i, pull, tx))
}

fn dragging(app: &App, list: List) -> Option<&Drag> {
    let (of, drag) = state(app).spaces.drag.as_ref()?;
    (*of == list).then_some(drag)
}

fn pulled(app: &mut App, list: List, i: usize, pull: &mut rune::Drag, tx: &mut Tx) {
    match pull.phase {
        // Not while the last drop is still being written: a step is measured
        // against an order that may yet be refused.
        Phase::Down if list == List::Projects && state(app).known.moving => {}
        Phase::Down => {
            let keys = list.keys(app);
            let heights = list.heights(keys.len());
            if i < keys.len() {
                mine(app).drag = Some((list, Drag::new(keys, heights, i)));
            }
        }
        Phase::Move => {
            let Some((_, drag)) = &mut mine(app).drag else { return };
            let was = drag.moved;
            if drag.travel(pull.dy) {
                tx.animated();
            }
            if drag.moved && !was {
                tx.set_cursor(Some(Cursor::Grabbing));
            }
        }
        Phase::Up => {
            tx.set_cursor(None);
            tx.instant();
            let Some((_, drag)) = mine(app).drag.take() else { return };
            if pull.cancelled || pull.escaped {
                return;
            }
            if let Some(delta) = drag.drop_on(&list.keys(app)) {
                list.drop(app, &drag.keys[drag.from], delta);
            }
        }
    }
}
