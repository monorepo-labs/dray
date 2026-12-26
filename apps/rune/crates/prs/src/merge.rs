//! The green split button that merges. The pull request panel's is
//! `PrPanel.tsx`'s, and the one cut to a row or a card is `TasksPanel.tsx`'s
//! `MergeControl`. Both name the method and ask once more, since a merge is the
//! one thing here that cannot be undone.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Item, Menu, Size, Variant, focus_ring, shadows, spinner};
use ui_base::rune::{Cursor, El, Side, TextStyle, Tx, icon, row, text};
use ui_base::theme::Theme;
use ui_base::{App, radius, type_};

use crate::panel::{PrActing, PrAction};
use crate::pr::{MergeVerdict, default_merge_method, merge_verdict};
use crate::state::Prs;
use crate::types::*;

const METHODS: [MergeMethod; 3] = [MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase];

impl MergeMethod {
    pub const fn label(self) -> &'static str {
        match self {
            MergeMethod::Squash => "Squash and merge",
            MergeMethod::Merge => "Create a merge commit",
            MergeMethod::Rebase => "Rebase and merge",
        }
    }

    /// What it does to the base branch's history, in the one line that tells them apart.
    pub const fn detail(self) -> &'static str {
        match self {
            MergeMethod::Squash => "All commits become one new commit on the base.",
            MergeMethod::Merge => "Every commit is kept, plus a merge commit joining the two histories.",
            MergeMethod::Rebase => "Each commit is replayed onto the base. Linear history, new SHAs.",
        }
    }
}

enum Run {
    Merging,
    Failed(String),
}

/// What every merge button on screen remembers, by its key.
#[derive(Default)]
pub(crate) struct Controls {
    picks: HashMap<String, MergeMethod>,
    confirming: HashSet<String>,
    /// The button whose method menu was opened last, and the method it was on.
    open: Option<(String, MergeMethod)>,
    /// A kept button's outlives it: a merge already sent must not offer its
    /// button again, or lose its error.
    runs: HashMap<String, Run>,
    /// Buttons that left mid-merge and were not kept.
    gone: HashSet<String>,
}

fn controls(app: &mut App) -> &mut Controls {
    &mut app.part_mut::<Prs>().controls
}

type OnMerge = Rc<dyn Fn(&mut App, MergeMethod, &mut Tx)>;

/// The two sizes it is drawn at.
#[derive(Clone, Copy)]
struct Form {
    size: Size,
    height: f32,
    /// With the 1px border every `button.tsx` carries.
    pad: f32,
    chevron_pad: f32,
    chevron: f32,
    font: f32,
}

const PANEL: Form = Form {
    size: Size::Sm,
    height: 28.0,
    pad: 11.0,
    chevron_pad: 7.0,
    chevron: 14.0,
    font: 12.8,
};

const ROW: Form = Form {
    size: Size::Xs,
    height: 24.0,
    pad: 9.0,
    chevron_pad: 5.0,
    chevron: 12.0,
    font: 12.0,
};

/// The panel's, which stays armed while its tab is behind another: whoever
/// draws it says when its row is gone, with [`forget_merge`]. Named after its method, dimmed but still pressable where the
/// pull request is not ready, since the verdict beside it is the answer.
/// `on_merge` hears the confirmed method, for [`crate::act`].
pub fn merge_button(
    app: &App,
    key: &str,
    pr: &PullRequest,
    acting: Option<PrActing>,
    on_merge: impl Fn(&mut App, MergeMethod, &mut Tx) + 'static,
) -> El {
    let method = picked(app, key, pr.squash_on_merge);
    let split = Split {
        app,
        key,
        form: PANEL,
        method,
        disabled: acting.is_some(),
        quiet: false,
    };
    if confirming(app, key) {
        let label = format!("Confirm {}", method.label().to_lowercase());
        return panel_wrapper(key).children(split.confirm(label, Rc::new(on_merge)));
    }
    // GitHub's verdict, not the words beside it: a check it does not require
    // still running leaves the merge open.
    let ready = merge_verdict(pr) == MergeVerdict::Ready;
    let merging = acting.is_some_and(|a| a.is(pr.number, PrAction::Merge(method)));
    let label = match merging {
        true => PrAction::Merge(method).busy_label(),
        false => method.label(),
    };
    let help = (!ready).then_some("This pull request is not ready to merge");
    let pair = split.pair(label, merging, help);
    // About the pull request, not a write in flight, so the two never fade it twice.
    let dimmed = !ready && acting.is_none();
    panel_wrapper(key).child(if dimmed { pair.opacity(0.6) } else { pair })
}

