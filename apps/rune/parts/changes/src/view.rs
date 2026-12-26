//! The Diff view: what is uncommitted, what has been committed, and the diff of
//! whichever file is selected (`components/changes/ChangesView.tsx`).

use std::cell::Cell;
use std::rc::Rc;

use rune::{Cursor, El, Side, col, el, memo, row, text};
use ui_base::icons::file_icon;
use ui_base::kit::{Tip, divider, focus_ring};
use ui_base::theme::Theme;
use ui_base::{App, Page, Place, Shortcut, View, faces, fade, hint, radius, store::time, type_};

use crate::bits::{centred, scroller, size};
use crate::changes::split_path;
use crate::commit::{SubTab, commit_base, default_sub_tab};
use crate::data::{ChangeSet, ChangedFile, Commit};
use crate::panel::{spoken, write_revision};
use crate::reads::{self, HeadRead, LIVE_REFRESH_GAP, LogKind, LogRead, RangeRead, Slot, Want};
use crate::{Pose, Turns, busy, fx, held, pane, state};

/// Two lines of the interface's type, which a closed commit message is cut to.
const CLAMP: usize = 2;

#[derive(Default)]
pub struct ViewState {
    /// How many draw it: the main column, which keeps it hidden behind the
    /// row's other tabs, and a split card.
    pub mounted: usize,
    /// None of them is on screen.
    resting: bool,
    /// How many times it came back from that, each of which reads everything again.
    wakes: u64,
    turns: Turns,
    cwd: String,
    /// `None` until the reader picks or both reads behind the default answer.
    pick: Option<SubTab>,
    /// History's open commit.
    commit: Option<Commit>,
    branch_sha: Option<String>,
    working_path: Option<String>,
    /// One for each commit tab: a shared one would open a file of the same name
    /// in the other tab's commit.
    commit_path: Option<String>,
    branch_path: Option<String>,
    /// The commit whose whole message is up.
    message: Option<String>,
    /// The commit whose message two lines cannot hold.
    clipped: Option<String>,
    /// Where the reader left the list.
    scroll: Rc<Cell<f32>>,
    /// The session on screen as this one was drawn.
    row: Option<String>,
    ticks: u64,
    ticker: u64,
}

impl ViewState {
    #[cfg(test)]
    pub fn tab(&self) -> Option<SubTab> {
        self.pick
    }

    #[cfg(test)]
    pub fn pick_file(&mut self, path: &str) {
        self.working_path = Some(path.into());
    }

    #[cfg(test)]
    pub fn unfolded(&self) -> bool {
        self.message.is_some()
    }

    #[cfg(test)]
    pub fn scrolled(&self) -> Rc<Cell<f32>> {
        self.scroll.clone()
    }

    pub fn pose(&mut self, pose: Pose, cwd: String) {
        self.cwd = cwd;
        let file = pose.file.map(str::to_string);
        self.pick = pose.tab;
        self.commit = pose.commit.and_then(|c| serde_json::from_value(c).ok());
        self.message = self.commit.as_ref().filter(|_| pose.message).map(|c| c.sha.clone());
        match pose.tab {
            Some(SubTab::Branch) => self.branch_path = file,
            Some(SubTab::History) => self.commit_path = file,
            _ => self.working_path = file,
        }
    }
}

/// Lets go of the picks a page covered and nothing shows again.
pub fn uncovered(app: &mut App) {
    let left = |(id, v): (&String, &ViewState)| (is_pick(id) && v.mounted == 0).then(|| id.clone());
    let left: Vec<_> = state(app).views.iter().filter_map(left).collect();
    for id in left {
        forget(app, &id);
    }
}

fn forget(app: &mut App, id: &str) {
    let state = state(app);
    state.views.remove(id);
    state.reads.keep(|of| of != id);
}

fn mine<'a>(app: &'a mut App, id: &str) -> &'a mut ViewState {
    state(app).views.entry(id.into()).or_default()
}

