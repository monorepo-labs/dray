//! `gh` missing or logged out: the command that cures it, and a way to look
//! again. `MissingCli` in `PrPanel.tsx`, whose own copy the `pr-panel` job
//! draws; only GitHub's half is reached from here.

use rune::{El, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, focus_ring};
use ui_base::servers::ServerKind;
use ui_base::{Action, App, Reply, json, radius, type_};

use crate::attach;
use crate::servers;

/// GitHub's own steps for installing `gh`, one set per distribution.
const LINUX_PAGE: &str = "https://github.com/cli/cli/blob/trunk/docs/install_linux.md";
const COPIED: std::time::Duration = std::time::Duration::from_millis(1600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    NoCli,
    LoggedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Linux,
    Windows,
}

/// What the pane remembers while it is up.
#[derive(Default)]
pub struct Cure {
    /// How many copies were made, and whether the last still shows its tick.
    copies: u64,
    pub copied: bool,
    pub checking: bool,
    pub still_missing: bool,
}

impl Cure {
    /// A fresh pane. The count goes on, so an older copy's timer can't clear a
    /// newer one's tick.
    pub fn reset(&mut self) {
        *self = Cure {
            copies: self.copies + 1,
            ..Cure::default()
        };
    }
}

/// A server's OS off its kind. A Boat or Cloud machine is Linux underneath, and
/// so is one that never said.
pub fn os_of(kind: Option<ServerKind>) -> Os {
    match kind {
        Some(ServerKind::Mac) => Os::Mac,
        Some(ServerKind::Windows) => Os::Windows,
        _ => Os::Linux,
    }
}

fn this_os() -> Os {
    if cfg!(target_os = "windows") {
        Os::Windows
    } else if cfg!(target_os = "linux") {
        Os::Linux
    } else {
        Os::Mac
    }
}

/// `cliFixCommand`. `None` where there is no one command: `gh` on Linux, which
/// gets GitHub's page instead.
pub fn fix(missing: Missing, local: bool, os: Os) -> Option<&'static str> {
    match (missing, os) {
        (Missing::LoggedOut, _) => Some("gh auth login"),
        (Missing::NoCli, _) if !local => Some("dray server install"),
        (Missing::NoCli, Os::Windows) => Some("winget install GitHub.cli"),
        (Missing::NoCli, Os::Linux) => None,
        (Missing::NoCli, Os::Mac) => Some("brew install gh"),
    }
}

/// Asks `gh` again. Logging in changes nothing about where it is, so that half
/// only reads the list again.
fn recheck(app: &mut App, missing: Missing) {
    if missing == Missing::LoggedOut {
        return attach::read(app);
    }
    let a = attach::edit(app);
    a.gh.checking = true;
    a.gh.still_missing = false;
    let server = a.server.clone();
    let asked = a.reads;
    servers::ask(app, &server, "recheck_gh", json!({}), move |app, reply, _| {
        rechecked(app, asked, reply);
    });
}

/// Dropped where the pane that asked has gone, which another read is the sign of.
fn rechecked(app: &mut App, asked: u64, reply: Reply) {
    let a = attach::edit(app);
    if a.reads != asked {
        return;
    }
    a.gh.checking = false;
    if reply.is_ok_and(|found| found == true) {
        attach::read(app);
    } else {
        a.gh.still_missing = true;
    }
}

fn copy(app: &mut App, tx: &mut Tx, command: &str) {
    tx.copy(command);
    let cure = &mut attach::edit(app).gh;
    cure.copies += 1;
    cure.copied = true;
    let nth = cure.copies;
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(COPIED);
        handle.update(move |app, _| {
            let cure = &mut attach::edit(app).gh;
            if cure.copies == nth {
                cure.copied = false;
            }
        });
    });
}

/// `text-balance`: the narrowest width that takes no more lines than `max` does.
fn balanced(said: &str, max: f32) -> f32 {
    let tall = |width| rune::text::measure(said, &[], type_::UI, Some(width)).1;
    let lines = tall(max);
    let (mut narrow, mut wide) = (0.0, max);
    while wide - narrow > 1.0 {
        let half = (narrow + wide) / 2.0;
        if tall(half) > lines { narrow = half } else { wide = half }
    }
    wide
}