/// The row's. A `kept` one finds its merge again by `key` after leaving the
/// screen, as a merge card must; any other starts clean. `named` spells the method out where there is room. `on_merge` starts
/// the merge, whose end the caller reports with [`merge_done`].
pub fn merge_control(
    app: &App,
    key: &str,
    squash_on_merge: Option<bool>,
    kept: bool,
    named: bool,
    on_merge: impl Fn(&mut App, MergeMethod, &mut Tx) + 'static,
) -> El {
    let look = app.look();
    let method = picked(app, key, squash_on_merge);
    let run = app.part::<Prs>().and_then(|prs| prs.controls.runs.get(key));
    let merging = matches!(run, Some(Run::Merging));
    let split = Split {
        app,
        key,
        form: ROW,
        method,
        disabled: merging,
        quiet: kept && !named,
    };
    let failed = match run {
        Some(Run::Failed(error)) => Some(
            text("Failed")
                .key(format!("{key}/failed"))
                .font(TextStyle::new(12.0, 400.0))
                .color(look.c.destructive)
                .help(error.clone()),
        ),
        _ => None,
    };
    let control = wrapper(key, 4.0, kept).children(failed);
    if confirming(app, key) {
        let label = match named {
            true => format!("Confirm {}", method.label().to_lowercase()),
            false => "Confirm".into(),
        };
        let started = key.to_string();
        let start = move |app: &mut App, method, tx: &mut Tx| {
            let held = controls(app);
            held.gone.remove(&started);
            held.runs.insert(started.clone(), Run::Merging);
            on_merge(app, method, tx);
        };
        return control.children(split.confirm(label, Rc::new(start)));
    }
    let label = match (merging, named) {
        (true, _) => "Merging…",
        (_, true) => method.label(),
        _ => "Merge",
    };
    control.child(split.pair(label, false, (!named).then(|| method.label())))
}

/// How the merge [`merge_control`] started went. An error is kept beside the
/// button until the next try, and dropped where the button has gone.
pub fn merge_done(app: &mut App, key: &str, result: Result<(), String>) {
    let held = controls(app);
    let gone = held.gone.remove(key);
    match result {
        Err(error) if !gone => drop(held.runs.insert(key.into(), Run::Failed(error))),
        _ => drop(held.runs.remove(key)),
    }
}

fn picked(app: &App, key: &str, squash_on_merge: Option<bool>) -> MergeMethod {
    let pick = app.part::<Prs>().and_then(|prs| prs.controls.picks.get(key));
    pick.copied().unwrap_or_else(|| default_merge_method(squash_on_merge))
}

fn confirming(app: &App, key: &str) -> bool {
    app.part::<Prs>()
        .is_some_and(|prs| prs.controls.confirming.contains(key))
}

/// Takes the clicks that miss, so working the button never opens the row it is
/// in, and forgets an unconfirmed merge when the button leaves the screen.
fn wrapper(key: &str, gap: f32, kept: bool) -> El {
    let name = key.to_string();
    row()
        .key(key)
        .items_center()
        .gap(gap)
        .on_background_press(|_: &mut App, _: &mut Tx| {})
        .on_unmount(move |app: &mut App, _: &mut Tx| left(app, &name, kept))
}

fn panel_wrapper(key: &str) -> El {
    let name = key.to_string();
    row()
        .key(key)
        .items_center()
        .gap(6.0)
        .on_background_press(|_: &mut App, _: &mut Tx| {})
        .on_unmount(move |app: &mut App, _: &mut Tx| drop(app.menu.take_if(|m| m.id == name)))
}

/// Drops what a [`merge_button`] was armed with and the method picked on it.
pub fn forget_merge(app: &mut App, key: &str) {
    left(app, key, true);
}

fn left(app: &mut App, key: &str, kept: bool) {
    let held = controls(app);
    held.picks.remove(key);
    held.confirming.remove(key);
    if !kept && matches!(held.runs.remove(key), Some(Run::Merging)) {
        held.gone.insert(key.into());
    }
    app.menu.take_if(|m| m.id == key);
}

/// What the method menu hangs from.
fn anchor(key: &str) -> String {
    format!("{key}/method")
}

/// Opens the method menu of the button named `key`, `method` ticked.
pub fn open_methods(app: &mut App, key: &str, method: MergeMethod) {
    controls(app).open = Some((key.into(), method));
    app.open_menu(key, At::Key(anchor(key), Side::Bottom));
}

/// The open method menu. Not from the button, which a chat's virtual list
/// builds after the window has gathered what floats.
pub(crate) fn float_methods(app: &App) {
    let held = app.part::<Prs>().and_then(|prs| prs.controls.open.as_ref());
    let Some((key, picked)) = held else { return };
    let Some(open) = app.menu(key) else { return };
    let item = |method: MergeMethod| {
        let key = key.clone();
        Item::new(method.label())
            .detail(method.detail())
            .checked(method == *picked)
            .on_select(move |app: &mut App, _: &mut Tx| {
                controls(app).picks.insert(key.clone(), method);
            })
            .into()
    };
    let menu = Menu::new(format!("{key}/menu"), open.at.clone(), METHODS.map(item).into());
    app.float(|layer| {
        menu.width(320.0)
            .align_end()
            .build(app.look(), layer, |app: &mut App, _| app.menu = None);
    });
}