/// Whether a Diff view is on screen nowhere, though something may hold it.
fn rests(app: &App, id: &str) -> bool {
    let session = app.nav.session.as_ref();
    let row = app.nav.row.as_ref().or(session);
    let cards = row.zip(ui_splits::of(app)).map(|(row, splits)| (row, &splits.panes));
    if is_pick(id) {
        // Its card is named for its tab, without the session picked in it.
        let tab = id.rsplit_once(':').map_or(id, |(tab, _)| tab);
        return cards.is_some_and(|(row, panes)| panes.rests(row, tab));
    }
    let main = app.nav.view == View::Changes && session.is_some_and(|s| s == id);
    let card = cards.is_some_and(|(row, panes)| row == id && panes.split_panes(row).iter().any(|k| k == "changes"));
    app.nav.main() != Page::Task || !(main || card)
}

/// Stops the reads of a view that went off screen, and starts them over as it
/// comes back. A card is not drawn at rest, so no effect of its own can.
pub fn rest(app: &mut App) -> bool {
    let views = held(app).views.iter().filter(|(_, v)| v.mounted > 0);
    let moved: Vec<_> = views
        .filter(|(id, v)| rests(app, id) != v.resting)
        .map(|(id, _)| id.clone())
        .collect();
    for id in &moved {
        let view = mine(app, id);
        view.resting = !view.resting;
        if view.resting {
            view.ticker = 0;
            state(app).reads.hide(id, &[Slot::Working, Slot::Commit]);
        } else {
            view.wakes += 1;
        }
    }
    !moved.is_empty()
}

/// Reads a picked task's tree again as it works. No tool of its own is heard
/// finishing here: its transcript is not held.
fn tick(app: &mut App, id: &str) {
    let next = state(app).reads.next();
    mine(app, id).ticker = next;
    let of = id.to_string();
    app.after(LIVE_REFRESH_GAP, move |app, _| {
        if let Some(view) = state(app).views.get_mut(&of).filter(|v| v.ticker == next) {
            view.ticks += 1;
            tick(app, &of);
        }
    });
}

/// Everything a draw works out from the reads, by reference.
struct Now<'a> {
    head: Option<&'a HeadRead>,
    working: Option<&'a RangeRead>,
    branch: Option<&'a LogRead>,
    history: Option<&'a LogRead>,
    tab: SubTab,
    /// The commit open in the pane, whichever of the two tabs opened it.
    open: Option<&'a Commit>,
}

fn now<'a>(app: &'a App, id: &str) -> Now<'a> {
    let all = held(app);
    let view = all.views.get(id);
    let log = |kind| all.reads.logs.get(&(id.into(), kind));
    let working = all.reads.ranges.get(&(id.into(), Slot::Working));
    let (branch, history) = (log(LogKind::Branch), log(LogKind::History));
    let tab = view.and_then(|v| v.pick).unwrap_or_else(|| derived(working, branch));
    let open = match tab {
        SubTab::Uncommitted => None,
        // The newest unless one is picked, so the tab opens on a diff.
        SubTab::Branch => branch.and_then(|b| {
            let picked = view.and_then(|v| v.branch_sha.as_ref());
            let held = b.commits.iter().find(|c| Some(&c.sha) == picked);
            held.or(b.commits.first())
        }),
        SubTab::History => view.and_then(|v| v.commit.as_ref()),
    };
    Now {
        head: all.reads.heads.get(id),
        working,
        branch,
        history,
        tab,
        open,
    }
}

fn derived(working: Option<&RangeRead>, branch: Option<&LogRead>) -> SubTab {
    let set = working.and_then(|w| w.changes.as_ref());
    default_sub_tab(
        set.is_some_and(|s| !s.files.is_empty()),
        set.is_some(),
        branch.is_some_and(|b| !b.commits.is_empty()),
    )
}

/// ⌘⇧← and ⌘⇧→, in every Diff view on screen: a split can hold one beside another.
pub fn step(app: &mut App, by: isize) -> bool {
    if app.nav.page != Page::Task {
        return false;
    }
    let shown = held(app).views.iter().filter(|(_, v)| v.mounted > 0 && !v.resting);
    let mut ids: Vec<_> = shown.map(|(id, _)| id.clone()).collect();
    if let Some(id) = app.nav.session.clone().filter(|_| app.nav.view == View::Changes)
        && !ids.contains(&id)
    {
        ids.push(id);
    }
    for id in &ids {
        let at = now(app, id).tab;
        // Past either end nothing is picked, so the default can still settle.
        if at.step(by) != at {
            pick(app, id, at.step(by));
        }
    }
    !ids.is_empty()
}

