//! The composer's controls for a task that has not started.

mod branch;
mod machine;
mod project;

use rune::{Cursor, El, Icon, TextStyle, el, icon, row as hrow, text};
use ui_base::kit::{At, Look, focus_ring};
use ui_base::{App, Shortcut, fade, keycaps, radius, type_};

use crate::paths::{attach_remote, is_no_project};
use crate::state;

const PROJECT: &str = "new-task/project";
const MACHINE: &str = "new-task/machine";
const BRANCH: &str = "new-task/branch";
const BASE: &str = "new-task/base";

/// How long the pointer rests on a row before its path shows, as a browser
/// waits on a `title`.
const TITLE_DELAY: f64 = 0.5;

/// A toolbar label: 13px, medium.
const LABEL: TextStyle = type_::medium(type_::UI);

/// `None` in a bot's first chat, which runs in its own folder.
pub fn row(app: &App) -> Option<El> {
    let start = state::start(app);
    if start.project.as_deref().is_some_and(|p| app.store.bot_at(p).is_some()) {
        return None;
    }
    let mut bar = hrow()
        .key("new-task/tools")
        .min_w(0.0)
        .items_center()
        .gap(2.0)
        .child(project::trigger(app))
        .children(machine::trigger(app));
    // The rest describe a repo, so they wait for one.
    let Some(path) = start.project.as_deref().filter(|p| !is_no_project(p)) else {
        return Some(bar);
    };
    // A sandbox always runs the task in a worktree.
    if start.sandbox.is_none() {
        bar = bar.child(worktree(app, start.worktree));
    }
    // A machine without the project yet has no branches to offer.
    if attach_remote(path).is_some() {
        return Some(bar);
    }
    Some(bar.children(match (&start.sandbox, start.worktree) {
        (Some(_), _) => branch::fixed(app),
        (None, true) => branch::base_trigger(app),
        (None, false) => branch::trigger(app),
    }))
}

/// The menu that is open, if it is one of these.
pub fn float(app: &App) {
    project::menu(app);
    machine::menu(app);
    branch::menu(app);
    branch::base_menu(app);
}

/// A ghost button of the toolbar, muted until hovered or open. `disabled` keeps
/// its full ink: it names something there is no choice about.
struct Trigger<'a> {
    key: &'a str,
    glyph: El,
    label: El,
    name: &'a str,
    max: f32,
    disabled: bool,
}

impl Trigger<'_> {
    fn build(self, app: &App) -> El {
        let look = app.look();
        let open = app.menu(self.key).is_some();
        let e = control(look, self.key, open)
            .max_w(self.max)
            .role("button")
            .label(self.name)
            .expanded(open)
            .child(self.glyph)
            .child(self.label);
        if self.disabled {
            return e.disabled(true);
        }
        e.hover_group().hover_fill(hover(look)).cursor(Cursor::Pointer)
    }
}

fn hover(look: &Look) -> rune::Color {
    let soft = look.var("--fill-soft");
    match look.dark {
        true => fade(look.c.muted, 0.5),
        false if soft.a > 0.0 => soft,
        false => fade(look.c.muted, 0.7),
    }
}

fn control(look: &Look, key: &str, open: bool) -> El {
    let e = hrow()
        .key(key)
        .h(28.0)
        .shrink()
        // `px-1.5` inside a button's own clear border.
        .px(7.0)
        .gap(6.0)
        .items_center()
        .radius(radius::MD);
    let e = if open { e.fill(look.fill_soft()) } else { e };
    focus_ring(look, e)
}

/// Muted, with the full ink while its button is hovered or its menu is open.
fn ink(app: &App, key: &str, e: El) -> El {
    let c = &app.look().c;
    match app.menu(key) {
        Some(_) => e.color(c.foreground),
        None => e.color(c.muted_foreground).group_color(c.foreground),
    }
}

fn glyph(app: &App, key: &str, i: &'static Icon) -> El {
    ink(app, key, icon(i, 14.0))
}

fn words(app: &App, key: &str, words: impl Into<String>) -> El {
    ink(app, key, text(words.into()).font(LABEL).truncate())
}

/// What a menu's own row says, in the menu's ink.
fn said(look: &Look, words: impl Into<String>) -> El {
    let words = text(words.into()).font(type_::UI);
    lit(look, words.color(look.var("--popover-foreground")))
}

/// Everything in the highlighted row takes its ink, however quiet at rest.
fn lit(look: &Look, e: El) -> El {
    e.group_color(look.var("--accent-foreground"))
}

/// Under the trigger, lined up with its left edge.
fn below(key: &str) -> At {
    At::Key(key.into(), rune::Side::Bottom)
}

/// What pressing the chord does, over the control it does it to.
fn tip(app: &App, e: El, says: &str, shortcut: Shortcut) -> El {
    e.help(says).help_keys(keycaps(app, shortcut))
}

/// Off, the branch picker beside it decides where the task runs. On, that is
/// replaced by where the worktree starts.
fn worktree(app: &App, on: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let thumb = el()
        .size(10.0, 10.0)
        .radius(5.0)
        .fill(c.background)
        .offset(if on { 8.0 } else { 0.0 }, 0.0);
    let track = hrow()
        .size(20.0, 12.0)
        .padding(1.0)
        .items_center()
        .radius(6.0)
        .fill(if on { c.primary } else { fade(c.muted_foreground, 0.3) })
        .child(thumb);
    let label = text("Worktree").font(LABEL);
    let label = if on {
        label.color(c.foreground)
    } else {
        label.color(c.muted_foreground).group_color(c.foreground)
    };
    let e = control(look, "new-task/worktree", false)
        .role("switch")
        .label("Worktree")
        .checked(on)
        .hover_group()
        .hover_fill(hover(look))
        .press_offset(0.0, 1.0)
        .cursor(Cursor::Pointer)
        .child(track)
        .child(label)
        .on_press(|app: &mut App| {
            state::toggle_worktree(app);
            state::settle(app);
        });
    tip(app, e, "Run in a worktree", Shortcut::WorktreeToggle)
}