struct Split<'a> {
    app: &'a App,
    key: &'a str,
    form: Form,
    method: MergeMethod,
    disabled: bool,
    /// On a card down to one line, whose muted ink Cancel takes.
    quiet: bool,
}

impl Split<'_> {
    fn green(&self, look: &Theme, key: String, pad: f32, corners: [f32; 4]) -> El {
        let e = row()
            .key(key)
            .role("button")
            .h(self.form.height)
            .center()
            .gap(4.0)
            .px(pad)
            .corners(corners)
            .fill(look.c.accent_merge)
            .hover_fill(look.c.accent_merge_hover)
            .cursor(Cursor::Pointer);
        let e = focus_ring(look, e);
        if self.disabled { e.disabled(true) } else { e }
    }

    fn name(&self, look: &Theme, label: &str) -> El {
        let style = TextStyle {
            size: self.form.font,
            line_height: 20.0,
            ..type_::medium(type_::UI)
        };
        text(label).font(style).color(look.c.accent_merge_foreground)
    }

    /// One green rectangle with a seam, not two buttons pushed together: the
    /// shadow and the corners are the pair's.
    fn pair(&self, label: &str, busy: bool, help: Option<&str>) -> El {
        let look = self.app.look();
        let (r, key) = (radius::MD, self.key);
        let ink = look.c.accent_merge_foreground;
        let ask = key.to_string();
        let mut name = self
            .green(look, format!("{key}/merge"), self.form.pad, [r, 0.0, 0.0, r])
            .label(label)
            .press_offset(0.0, 1.0)
            .children(busy.then(|| spinner(16.0, ink)))
            .child(self.name(look, label));
        // A disabled button takes no pointer, so it says nothing on hover either.
        if let Some(help) = help.filter(|_| !self.disabled) {
            name = name.help(help);
        }
        if !self.disabled {
            name = name.on_press(move |app: &mut App, _: &mut Tx| {
                controls(app).confirming.insert(ask.clone());
            });
        }

        let anchor = anchor(key);
        let open = self.app.menu(key).is_some();
        let mut methods = self
            .green(look, anchor.clone(), self.form.chevron_pad, [0.0, r, r, 0.0])
            .label("Merge method")
            .expanded(open)
            .child(icon(&lucide::CHEVRON_DOWN, self.form.chevron).color(ink));
        methods = shadows(methods, look.shadow("--accent-merge-seam"));
        if !self.disabled {
            let (id, method) = (key.to_string(), self.method);
            methods = methods.on_press(move |app: &mut App, _: &mut Tx| open_methods(app, &id, method));
        }
        shadows(row().radius(r), look.shadow("--shadow-button"))
            .child(name)
            .child(methods)
    }

    fn confirm(&self, label: String, on_merge: OnMerge) -> [El; 2] {
        let (look, key, method) = (self.app.look(), self.key, self.method);
        let back = key.to_string();
        let cancel = Button::new(format!("{key}/cancel"))
            .label("Cancel")
            .variant(Variant::Ghost)
            .size(self.form.size);
        let cancel = if self.quiet { cancel.muted() } else { cancel };
        let cancel = cancel
            .build(look)
            .px(self.form.pad)
            .on_press(move |app: &mut App, _: &mut Tx| {
                controls(app).confirming.remove(&back);
            });
        let sent = key.to_string();
        let yes = self
            .green(look, format!("{key}/confirm"), self.form.pad, [radius::MD; 4])
            .label(label.as_str())
            .press_offset(0.0, 1.0)
            .child(self.name(look, &label));
        let yes = shadows(yes, look.shadow("--shadow-button"));
        let yes = match self.disabled {
            true => yes.opacity(0.5),
            false => yes.on_press(move |app: &mut App, tx: &mut Tx| {
                controls(app).confirming.remove(&sent);
                on_merge(app, method, tx);
            }),
        };
        [cancel, yes]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(app: &mut App, key: &str) -> bool {
        matches!(controls(app).runs.get(key), Some(Run::Failed(_)))
    }

    #[test]
    fn only_a_kept_button_keeps_its_merge_after_leaving() {
        let mut app = App::bare();
        for (key, kept) in [("card", true), ("row", false)] {
            controls(&mut app).runs.insert(key.into(), Run::Merging);
            left(&mut app, key, kept);
            merge_done(&mut app, key, Err("no".into()));
            assert_eq!(failed(&mut app, key), kept, "{key}");
        }
        merge_done(&mut app, "row", Err("no".into()));
        assert!(failed(&mut app, "row"));
        left(&mut app, "row", false);
        assert!(!failed(&mut app, "row"));
    }
}