fn pick(app: &mut App, id: &str, tab: SubTab) {
    let was = now(app, id).tab;
    let view = mine(app, id);
    view.pick = Some(tab);
    // Branch and History are one list in React, which keeps its place between them.
    if was != tab && [was, tab].contains(&SubTab::Uncommitted) {
        view.scroll = Rc::default();
    }
    fold(app, id);
}

/// A message unfolds for as long as its commit stays the open one.
fn fold(app: &mut App, id: &str) {
    let open = now(app, id).open.map(|c| c.sha.clone());
    let view = mine(app, id);
    if view.message != open {
        view.message = None;
    }
}

/// The file picked, or the first: with a pane of its own, opening one hides nothing.
fn picked<'a>(set: Option<&'a Rc<ChangeSet>>, path: Option<&String>) -> Option<(&'a ChangeSet, &'a ChangedFile)> {
    let set = set?;
    let named = set.files.iter().find(|f| Some(&f.path) == path);
    Some((&**set, named.or(set.files.first())?))
}

/// Whether this is a bot row's tab on a session it picked, and not a session's own view.
pub fn is_pick(id: &str) -> bool {
    id.starts_with("pick:")
}

/// The session a view is about: itself, or a pick's `pick:<tab>:<session>`.
fn session_of(id: &str) -> &str {
    if is_pick(id) {
        id.rsplit(':').next().unwrap_or(id)
    } else {
        id
    }
}

/// A Diff view: a session's own, or a bot row's pick, led by its picker.
pub fn view(app: &App, id: &str) -> El {
    let look = app.look();
    let session = session_of(id);
    let picker = app.draw(Place::PickHead(id));
    let cwd = app.store.session(session).map(|i| i.cwd.clone()).unwrap_or_default();
    let effects = effects(app, id, session, &cwd);
    let now = now(app, id);
    let working = now.working.and_then(|w| w.changes.as_ref());
    if now.head.is_some_and(|h| h.settled && h.tree.is_none()) && working.is_none() {
        let note = centred(look, "This session is not in a git repository.", false, 24.0);
        let side = picker.map(|picker| side().child(picker));
        let rule = side.is_some().then(|| rule(look));
        return row()
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(effects)
            .children(side)
            .children(rule)
            .child(col().grow(1.0).min_w(0.0).h_full().child(note));
    }

    let none = ViewState::default();
    let view = held(app).views.get(id).unwrap_or(&none);
    let of_commit = held(app).reads.ranges.get(&(id.into(), Slot::Commit));
    let of_commit = of_commit
        .and_then(|r| r.changes.as_ref())
        .filter(|_| now.open.is_some());
    let files = of_commit.map_or(&[][..], |set| &set.files);
    let (set, path) = match now.tab {
        SubTab::Uncommitted => (working, &view.working_path),
        SubTab::Branch => (of_commit, &view.branch_path),
        SubTab::History => (of_commit, &view.commit_path),
    };
    let file = picked(set, path.as_ref());
    let selected = file.map(|(_, f)| f.path.as_str());

    let list = match now.tab {
        SubTab::Uncommitted => match working {
            Some(set) if !set.files.is_empty() => {
                let rows = set.files.iter().map(|f| file_row(app, id, f, selected, now.tab));
                scroller(look, format!("changes/working/{id}"), Some(&view.scroll), rows)
            }
            Some(_) => said(look, "No uncommitted changes.", false),
            None => said(look, "Reading the working tree…", false),
        },
        SubTab::Branch | SubTab::History => {
            let (log, kind, empty) = match now.tab {
                SubTab::Branch => (now.branch, LogKind::Branch, NO_BRANCH),
                _ => (now.history, LogKind::History, "No commits yet."),
            };
            let open = now.open.map(|c| c.sha.as_str());
            history(app, id, log, kind, open, files, selected, empty)
        }
    };
    let side = side()
        .children(picker)
        .child(tabs(app, id, now.tab, working.map_or(0, |s| s.files.len())))
        .child(list);

    let empty = match now.tab {
        SubTab::History if now.open.is_none() => "Open a commit to see what it changed.",
        SubTab::Branch if now.open.is_none() => NO_BRANCH,
        _ => "Select a file to see what changed.",
    };
    let main = col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .children(now.open.map(|c| message(app, id, view, c)))
        .child(pane::pane(app, id, &cwd, file, empty));
    row()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(effects)
        .child(side)
        .child(rule(look))
        .child(main)
}

