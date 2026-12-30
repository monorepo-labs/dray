//! The details pane beside the page: the issue's tasks, the issue, and the box
//! that starts work on it (`IssueComposer`, and `StartBox` in `PullDetail.tsx`).

use dray_core::issues::IssueRef;
use dray_core::projects::Project;
use rune::{Cursor, El, TextStyle, Tx, col, el, icon, row, text, text_input};
use ui_base::agents::effort_label;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Entry, Item, Menu, Size, Tip, Variant, menu_trigger, pill_segmented, shadows, veiled};
use ui_base::store::{server_of_path, servers::split_path};
use ui_base::{Action, App, ModelPick, Place, Shortcut, dray_core, fade, hint, radius, stand_in, type_};
use ui_issues::data;

use crate::header::{below, segment};
use crate::issue_start::repo_name;
use crate::start::{self, Act, Cloning, Composer, LAST_MODE, Start, start};
use crate::start_ui;
use ui_base::new_task::model_name;

const BOTS: &str = "issues/composer/bots";
const PR_BOT: &str = "dray.prStartBot";
const PROJECT: &str = "issues/composer/project";

const NUMERIC: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};

pub fn pane(app: &App) -> Option<El> {
    let issue = data(app).picked()?;
    menus(app, issue);
    let body = app
        .draw(Place::Issue(issue))
        .unwrap_or_else(|| stand_in(app.look(), "The issue"));
    Some(
        col()
            .key("issue")
            .w_full()
            .h_full()
            .min_h(0.0)
            .children(start_ui::tasks(app, issue))
            .child(col().grow(1.0).flex_basis(0.0).min_h(0.0).w_full().child(body))
            .child(composer(app, issue)),
    )
}

fn composing(app: &mut App) -> &mut Composer {
    &mut app.part_mut::<Start>().composer
}

/// Whether the box sends to a bot rather than starting a task of its own.
fn to_bot(app: &App) -> bool {
    !app.bots_here().is_empty() && app.prefs.str(LAST_MODE) != Some("task")
}

/// The box's own send, by the arrow or ⌘⏎.
fn go(app: &mut App, tx: &mut Tx) {
    let Some(issue) = data(app).picked().cloned() else {
        return;
    };
    let bot = to_bot(app)
        .then(|| start::last_bot(app).map(|b| b.id.clone()))
        .flatten();
    if let Some(bot) = bot.as_deref().filter(|_| !start(app).composer.starting) {
        // The pull requests page's box is this one, and opens on the same bot.
        app.prefs.set(PR_BOT, bot);
    }
    start::submit(app, issue, bot, tx);
}

fn composer(app: &App, issue: &IssueRef) -> El {
    let look = app.look();
    let c = &look.c;
    let box_ = &start(app).composer;
    let note = text_input(&box_.note, type_::UI)
        .key("issue/note")
        .label("Note for the agent")
        .wrap_anywhere()
        .placeholder("Anything to add? The issue goes with it.", c.muted_foreground)
        .color(c.foreground)
        .w_full()
        // The whole box takes the press, as a textarea does.
        .min_h(40.0)
        .return_inserts_newline(true)
        .no_focus_ring()
        .on_edit(|app: &mut App| &mut composing(app).note)
        .on_submit(go);
    let field = col()
        .min_h(56.0)
        .max_h(192.0)
        .scroll(rune::ScrollSpec::default())
        .px(12.0)
        .pt(12.0)
        .pb(4.0)
        .child(note);
    // Most light palettes set no composer shadow of their own.
    let mut lift = look.shadow("--shadow-composer");
    if lift.is_empty() {
        lift = look.shadow("--shadow-surface");
    }
    let card = veiled(shadows(col(), lift), c.composer)
        .radius(radius::SHEET)
        .border(1.0, c.edge_surface)
        .padding(1.0)
        .child(field)
        .child(controls(app, issue));
    let line = |s: String, ink| col().px(12.0).child(text(s).font(type_::UI).color(ink).wrap());
    let cloning = box_.cloning.as_ref().map(|Cloning { said: at, .. }| {
        let at = if at.is_empty() {
            "…".into()
        } else {
            format!(" · {at}")
        };
        let said = format!("Cloning {}{at}", repo_name(issue));
        row()
            .px(12.0)
            .child(text(said).font(NUMERIC).color(c.muted_foreground).truncate())
    });
    let said = box_.said.as_ref().map(|(said, failed)| {
        let ink = if *failed { c.destructive } else { c.muted_foreground };
        line(said.clone(), ink)
    });
    col()
        .shrink_by(0.0)
        .gap(8.0)
        .px(12.0)
        .pt(8.0)
        .pb(12.0)
        .child(card)
        .children(cloning)
        .children(said)
}

