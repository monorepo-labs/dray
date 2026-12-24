//! A task's pull request in the panel: checks, reviews, merge
//! (`components/PrPanel.tsx`). The pull requests page draws the same rows over
//! its start box, with a description and a box to pick each comment.

mod comments;
mod marks;
mod missing;
mod request;
mod state;

use dray_core::store::{SessionIndexItem, SessionStatus};
use dray_proto::is_scratch_path;
use rune::{El, ScrollSpec, Tx, col, el, text};
use serde_json::Value;
use ui_base::theme::{SCROLL_BAR, Theme};
use ui_base::{Action, App, Page, PanelTab, Part, Place, PullBody, TabFacts, type_};
use ui_prs::{PanelRead, Picked, PrUnavailable, one_line, session_branch};

use state::{Branch, Panel, Seat, SeatState};

pub struct PrPanel;

impl Part for PrPanel {
    fn id(&self) -> &'static str {
        "pr-panel"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Panel(PanelTab::Pull, id) => Some(beside_chat(app, id)),
            Place::PullBody(pull) => Some(on_page(app, pull)),
            Place::Overlay => Some(follow(app)),
            _ => None,
        }
    }

    fn panel_tab(&self, tab: PanelTab, session: &str, app: &App) -> Option<TabFacts> {
        (tab == PanelTab::Pull).then(|| tab_facts(app, session)).flatten()
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let ours = *action == Action::RefreshPanel(PanelTab::Pull);
        if ours {
            state::refresh(app);
        }
        ours
    }

    fn pulls_read(&self, app: &mut App, _: &mut Tx) {
        state::settle_all(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "session_status" => state::look_turn(app),
            // Claude Code says mid-turn that git moved.
            "agent_event" if payload["payload"]["type"] == "repo_changed" => {
                let selected = selected(app).is_some_and(|i| payload["sessionId"] == i.session_id.as_str());
                if selected {
                    state::repo_moved(app, payload["payload"]["pullRequest"] == true);
                }
            }
            _ => {}
        }
    }
}

/// The task on screen, where a page without one is not up.
fn selected(app: &App) -> Option<&SessionIndexItem> {
    let on_one = !matches!(app.nav.page, Page::NewTask | Page::NewBot);
    let id = app.nav.session.as_deref().filter(|_| on_one)?;
    app.store.session(id)
}

/// The folder a task works in. `None` for one that works in no repo: a bot's
/// chat, or a task with no project.
fn repo_work(app: &App, item: &SessionIndexItem) -> Option<String> {
    let none = app.store.bot_at(&item.cwd).is_some() || is_scratch_path(&item.cwd);
    (!none).then(|| item.cwd.clone())
}

/// The branch a task's pull requests are on.
fn branch_of(app: &App, item: &SessionIndexItem) -> Option<Branch> {
    let cwd = repo_work(app, item)?;
    let head = app.part::<Panel>().and_then(|r| r.head(&cwd));
    let branch = session_branch(item, head)?;
    Some((cwd, branch))
}

/// Draws nothing, and is always there: it points the panel at the selected
/// task's branch, tab open or not, since the tab row reads the same answer.
fn follow(app: &App) -> El {
    let item = selected(app);
    let on = item.and_then(|i| branch_of(app, i));
    let page = app.nav.page;
    let task = item.map(|i| i.session_id.clone()).unwrap_or_default();
    let busy = item.is_some_and(|i| app.store.status_of(&i.session_id) == SessionStatus::InProgress);
    let keyed = |what: String| el().key(what).size(0.0, 0.0);
    keyed("pr-follow".into())
        .child(keyed(format!("page/{page:?}")).on_mount(move |app: &mut App, _: &mut Tx| state::turned_to(app, page)))
        .child(keyed(format!("task/{task}")).on_mount(|app: &mut App, _: &mut Tx| state::look_head(app)))
        // A turn can also end while the link is down, where the session list
        // read after says so and no event does.
        .child(keyed(format!("turn/{task}/{busy}")).on_mount(|app: &mut App, _: &mut Tx| state::look_turn(app)))
        .child(
            keyed(format!("on/{on:?}"))
                .on_mount(move |app: &mut App, _: &mut Tx| state::aim(app, Seat::Task, on.clone())),
        )
}