fn side() -> El {
    col().w(287.0).shrink_by(0.0).h_full().min_h(0.0)
}

fn rule(look: &Theme) -> El {
    el().w(1.0).h_full().shrink_by(0.0).fill(look.c.border)
}

const NO_BRANCH: &str = "This branch has no commits of its own yet.";

/// The reads, each asked again when what it was asked with moves.
fn effects(app: &App, id: &str, session: &str, cwd: &str) -> El {
    let picked = is_pick(id);
    let now = now(app, id);
    let busy = busy(app, session);
    let (ended, ticks) = held(app).views.get(id).map_or((0, 0), |v| (v.turns.ended, v.ticks));
    // What moves the logs, and what moves the tree.
    let (ended, revision) = if picked {
        let modified = app.store.session(session).map_or("", |i| &i.modified);
        let ended = format!("{modified}:{busy}");
        let revision = format!("{ended}:{ticks}");
        (ended, revision)
    } else {
        (ended.to_string(), write_revision(app, session, ended))
    };
    let working = Want {
        cwd: cwd.into(),
        baseline: now.head.and_then(|h| h.tree.clone()),
        head: None,
        revision: revision.clone(),
        active: true,
        busy,
    };
    let commit = Want {
        cwd: cwd.into(),
        baseline: now.open.map(|c| commit_base(c).into()),
        head: now.open.map(|c| c.sha.clone()),
        active: now.open.is_some(),
        ..Want::default()
    };
    // The logs move as a turn ends; what an agent commits before that can wait.
    let log = |kind: LogKind, active: bool| {
        let (id, cwd) = (id.to_string(), cwd.to_string());
        let deps = (cwd.clone(), &ended, active);
        fx(kind.name(), deps, move |app, _| {
            reads::sync_log(app, &id, kind, &cwd, active);
        })
    };
    let answered = now.working.is_some_and(|w| w.changes.is_some()) && now.branch.is_some_and(|b| b.settled);
    let undecided = held(app).views.get(id).is_none_or(|v| v.pick.is_none());

    let of = || id.to_string();
    let (up, down, turns, folder, tip, tree, open, settle) = (of(), of(), of(), of(), of(), of(), of(), of());
    let beat = of();
    let (here, there) = (cwd.to_string(), cwd.to_string());
    let (working_, commit_) = (working.clone(), commit.clone());
    let wakes = held(app).views.get(id).map_or(0, |v| v.wakes);
    let reading = el()
        .key(format!("reading/{wakes}"))
        .absolute(0.0, 0.0)
        .children(picked.then(|| {
            fx("tick", busy, move |app, _| {
                mine(app, &beat).ticker = 0;
                if busy {
                    tick(app, &beat);
                }
            })
        }))
        .child(fx("turns", busy, move |app, _| mine(app, &turns).turns.see(busy)))
        // Another directory is another repository: the tab picked for one says
        // nothing about the other.
        .child(fx("folder", cwd, move |app, _| {
            let view = mine(app, &folder);
            if view.cwd != here {
                view.cwd = here.clone();
                view.pick = None;
            }
        }))
        // On every tool, not the turn's end: a commit made in the middle of one
        // moves HEAD, and a stale one would list it as uncommitted.
        .child(fx("head", (cwd, &revision), move |app, _| {
            reads::sync_head(app, &tip, &there);
        }))
        .child(fx("working", &working, move |app, _| {
            reads::sync_range(app, &tree, Slot::Working, working_.clone());
        }))
        .child(log(LogKind::Branch, true))
        .child(log(LogKind::History, now.tab == SubTab::History))
        .child(fx("commit", &commit, move |app, _| {
            reads::sync_range(app, &open, Slot::Commit, commit_.clone());
        }))
        // Decided once, when both have answered, and held: worked out on every
        // draw it would step the reader off what they are reading.
        .child(fx("settle", answered && undecided, move |app, _| {
            if answered && undecided {
                let tab = crate::view::now(app, &settle).tab;
                mine(app, &settle).pick = Some(tab);
            }
        }));
    el().key(format!("changes/view/{id}"))
        .absolute(0.0, 0.0)
        .on_mount(move |app: &mut App, _| {
            let row = app.nav.session.clone();
            let resting = rests(app, &up);
            let view = mine(app, &up);
            view.mounted += 1;
            (view.resting, view.row) = (resting, row);
        })
        .on_unmount(move |app: &mut App, _| {
            let row = app.nav.session.clone();
            let covered = app.nav.page != Page::Task;
            let view = mine(app, &down);
            view.mounted = view.mounted.saturating_sub(1);
            if view.mounted > 0 {
                return;
            }
            view.ticker = 0;
            let covered = covered && view.row == row;
            state(app).reads.hide(&down, &[Slot::Working, Slot::Commit]);
            // React hides a pick under a page, and unmounts it for another tab.
            if picked && !covered {
                forget(app, &down);
            }
        })
        .children((!rests(app, id)).then_some(reading))
}

