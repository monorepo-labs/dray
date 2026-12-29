//! What the newest turn that wrote anything changed, file by file
//! (`components/ChangesPanel.tsx`, and what `App.tsx` feeds it).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use rune::{Cursor, El, col, el, icon, memo, row, text};
use ui_base::icons::{file_icon, lucide};
use ui_base::kit::{Button, Size, TRANSITION, Variant, divider, focus_ring};
use ui_base::{Action, App, PanelTab, View, fade, type_};
use ui_code::{CODE_THEME_KEY, CodeLook, diff_view};
use ui_prs::counts;

use crate::bits::{centred, inks, note, ruled, scroller, size};
use crate::changes::{Range, change_range, last_tool_result, split_path, writing_turns};
use crate::data::{ChangeSet, ChangedFile, unreadable_text};
use crate::reads::{self, FileRead, FileWant, Slot, Spot, Want};
use crate::{Turns, busy, fx, held, state};

#[derive(Default)]
pub struct PanelState {
    /// The rows the reader opened, by path, so a refresh leaves them open.
    open: HashSet<String>,
    turns: Turns,
    scroll: Rc<Cell<f32>>,
}

/// The files `set` lists, each with a row of its own.
fn paths(set: &ChangeSet) -> Vec<String> {
    set.files.iter().map(|f| f.path.clone()).collect()
}

impl PanelState {
    pub fn open(&mut self, rows: &[&str]) {
        self.open.extend(rows.iter().map(|r| r.to_string()));
    }
}

/// What a transcript says of its turns.
struct Facts {
    turns: (Vec<Range>, Option<Range>),
    last_tool: String,
}

/// [`Facts`] by session, for the version of the transcript they came from.
#[derive(Default)]
pub struct Derived(RefCell<HashMap<String, (u64, Rc<Facts>)>>);

impl Derived {
    pub fn keep(&self, keep: impl Fn(&str) -> bool) {
        self.0.borrow_mut().retain(|id, _| keep(id));
    }
}

fn facts(app: &App, id: &str) -> Rc<Facts> {
    let chat = app.store.chats.get(id);
    let version = chat.map_or(u64::MAX, |c| c.version);
    let mut all = held(app).derived.0.borrow_mut();
    if let Some((of, facts)) = all.get(id)
        && *of == version
    {
        return facts.clone();
    }
    let events = chat.map_or(&[][..], |c| &c.events[..]);
    let facts = Rc::new(Facts {
        turns: writing_turns(events, 2, true),
        last_tool: last_tool_result(events).into(),
    });
    all.insert(id.into(), (version, facts.clone()));
    facts
}

/// What a working-tree read is keyed on: a tool finishing, or a turn ending.
/// A task whose transcript is not held has its index entry stand in.
pub fn write_revision(app: &App, id: &str, ended: u64) -> String {
    if app.store.chats.contains_key(id) {
        format!("{}:{ended}", facts(app, id).last_tool)
    } else {
        let modified = app.store.session(id).map_or("", |i| &i.modified);
        format!("{modified}:{}", busy(app, id))
    }
}