fn beside_chat(app: &App, id: &str) -> El {
    let on = app.store.session(id).and_then(|i| branch_of(app, i));
    seated(app, Seat::Task, on, None)
}

/// Whether the tab is there at all, and what its row says of it.
fn tab_facts(app: &App, session: &str) -> Option<TabFacts> {
    if session.is_empty() {
        let reading = ui_prs::prs(app, Seat::Page.view()).loading || ui_prs::picked_detail(app).loading;
        return (app.nav.page == Page::Pulls).then_some(TabFacts {
            refreshing: Some(reading),
            ..TabFacts::default()
        });
    }
    let item = selected(app).filter(|i| i.session_id == session)?;
    let on = branch_of(app, item)?;
    let read = ui_prs::prs(app, Seat::Task.view());
    // The sidebar's mark stands in while the first read is out, or the panel
    // would open on Changes and jump.
    let marked = || ui_prs::pr_for(app, &item.project_path, Some(&on.1)).is_some();
    let there = ui_prs::pr_tab_visible(read.prs, read.error) || (read.loading && marked());
    there.then(|| TabFacts {
        count: ui_prs::pr_badge_count(read.prs),
        leads: read.prs.iter().any(|pr| pr.state == "OPEN"),
        refreshing: Some(read.loading),
    })
}