fn tabs(app: &App, id: &str, at: SubTab, uncommitted: usize) -> El {
    let look = app.look();
    let c = &look.c;
    let caps = hint(app, &[Shortcut::SubtabPrev, Shortcut::SubtabNext]);
    let tab = |tab: SubTab| {
        let on = tab == at;
        let id = id.to_string();
        let label = text(tab.label()).font(type_::UI);
        let key = format!("changes/tab/{id}/{}", tab.label());
        let mut e = row()
            .key(key.clone())
            .role("button")
            .label(match tab {
                SubTab::Uncommitted if uncommitted > 0 => format!("{} {uncommitted}", tab.label()),
                _ => tab.label().into(),
            })
            .a11y_selected(on)
            .px(8.0)
            .py(4.0)
            .gap(4.0)
            .radius(radius::MD)
            .cursor(Cursor::Pointer)
            .hover_group();
        e = if on {
            e.fill(look.var("--sidebar-accent"))
                .child(label.color(look.var("--sidebar-accent-foreground")))
        } else {
            e.child(label.color(c.muted_foreground).group_color(c.foreground))
        };
        let count = (tab == SubTab::Uncommitted && uncommitted > 0)
            .then(|| text(uncommitted.to_string()).font(type_::UI).color(c.muted_foreground));
        // Only the caps: the name is on the button. The same ones on each, since
        // they name the chord and not the way to it from here.
        let e = focus_ring(look, e.children(count)).on_press(move |app: &mut App| pick(app, &id, tab));
        app.tip(&key, e, Tip::empty().keys(caps.clone()).side(Side::Bottom))
    };
    let row = row()
        .h(35.0)
        .w_full()
        .items_center()
        .gap(2.0)
        .px(4.0)
        .children(SubTab::ALL.map(tab));
    crate::bits::ruled(look, row)
}

/// A list's one line when it has no rows.
fn said(look: &Theme, words: impl Into<String>, error: bool) -> El {
    let c = &look.c;
    row().w_full().px(12.0).py(24.0).child(
        text(words.into())
            .font(type_::UI)
            .color(if error { c.destructive } else { c.muted_foreground })
            .wrap()
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0),
    )
}

/// `FileList.tsx`'s row: the name first and whole, its directory giving way.
fn file_row(app: &App, id: &str, file: &ChangedFile, selected: Option<&str>, tab: SubTab) -> El {
    let look = app.look();
    let on = selected == Some(file.path.as_str());
    // What a press writes to is part of the row too.
    let version = (
        look.version(),
        (id, tab),
        on,
        file.added,
        file.removed,
        file.binary,
        &file.old_path,
    );
    memo(format!("changes/file/{id}/{}", file.path), version, || {
        let (muted, ink) = (look.c.muted_foreground, look.var("--sidebar-foreground"));
        let accent = look.var("--sidebar-accent");
        let (dir, name) = split_path(&file.path);
        let words = |s: &str, ink| text(s.to_string()).font(type_::UI).color(ink);
        let path = row()
            .items_center()
            .gap(6.0)
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .child(words(name, ink).truncate().shrink().min_w(0.0))
            // The folder gives way whole before the name does.
            .children((!dir.is_empty()).then(|| {
                let dir = words(dir.trim_end_matches('/'), muted);
                dir.truncate().shrink_by(9999.0).min_w(0.0)
            }))
            .children(
                file.old_path
                    .as_ref()
                    .map(|old| words(&format!("← {}", split_path(old).1), muted).shrink_by(0.0)),
            );
        let e = row()
            .role("button")
            .label(spoken(file, &[name, " ", dir.trim_end_matches('/')].concat()))
            .a11y_selected(on)
            .w_full()
            .shrink_by(0.0)
            .items_center()
            .gap(8.0)
            .py(6.0)
            .pr(12.0)
            // The step in is what says these belong to the commit over them.
            .pl(if tab == SubTab::Uncommitted { 12.0 } else { 24.0 })
            .cursor(Cursor::Pointer)
            .help(file.path.clone())
            .help_delay(0.5)
            .child(file_icon(&file.path, false, 16.0))
            .child(path)
            .child(size(look, file).shrink_by(0.0));
        let e = if on {
            e.fill(accent)
        } else {
            e.hover_fill(fade(accent, 0.5))
        };
        let (id, path) = (id.to_string(), file.path.clone());
        focus_ring(look, e).on_press(move |app: &mut App| {
            let view = mine(app, &id);
            let held = match tab {
                SubTab::Uncommitted => &mut view.working_path,
                SubTab::Branch => &mut view.branch_path,
                SubTab::History => &mut view.commit_path,
            };
            *held = Some(path.clone());
        })
    })
}