pub fn panel(app: &App, id: &str) -> El {
    let look = app.look();
    let all = held(app);
    let facts = facts(app, id);
    // Only where the held turns took snapshots at all: a session in a plain
    // directory has nothing further up either.
    let need = match &facts.turns.1 {
        Some(_) => 2 - facts.turns.0.len(),
        None => 0,
    };
    let range = change_range(&facts.turns, app.store.older_writes(id, need));
    // The panel keeps a tab it leaves drawn but hidden, and that one reads nothing.
    let active = app.nav.panel == Some(PanelTab::Changes);

    let cwd = app.store.session(id).map(|i| i.cwd.clone()).unwrap_or_default();
    let mine = all.panels.get(id);
    let busy = busy(app, id);
    let want = |range: Option<Range>| Want {
        cwd: cwd.clone(),
        head: range.as_ref().and_then(|r| r.head.clone()),
        baseline: range.map(|r| r.baseline),
        active,
        ..Want::default()
    };
    let current = Want {
        revision: write_revision(app, id, mine.map_or(0, |p| p.turns.ended)),
        busy,
        ..want(range.shown.clone())
    };
    let read = all.reads.ranges.get(&(id.into(), Slot::Panel));
    // A finished turn not read yet waits: the one before it would flash by.
    let empty = match read {
        Some(r) if current.head.is_some() => r.is_empty(),
        Some(r) => r.changes.is_none() || r.is_empty(),
        None => current.head.is_none(),
    };
    let previous = Want {
        active: active && empty,
        ..want(range.previous)
    };
    let before = all.reads.ranges.get(&(id.into(), Slot::Previous));
    // A failed read keeps its own range, so its error is not hidden.
    let stand_in = before.filter(|p| empty && p.changes.is_some() && read.is_none_or(|r| r.error.is_none()));
    let shown = stand_in.or(read);

    let effects = {
        let of = || id.to_string();
        let (turns, back, now, prev, gone) = (of(), of(), of(), of(), of());
        let (current_, previous_) = (current.clone(), previous.clone());
        el().key(format!("changes/panel/{id}"))
            .absolute(0.0, 0.0)
            .on_unmount(move |app: &mut App, _| {
                state(app).reads.hide(&gone, &[Slot::Panel, Slot::Previous]);
                // Not where another task's panel took over, which asks for its own.
                let (panel, on) = (app.nav.panel, app.nav.session.as_ref());
                if panel != Some(PanelTab::Changes) || on.is_none_or(|on| *on == gone) {
                    app.chats(|store| store.watch_writes(None));
                }
            })
            .child(fx("turns", busy, move |app, _| {
                state(app).panels.entry(turns.clone()).or_default().turns.see(busy);
            }))
            .child(fx("older", (active, need), move |app, _| {
                app.chats(|store| store.watch_writes(active.then_some((&back, need))));
            }))
            .child(fx("current", &current, move |app, _| {
                reads::sync_range(app, &now, Slot::Panel, current_.clone());
            }))
            .child(fx("previous", &previous, move |app, _| {
                reads::sync_range(app, &prev, Slot::Previous, previous_.clone());
            }))
    };

    let changes = shown.and_then(|r| r.changes.as_ref());
    // A row that leaves the list forgets it was open.
    let rows = changes.map(|set| {
        let (id, paths) = (id.to_string(), paths(set));
        fx("rows", paths.clone(), move |app, _| {
            let state = state(app);
            if let Some(panel) = state.panels.get_mut(&id) {
                panel.open.retain(|p| paths.contains(p));
            }
            state.reads.keep_files(&id, &paths);
        })
    });
    let effects = effects.children(rows);
    let error = shown.and_then(|r| r.error.as_ref());
    let body = match (changes, error) {
        // Its snapshot is on the turn's prompt, which is still to come.
        _ if range.shown.is_none() && app.store.chats.get(id).is_some_and(|c| c.begins_inside()) => {
            centred(look, "Reading the working tree…", false, 32.0)
        }
        // A directory that is no repository records no snapshot.
        _ if range.shown.is_none() => centred(
            look,
            "No snapshot for this session. This panel needs a git repository.",
            false,
            32.0,
        ),
        (None, Some(error)) => centred(look, error.clone(), true, 32.0),
        (None, None) => centred(look, "Reading the working tree…", false, 32.0),
        (Some(set), _) if set.files.is_empty() => nothing(app),
        (Some(set), _) => list(app, id, &cwd, set),
    };
    col().w_full().h_full().min_h(0.0).child(effects).child(body)
}

/// A turn that wrote nothing, and the way to what the repository holds.
fn nothing(app: &App) -> El {
    let look = app.look();
    let words = row()
        .items_center()
        .gap(8.0)
        .child(
            icon(&lucide::GIT_COMPARE, 16.0)
                .icon_stroke_scale(0.75)
                .color(look.c.muted_foreground),
        )
        .child(
            text("No files changed this turn.")
                .font(type_::UI)
                .color(look.var("--sidebar-foreground")),
        );
    let open = Button::new("changes/open-diff")
        .label("Open Diff view")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .build(look)
        .on_press(|app: &mut App, tx: &mut rune::Tx| app.act(Action::Show(View::Changes), tx));
    let stack = col().items_center().gap(12.0).child(words).child(open);
    row().w_full().h_full().min_h(0.0).center().padding(16.0).child(stack)
}

fn list(app: &App, id: &str, cwd: &str, set: &Rc<ChangeSet>) -> El {
    let look = app.look();
    let n = set.files.len();
    let muted = look.c.muted_foreground;
    let head = row()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .pt(12.0)
        .pb(8.0)
        .child(
            text("Latest changes")
                .font(type_::UI)
                .color(look.var("--sidebar-foreground")),
        )
        .child(
            text(format!("{n} file{}", if n > 1 { "s" } else { "" }))
                .font(type_::UI)
                .color(muted),
        )
        .child(counts(look, set.added, set.removed));
    let open = held(app).panels.get(id).map(|p| &p.open);
    let rows = set.files.iter().map(|file| {
        let open = !file.binary && open.is_some_and(|o| o.contains(&file.path));
        let head = memo(
            format!("changes/head/{}", file.path),
            (
                look.version(),
                id,
                open,
                file.added,
                file.removed,
                file.binary,
                &file.old_path,
            ),
            || file_head(app, id, file, open),
        );
        col()
            .key(format!("file/{}", file.path))
            .w_full()
            .shrink_by(0.0)
            .child(head)
            .children(open.then(|| file_body(app, id, cwd, set, file).key("body")))
            .child(divider(look).key("rule"))
    });
    let at = held(app).panels.get(id).map(|p| &p.scroll);
    let rows = scroller(look, format!("changes/files/{id}"), at, rows);
    col().w_full().h_full().min_h(0.0).child(ruled(look, head)).child(rows)
}