fn on_page(app: &App, pull: &PullBody) -> El {
    let on = (pull.cwd.to_string(), pull.branch.to_string());
    // Until the seat turns to this pull it holds the last one's branch, where the
    // same number may be another repository's.
    let turned = app
        .part::<Panel>()
        .is_some_and(|p| p.seat(Seat::Page).on.as_ref() == Some(&on));
    let held = if turned {
        ui_prs::prs(app, Seat::Page.view()).prs
    } else {
        &[]
    };
    // Asked from the list's row, ahead of the pull request's own read. Described
    // again when it moves, and at no cost when it has not.
    let read = held.iter().find(|pr| pr.number == pull.number);
    let picked = Picked {
        cwd: pull.cwd.into(),
        number: pull.number,
        url: pull.url.into(),
        updated_at: read.map_or(pull.updated_at, |pr| &pr.updated_at).into(),
    };
    let describe = el()
        .key(format!("describe/{}/{}", picked.url, picked.updated_at))
        .on_mount(move |app: &mut App, _: &mut Tx| ui_prs::pick_detail(app, Some(picked.clone())));
    let name = format!("{}#{}", pull.cwd, pull.number);
    let (aimed, left) = (on.clone(), name.clone());
    col()
        .key(format!("pull/{name}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(seated(app, Seat::Page, Some(on), Some(pull)))
        .child(describe)
        .on_mount(move |app: &mut App, _: &mut Tx| state::open_pull(app, &name, aimed.clone()))
        .on_unmount(move |app: &mut App, _: &mut Tx| state::close_pull(app, &left))
}

/// The panel in its seat, polling its branch while it is on screen. The page
/// draws one `pull` of the branch's.
fn seated(app: &App, seat: Seat, on: Option<Branch>, pull: Option<&PullBody>) -> El {
    // The window keeps a shut panel, and its other tabs, mounted and hidden.
    let shown = seat == Seat::Page || app.nav.panel == Some(PanelTab::Pull);
    let (cwd, branch) = on.clone().unwrap_or_default();
    let fresh = SeatState::default();
    let held = app.part::<Panel>().map(|p| p.seat(seat)).filter(|s| s.on == on);
    let pane = Pane {
        app,
        look: app.look(),
        seat,
        read: held.map_or(PanelRead::default(), |_| ui_prs::prs(app, seat.view())),
        state: held.unwrap_or(&fresh),
        pull,
    };
    col()
        .key(format!("pr/{seat:?}/{cwd}/{branch}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(pane.draw(on.as_ref()))
        .children(shown.then(|| {
            el().key("seen")
                .size(0.0, 0.0)
                .on_mount(move |app: &mut App, _: &mut Tx| state::seen(app, seat, true))
                .on_unmount(move |app: &mut App, _: &mut Tx| state::seen(app, seat, false))
        }))
}

/// One drawing of the panel: where it sits, and what it has read.
struct Pane<'a> {
    app: &'a App,
    look: &'a Theme,
    seat: Seat,
    read: PanelRead<'a>,
    state: &'a SeatState,
    /// The pull requests page's one, and what is ticked on it.
    pull: Option<&'a PullBody<'a>>,
}

impl Pane<'_> {
    fn draw(&self, on: Option<&Branch>) -> El {
        let c = &self.look.c;
        let Some(on) = on else {
            let note = "This session is not on a branch, so it has no pull request.";
            return self.empty(self.muted(note));
        };
        let prs: Vec<_> = self
            .read
            .prs
            .iter()
            .filter(|pr| self.pull.is_none_or(|p| p.number == pr.number))
            .collect();
        if prs.is_empty() {
            return match self.read.error {
                Some(e) if e.cli_missing() => self.missing(e, &on.0),
                Some(e) => self.empty(text(one_line(sentence(e))).color(c.destructive)),
                None if self.read.loading => self.empty(self.muted("Looking for a pull request…")),
                None => self.empty(self.names("No pull request for ", &on.1, ".")),
            };
        }
        let error = self.read.error.map(|e| {
            let line = text(one_line(sentence(e))).font(type_::UI).color(c.destructive);
            el().px(12.0).py(8.0).child(line.wrap().shrink())
        });
        let rows = prs
            .iter()
            .enumerate()
            .map(|(i, pr)| self.request(pr, prs.len() > 1, i + 1 == prs.len()));
        let seat = self.seat;
        let rows = col()
            .key("rows")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pr(if self.state.overflows { SCROLL_BAR } else { 0.0 })
            .scroll(ScrollSpec::default())
            .on_scroll_offset_state(move |app: &mut App, at, tx| state::scrolled(app, seat, at, tx))
            .child(col().w_full().pt(2.0).children(error).children(rows));
        self.look.scroll_bar().fill_viewport(rows)
    }

    /// One quiet sentence in the middle.
    fn empty(&self, note: El) -> El {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .padding(24.0)
            .child(quiet(note, 288.0))
    }

    /// A sentence with a `<code>` name in it, in the ink.
    fn names(&self, before: &str, name: &str, after: &str) -> El {
        let span = rune::Span {
            mono: true,
            color: Some(self.look.c.foreground),
            ..rune::Span::new(before.len(), before.len() + name.len())
        };
        rune::rich(format!("{before}{name}{after}"), vec![span]).color(self.look.c.muted_foreground)
    }

    fn muted(&self, note: impl Into<String>) -> El {
        text(note.into()).color(self.look.c.muted_foreground)
    }

    /// Whether this is the pull requests page, which draws the description,
    /// the whole title and a box on each comment.
    fn page(&self) -> bool {
        self.pull.is_some()
    }

    fn key(&self, url: &str, what: &str) -> String {
        format!("pr/{:?}/{url}/{what}", self.seat)
    }
}

/// What to say when we could not ask, in the words of what the reader would do about it.
fn sentence(error: &PrUnavailable) -> &str {
    match error {
        PrUnavailable::NoCli => "GitHub CLI (gh) is not installed.",
        PrUnavailable::NotAuthenticated => {
            "GitHub CLI is not logged in. Run `gh auth login` to see pull requests here."
        }
        PrUnavailable::NoRemote => "This directory has no GitHub or GitLab remote.",
        PrUnavailable::NoGlab => "GitLab CLI (glab) is not installed.",
        PrUnavailable::GlabNotAuthenticated(_) => {
            "GitLab CLI is not logged in. Run `glab auth login` to see merge requests here."
        }
        PrUnavailable::Other(detail) => detail,
    }
}

/// A sentence centred over a column of its own.
fn quiet(note: El, width: f32) -> El {
    note.font(type_::UI).align(rune::Align::Center).wrap().max_w(width)
}