/// `HistoryList.tsx`: commits, newest first, the open one's files under it.
#[allow(clippy::too_many_arguments)]
fn history(
    app: &App,
    id: &str,
    log: Option<&LogRead>,
    kind: LogKind,
    open: Option<&str>,
    files: &[ChangedFile],
    selected: Option<&str>,
    empty: &str,
) -> El {
    let look = app.look();
    let c = &look.c;
    let Some(log) = log else {
        return said(look, empty, false);
    };
    if log.commits.is_empty() {
        return match &log.error {
            Some(error) => said(look, error.clone(), true),
            None if log.loading => said(look, "Reading the history…", false),
            None => said(look, empty, false),
        };
    }
    let tab = match kind {
        LogKind::Branch => SubTab::Branch,
        LogKind::History => SubTab::History,
    };
    // Said over the list and never in place of it: a page that failed to load
    // must not take the commits already here with it.
    let error = log.error.as_ref().map(|error| {
        row().w_full().shrink_by(0.0).px(12.0).py(8.0).child(
            text(error.clone())
                .font(type_::UI)
                .color(c.destructive)
                .wrap()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        )
    });
    let rows = log.commits.iter().map(|commit| {
        let on = open == Some(commit.sha.as_str());
        let list = on.then(|| {
            col()
                .w_full()
                .fill(fade(look.var("--sidebar-accent"), 0.2))
                .child(divider(look))
                .children(files.iter().map(|f| file_row(app, id, f, selected, tab)))
                .child(divider(look))
        });
        col()
            .key(format!("changes/commit/{}", commit.sha))
            .w_full()
            .shrink_by(0.0)
            .child(commit_row(app, id, commit, on, kind))
            .children(list)
    });
    let more = log.has_more.then(|| {
        let id = id.to_string();
        let e = row()
            .key("changes/more")
            .role("button")
            .label("Load more")
            .w_full()
            .shrink_by(0.0)
            .px(12.0)
            .py(8.0)
            .cursor(Cursor::Pointer)
            .hover_group()
            .child(
                text("Load more")
                    .font(type_::UI)
                    .color(c.muted_foreground)
                    .group_color(c.foreground),
            );
        focus_ring(look, e).on_press(move |app: &mut App| reads::load_more(app, &id, kind))
    });
    let at = held(app).views.get(id).map(|v| &v.scroll);
    let list = error.into_iter().chain(rows).chain(more);
    scroller(look, format!("{}/{id}", kind.name()), at, list)
}