/// The pane, in place of the search and the list.
pub fn pane(app: &App, a: &attach::Attach, missing: Missing) -> El {
    let look = app.look();
    let c = &look.c;
    let place = servers::place(app, &a.server);
    let local = a.server.is_none();
    let there = if local { "" } else { " Run this there:" };
    let lead = match missing {
        Missing::NoCli => {
            format!("Dray lists your repositories through GitHub's CLI, which is not on {place}.{there}")
        }
        Missing::LoggedOut => format!("GitHub's CLI on {place} is not logged in.{there}"),
    };
    let os = if local {
        this_os()
    } else {
        os_of(servers::remote(app, &a.server).map(|r| r.kind))
    };
    let command = fix(missing, local, os);
    let small = |key: &str, label: &str| Button::new(key).label(label).variant(Variant::Ghost).size(Size::Sm);
    let note = |said: String| {
        let width = balanced(&said, 256.0);
        text(said)
            .font(type_::UI)
            .color(c.muted_foreground)
            .align(rune::Align::Center)
            .selectable(true)
            .max_w(width)
            .wrap()
    };

    let busy = a.gh.checking || a.loading;
    let again = small("attach/gh/recheck", if busy { "Looking…" } else { "Recheck" })
        .disabled(busy)
        .build(look)
        .h(24.0);
    let again = if busy {
        again
    } else {
        again.on_press(move |app: &mut App, _: &mut Tx| recheck(app, missing))
    };
    let mut tools = row().gap(6.0).items_center();
    if command.is_none() {
        let guide = small("attach/gh/guide", "Guide")
            .icon(&lucide::EXTERNAL_LINK)
            .build(look);
        tools = tools.child(
            guide
                .h(24.0)
                .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::OpenUrl(LINUX_PAGE.into()), tx)),
        );
    }
    let still = a.gh.still_missing.then(|| {
        let said = "Still no gh — Dray looks where your login shell looks.";
        note(said.into()).spans([rune::Span::new(9, 11).mono().color(c.foreground)])
    });
    col()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(12.0)
        .padding(24.0)
        .child(note(lead))
        .children(command.map(|command| {
            let tick = if a.gh.copied { &lucide::CHECK } else { &lucide::COPY };
            let button = row()
                .key("attach/gh/copy")
                .role("button")
                .label(format!("Copy {command}"))
                .size(24.0, 24.0)
                .center()
                .radius(radius::SM)
                .hover_fill(look.var("--sidebar-accent"))
                .hover_group_pointer()
                .cursor(rune::Cursor::Pointer)
                .child(icon(tick, 14.0).color(c.muted_foreground).group_color(c.foreground));
            row()
                .gap(4.0)
                .items_center()
                .radius(radius::MD)
                .border(1.0, if look.dark { c.input } else { c.border })
                // `py-1 pl-2 pr-1` and the border.
                .py(5.0)
                .pl(9.0)
                .pr(5.0)
                .child(text(command).font(type_::CODE).color(c.foreground).selectable(true))
                .child(focus_ring(look, button).on_press(move |app: &mut App, tx: &mut Tx| copy(app, tx, command)))
        }))
        .child(tools.child(again))
        .children(still)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_servers_os_off_its_kind_linux_for_sandboxes_and_the_unsaid() {
        assert_eq!(os_of(Some(ServerKind::Mac)), Os::Mac);
        assert_eq!(os_of(Some(ServerKind::Windows)), Os::Windows);
        for kind in [ServerKind::Boat, ServerKind::Cloud, ServerKind::Server] {
            assert_eq!(os_of(Some(kind)), Os::Linux);
        }
        assert_eq!(os_of(None), Os::Linux);
    }

    fn missing() -> App {
        let mut app = crate::testing::app();
        app.answers(&[]);
        app.act(Action::AttachProject(None), &mut Tx::default());
        app
    }

    #[test]
    fn a_recheck_that_finds_nothing_says_so_and_one_that_finds_it_reads_again() {
        let mut app = missing();
        app.answers(&[("recheck_gh", json!(false))]);
        recheck(&mut app, Missing::NoCli);
        assert!(attach::edit(&mut app).gh.still_missing);
        app.answers(&[("recheck_gh", json!(true)), ("github_repos", json!([]))]);
        recheck(&mut app, Missing::NoCli);
        let a = attach::edit(&mut app);
        assert!(!a.gh.still_missing && a.refused.is_none() && a.repos.is_some());
    }

    #[test]
    fn a_recheck_answered_after_reopening_marks_nothing() {
        let mut app = missing();
        let asked = attach::edit(&mut app).reads;
        app.act(Action::AttachProject(None), &mut Tx::default());
        rechecked(&mut app, asked, Ok(json!(false)));
        assert!(!attach::edit(&mut app).gh.still_missing);
    }

    #[test]
    fn names_the_cure_for_a_missing_gh() {
        assert_eq!(fix(Missing::NoCli, true, Os::Mac), Some("brew install gh"));
        assert_eq!(
            fix(Missing::NoCli, true, Os::Windows),
            Some("winget install GitHub.cli")
        );
        assert_eq!(fix(Missing::NoCli, true, Os::Linux), None);
        assert_eq!(fix(Missing::NoCli, false, Os::Linux), Some("dray server install"));
        assert_eq!(fix(Missing::LoggedOut, true, Os::Mac), Some("gh auth login"));
    }
}