fn file_head(app: &App, id: &str, file: &ChangedFile, open: bool) -> El {
    let look = app.look();
    let (muted, ink) = (look.c.muted_foreground, look.var("--sidebar-foreground"));
    let (dir, name) = split_path(&file.path);
    let from = file.old_path.as_deref().map(|p| format!(" ← {}", split_path(p).1));
    let chevron = icon(&lucide::CHEVRON_RIGHT, 14.0)
        .color(muted)
        .shrink_by(0.0)
        .rotate(if open { FRAC_PI_2 } else { 0.0 })
        .rotate_motion(TRANSITION)
        .animated_changes()
        .dim(if file.binary { 0.0 } else { 1.0 });
    // The directory comes first and so is what a narrow panel keeps, as in React.
    let path = inks(
        &[(dir, muted), (name, ink), (from.as_deref().unwrap_or(""), muted)],
        type_::UI,
    );
    let e = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(10.0)
        .child(chevron)
        .child(file_icon(&file.path, false, 16.0))
        .child(path.truncate().grow(1.0).flex_basis(0.0).min_w(0.0))
        .child(size(look, file))
        .role("button")
        .label(spoken(file, &[dir, name].concat()));
    if file.binary {
        return e;
    }
    let spot: Spot = (id.into(), Some(file.path.clone()));
    focus_ring(look, e)
        .expanded(open)
        .cursor(Cursor::Pointer)
        .hover_fill(fade(look.var("--sidebar-accent"), 0.5))
        .on_press(move |app: &mut App| {
            let path = spot.1.clone().unwrap_or_default();
            let open = &mut state(app).panels.entry(spot.0.clone()).or_default().open;
            if !open.remove(&path) {
                open.insert(path);
            } else {
                reads::close_file(app, &spot);
            }
        })
}

fn file_body(app: &App, id: &str, cwd: &str, set: &ChangeSet, file: &ChangedFile) -> El {
    let look = app.look();
    let spot: Spot = (id.into(), Some(file.path.clone()));
    let want = FileWant::new(cwd, set, file);
    let read = held(app).reads.files.get(&spot);
    let of = spot.clone();
    let effect = fx("read", &want, {
        let want = want.clone();
        move |app, _| reads::sync_file(app, of.clone(), want.clone())
    });
    let body = drawn(app, spot, read, format!("changes/diff/{id}/{}", file.path), None);
    col().w_full().child(effect).child(divider(look)).child(body)
}

#[cfg(test)]
thread_local! {
    /// Diffs drawn afresh.
    pub static BUILT: Cell<usize> = const { Cell::new(0) };
}

/// The diff of the file at `spot`, or what stands where it would be. In a pane
/// of its own `split` says which way; in a row there is no pane. `key` carries
/// the session, since a press in the diff goes to `spot`.
pub fn drawn(app: &App, spot: Spot, read: Option<&FileRead>, key: String, split: Option<bool>) -> El {
    let look = app.look();
    let Some(read) = read else {
        return note(look, "Loading…", false);
    };
    if let Some(error) = &read.error {
        return note(look, error.clone(), true);
    }
    let Some(loaded) = &read.loaded else {
        return note(look, "Loading…", false);
    };
    if let Some(why) = loaded.unreadable {
        return note(look, unreadable_text(why), false);
    }
    let look = CodeLook::new(look, app.prefs.str(CODE_THEME_KEY));
    // Over the view's own, which reads the whole text again to know it.
    let version = (look.version(), read.version(), split, ui_code::version());
    memo(key.clone(), version, || {
        #[cfg(test)]
        BUILT.set(BUILT.get() + 1);
        let view = diff_view(key.clone(), &look, &loaded.sides, &read.opened);
        let view = match split {
            Some(split) => view.pane(split),
            None => view.bare(),
        };
        let spot = spot.clone();
        let view = view.on_press(move |app: &mut App, press, _| {
            if let Some(file) = state(app).reads.files.get_mut(&spot) {
                file.opened.press(press);
            }
        });
        view.build().shrink_by(0.0)
    })
}

/// What a file's row says aloud: all it shows, as a button names itself.
pub fn spoken(file: &ChangedFile, path: &str) -> String {
    let mut words = path.to_string();
    if let Some(old) = &file.old_path {
        words += &format!(" ← {}", split_path(old).1);
    }
    if file.binary {
        return words + " binary";
    }
    for (sign, n) in [('+', file.added), ('−', file.removed)] {
        if n > 0 {
            words += &format!(" {sign}{n}");
        }
    }
    words
}