/// One row, never two.
fn controls(app: &App, issue: &IssueRef) -> El {
    let look = app.look();
    let box_ = &start(app).composer;
    let bot = to_bot(app);
    let mode = (!app.bots_here().is_empty()).then(|| {
        let at = usize::from(!bot);
        let side = |(i, name): (usize, &str)| (name.to_string(), segment(look, name, i == at));
        let sides = ["Bot", "Task"].into_iter().enumerate().map(side).collect();
        pill_segmented(look, "issue/mode", "Start as", sides, at, |i, e| {
            let mode = ["bot", "task"][i];
            e.on_press(move |app: &mut App| app.prefs.set(LAST_MODE, mode))
        })
        .shrink_by(0.0)
    });
    // What does not fit is cut off, as an overflowing row of buttons is.
    let mut picks = row()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .items_center()
        .gap(2.0)
        .clip_x();
    if !bot {
        let place = start::place(app, issue).unwrap_or_default();
        let machines = start::machines_for(app, issue);
        let project = machines.is_none().then(|| project_button(app));
        let machine = machines.and_then(|m| app.draw(Place::StartMachine(&m.places, &place)));
        picks = picks
            .children(box_.picks.as_ref().map(|p| model(app, &p.on, server_of_path(&place))))
            .children(machine)
            .children(project)
            .child(worktree_toggle(app));
    }
    let send = if bot {
        let busy = box_.starting.then_some(&Act::Busy);
        start_ui::send_to_bot(app, BOTS, busy, true, send)
    } else {
        let off = box_.starting || start::place(app, issue).is_none();
        let title = match (&box_.cloning, box_.starting) {
            (Some(_), _) => "Cloning…",
            (None, true) => "Starting…",
            _ => "Start task",
        };
        Some(arrow(app, off, title))
    };
    row()
        .w_full()
        .min_w(0.0)
        .items_center()
        .gap(4.0)
        .px(12.0)
        .pb(12.0)
        .children(mode)
        .child(picks)
        .children(send)
}

fn send(app: &mut App, bot: &str, tx: &mut Tx) {
    if let Some(issue) = data(app).picked().cloned() {
        start::submit(app, issue, Some(bot.into()), tx);
    }
}

/// The composer's round send arrow (`SendButton.tsx`).
fn arrow(app: &App, off: bool, title: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let (fill, ink) = match off {
        true => (c.muted, c.muted_foreground),
        false => (c.primary, c.primary_foreground),
    };
    let e = Button::new("issue/send")
        .name(title)
        .leading(icon(&lucide::ARROW_UP, 16.0).color(ink))
        .size(Size::IconSm)
        // Default's shadow goes with it while it can't be pressed.
        .variant(if off { Variant::Ghost } else { Variant::Default })
        .build(look)
        .shrink_by(0.0)
        .radius(14.0)
        .fill(fill)
        .help(title);
    if off {
        return e.hover_fill(fill).cursor(Cursor::Default).aria_disabled(true);
    }
    e.hover_fill(fade(fill, 0.9)).on_press(go)
}

/// A picker's button on the box's foot.
fn picker(app: &App, key: &'static str, name: &str, words: El) -> El {
    let look = app.look();
    let e = Button::new(key)
        .name(name)
        .trailing(words)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .menu_open(app.menu(key).is_some())
        .build(look)
        .px(7.0)
        .shrink_by(0.0);
    menu_trigger(e, move |app: &mut App, _: &mut Tx| below(app, key))
}

/// The composer's model picker on this pick, or, while no part draws one, its words alone.
fn model(app: &App, pick: &ModelPick, server: &str) -> El {
    if let Some(picker) = app.draw(Place::StartModel(pick, server)) {
        return picker;
    }
    let known = start(app).models_of(pick.harness);
    let known = known.and_then(|all| all.iter().find(|m| m.id == pick.model));
    let label = match (known, model_name(&pick.model)) {
        (Some(model), _) => model.label.clone(),
        (None, None) => "Select Model".into(),
        // Drops the `provider/` path of a pick the list no longer holds.
        (None, Some(id)) => id.rsplit('/').next().unwrap_or(&id).into(),
    };
    let effort = pick.effort.map(effort_label);
    let ink = app.look().c.muted_foreground;
    let part = |words: String, ink| text(words).font(type_::medium(type_::UI)).color(ink).truncate();
    row()
        .shrink_by(0.0)
        .gap(4.0)
        .px(7.0)
        .child(part(label, ink))
        .children(effort.map(|e| part(e.into(), fade(ink, 0.6))))
}