fn commit_row(app: &App, id: &str, commit: &Commit, on: bool, kind: LogKind) -> El {
    let look = app.look();
    let when = time::relative(&commit.authored_at, app.now);
    memo(
        format!("changes/commit/{id}/{}", commit.sha),
        (
            look.version(),
            id,
            kind as u8,
            on,
            &when,
            &commit.subject,
            &commit.author,
            &commit.author_email,
        ),
        || {
            let (muted, ink) = (look.c.muted_foreground, look.var("--sidebar-foreground"));
            let accent = look.var("--sidebar-accent");
            let quiet = |s: &str| text(s.to_string()).font(type_::UI).color(muted);
            let subject = text(commit.subject.clone())
                .font(type_::UI)
                .color(ink)
                .truncate()
                .w_full();
            let photo = faces::avatar_url(&commit.author_email);
            let by = row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(faces::person_photo(look, &commit.author, 14.0, photo.as_deref()).shrink_by(0.0))
                .child(quiet(&commit.author).truncate().shrink().min_w(0.0))
                .child(quiet("·"))
                .child(quiet(&when));
            let e = col()
                .role("button")
                .label(format!("{} {} · {when}", commit.subject, commit.author))
                .expanded(on)
                .w_full()
                .gap(2.0)
                .px(12.0)
                .py(8.0)
                .cursor(Cursor::Pointer)
                .child(subject)
                .child(by);
            let e = if on {
                e.fill(accent)
            } else {
                e.hover_fill(fade(accent, 0.5))
            };
            let (id, commit) = (id.to_string(), commit.clone());
            focus_ring(look, e).on_press(move |app: &mut App| {
                let view = mine(app, &id);
                match kind {
                    // Never shut here: something is always open on this tab.
                    LogKind::Branch => {
                        view.branch_sha = Some(commit.sha.clone());
                        view.branch_path = None;
                    }
                    LogKind::History => {
                        let shut = view.commit.as_ref().is_some_and(|c| c.sha == commit.sha);
                        view.commit = (!shut).then(|| commit.clone());
                        view.commit_path = None;
                    }
                }
                fold(app, &id);
            })
        },
    )
}

/// `CommitMessage.tsx`: the open commit's words, over the diff they explain.
fn message(app: &App, id: &str, view: &ViewState, commit: &Commit) -> El {
    let look = app.look();
    let c = &look.c;
    let is = |sha: &Option<String>| sha.as_deref() == Some(&commit.sha);
    let (open, clipped) = (is(&view.message), is(&view.clipped));
    let head = row()
        .w_full()
        .gap(8.0)
        .child(
            text(commit.subject.clone())
                .font(type_::UI)
                .color(look.var("--sidebar-foreground"))
                .selectable(true)
                .wrap()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        )
        .child(
            text(commit.sha.chars().take(7).collect::<String>())
                .font(type_::UI.mono())
                .selectable(true)
                .color(c.muted_foreground),
        );
    let body = (!commit.body.is_empty()).then(|| {
        let words = || {
            text(commit.body.clone())
                .font(type_::UI)
                .color(c.muted_foreground)
                .wrap()
                .w_full()
        };
        let shown = words().selectable(true);
        let shown = if open { shown } else { shown.max_lines(CLAMP) };
        // The whole of it, laid out and never seen, is what says whether two
        // lines hold it at this width. Only while shut: open, it has no answer.
        let (id, sha) = (id.to_string(), commit.sha.clone());
        let measure = (!open).then(|| {
            let whole = words()
                .shrink_by(0.0)
                .a11y_hidden()
                .on_layout(move |app: &mut App, [_, _, _, h]| {
                    let over = h > type_::UI.line_height * CLAMP as f32 + 1.0;
                    mine(app, &id).clipped = over.then(|| sha.clone());
                });
            col()
                .key("measure")
                .w_full()
                .h(0.0)
                .clip_x()
                .clip_y()
                .dim(0.0)
                .child(whole)
        });
        col().w_full().pt(4.0).child(shown).children(measure)
    });
    let more = (clipped || open).then(|| {
        let (id, sha) = (id.to_string(), commit.sha.clone());
        let label = if open { "Show less" } else { "Show more" };
        let e = row()
            .key("changes/message/more")
            .role("button")
            .label(label)
            .expanded(open)
            .cursor(Cursor::Pointer)
            .hover_group()
            .child(
                text(label)
                    .font(type_::UI)
                    .color(c.muted_foreground)
                    .group_color(c.foreground),
            );
        let e = focus_ring(look, e).on_press(move |app: &mut App| {
            mine(app, &id).message = (!open).then(|| sha.clone());
        });
        // An inline button in a block of the page's own 16px text, whose line is 24px tall.
        row().h(24.0).items_start().pt(4.0).child(e)
    });
    let all = col()
        .key(format!("changes/message/{}", commit.sha))
        .w_full()
        .px(12.0)
        .py(8.0)
        .child(head)
        .children(body)
        .children(more);
    crate::bits::ruled(look, all)
}