/// A Linear issue names no repository, so the reader picks a project.
fn project_button(app: &App) -> El {
    let c = &app.look().c;
    let place = start(app).composer.place.as_deref();
    let name = place.map(|path| {
        let known = app.store.projects.iter().find(|p| p.path == path);
        known.map_or(path.rsplit('/').next().unwrap_or(path), |p| p.name.as_str())
    });
    let label = name.unwrap_or("Attach project");
    let glyph = if place.is_some() {
        &lucide::FOLDER_FILLED
    } else {
        &lucide::FOLDER_PLUS
    };
    let open = app.menu(PROJECT).is_some();
    let ink = |e: El| match open {
        true => e.color(c.foreground),
        false => e.color(c.muted_foreground).group_color(c.foreground),
    };
    let words = row()
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .child(ink(icon(glyph, 14.0)).shrink_by(0.0))
        .child(ink(text(label).font(type_::medium(type_::UI))).truncate());
    let button = picker(app, PROJECT, label, words).max_w(160.0);
    if app.store.projects.is_empty() {
        // Nothing to choose between, so it does what the menu's one row would.
        return button.on_press(|app: &mut App, tx: &mut Tx| app.act(Action::AttachProject(None), tx));
    }
    // The chord steps to the next project, so it is only said where there is one.
    if project_groups(app).len() > 1 {
        let tip = Tip::new("Next project").keys(hint(app, &[Shortcut::ProjectNext]));
        return app.tip(PROJECT, button, tip);
    }
    button
}

fn worktree_toggle(app: &App) -> El {
    let look = app.look();
    let c = &look.c;
    let on = start(app).composer.picks.as_ref().is_some_and(|p| p.use_worktree);
    let track = el()
        .size(20.0, 12.0)
        .shrink_by(0.0)
        .radius(6.0)
        .fill(if on { c.primary } else { fade(c.muted_foreground, 0.3) })
        // React's `transition-colors` and `transition-transform`.
        .animated_changes()
        .motion(rune::Spring::new(0.15, 0.0))
        .child(
            el().absolute(1.0, 1.0)
                .size(10.0, 10.0)
                .radius(5.0)
                .fill(c.background)
                .offset(if on { 8.0 } else { 0.0 }, 0.0)
                .offset_motion(ui_base::kit::TRANSITION),
        );
    let label = text("Worktree").font(type_::medium(type_::UI)).truncate();
    let label = match on {
        true => label.color(c.foreground),
        false => label.color(c.muted_foreground).group_color(c.foreground),
    };
    let key = "issue/worktree";
    let toggle = Button::new(key)
        .name("Worktree")
        .leading(track)
        .trailing(label)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(look)
        .role("switch")
        .checked(on)
        .gap(6.0)
        .px(7.0)
        .shrink_by(0.0)
        .on_press(|app: &mut App| {
            if let Some(picks) = &mut composing(app).picks {
                picks.use_worktree = !picks.use_worktree;
            }
        });
    let tip = Tip::new("Run in a worktree").keys(hint(app, &[Shortcut::WorktreeToggle]));
    app.tip(key, toggle, tip)
}

/// Floats whichever of the box's menus is open.
fn menus(app: &App, issue: &IssueRef) {
    let Some(open) = app.menu.as_ref() else { return };
    let menu = match open.id.as_str() {
        BOTS => {
            let issue = issue.clone();
            return start_ui::bots_menu(app, open, move |app, bot, tx| {
                start::submit(app, issue.clone(), Some(bot.into()), tx);
            });
        }
        PROJECT => Menu::new(&open.id, open.at.clone(), project_rows(app))
            .width(208.0)
            .ui_text(),
        _ => return,
    };
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

/// The checkouts of each project, by its remote.
fn project_groups(app: &App) -> Vec<Vec<&Project>> {
    let key = |p: &Project| p.remote.clone().unwrap_or_else(|| p.path.clone());
    let mut groups: Vec<Vec<&Project>> = Vec::new();
    for project in &app.store.projects {
        match groups.iter_mut().find(|g| key(g[0]) == key(project)) {
            Some(group) => group.push(project),
            None => groups.push(vec![project]),
        }
    }
    groups
}

/// One row a project, however many checkouts it has. Picking it picks the one
/// last used.
fn project_rows(app: &App) -> Vec<Entry<App>> {
    let place = start(app).composer.place.as_deref();
    let row = |group: &Vec<&Project>| {
        let on = group.iter().any(|p| Some(p.path.as_str()) == place);
        let last = group.iter().max_by(|a, b| a.last_selected.cmp(&b.last_selected));
        let path = last.unwrap_or(&group[0]).path.clone();
        let pick = move |app: &mut App, _: &mut Tx| start::pick_place(app, path.clone());
        let mut item = Item::new(&group[0].name).checked(on);
        // Two projects can share a folder's name, so the path is a hover away.
        if let [only] = group.as_slice() {
            item = item.title(split_path(&only.path).1);
        }
        item.on_select(pick).into()
    };
    let mut rows: Vec<Entry<App>> = project_groups(app).iter().map(row).collect();
    let attach = Item::new("Attach project…").icon(&lucide::FOLDER_PLUS);
    let attach = attach.on_select(|app: &mut App, tx| app.act(Action::AttachProject(None), tx));
    rows.push(attach.into());
    rows
}
