//! The issues page, its details pane, and starting a task from an issue
//! (`IssuesView.tsx`, `IssueStart.tsx`, `issueStart.ts`).
//!
//! The page answers `Place::Page(Page::Issues)`, and what the panel beside it
//! holds `Place::Detail` of the same page. Reads and writes are `ui-issues`'.

mod glyphs;
mod header;
mod issue_start;
mod page;
mod pane;
mod row;
mod start;
mod start_ui;
#[cfg(test)]
mod tests;

use dray_core::issues::{IssueRef, IssueTracker};
use rune::{El, KeyEvent, Tx};
use ui_base::store::Read;
use ui_base::{Action, App, Page, PanelTab, Part, Place, Shortcut, TabFacts, Value, dray_core, pressed};
use ui_issues::{Spot, data};

use crate::page::State;
use crate::start::Start;

pub struct Issues;

impl Part for Issues {
    fn id(&self) -> &'static str {
        "issues"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<Start>();
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Page(Page::Issues) => Some(page::page(app)),
            Place::Detail(Page::Issues) => pane::pane(app),
            _ => None,
        }
    }

    fn panel_tab(&self, tab: PanelTab, session: &str, app: &App) -> Option<TabFacts> {
        let ours = tab == PanelTab::Issue && session.is_empty() && data(app).picked().is_some();
        ours.then(|| TabFacts {
            refreshing: Some(data(app).pane(Spot::Page).loading()),
            ..TabFacts::default()
        })
    }

    fn connected(&self, app: &mut App) {
        start::reconnected(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "clone_progress" => start::clone_progress(app, payload),
            "servers_changed" => start::models_moved(app),
            _ => {}
        }
    }

    fn landed(&self, read: &Read, app: &mut App, _: &mut Tx) {
        if *read == Read::Projects {
            start::models_moved(app);
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        if app.nav.page != Page::Issues {
            return false;
        }
        let is = |s| pressed(app, s, key, tx);
        if is(Shortcut::IssuesSearch) {
            page::focus_search(app, tx);
        } else if is(Shortcut::PanelToggle) {
            let next = match data(app).picked() {
                Some(_) => None,
                None => page::state(app).cursor.clone(),
            };
            page::pick(app, next, tx);
        } else if is(Shortcut::PanelRefresh) {
            match data(app).picked() {
                Some(_) => ui_issues::refresh_pane(app, Spot::Page),
                None => ui_issues::refresh_page(app),
            }
        } else {
            return page::step(app, key, tx);
        }
        true
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        let here = app.nav.page == Page::Issues;
        match action {
            Action::OpenIssue(issue) => open(app, issue, tx),
            Action::IssueFiled(issue) => {
                ui_issues::set_issue_tracker(app, issue.tracker);
                page::unfold(app);
                page::pick(app, Some(issue.to_ref()), tx);
            }
            Action::RefreshPanel(PanelTab::Issue) if here => ui_issues::refresh_pane(app, Spot::Page),
            Action::PickStartModel(pick) if here => start::pick_model(app, pick.clone()),
            Action::PickStartMachine(path) if here => start::pick_place(app, path.clone()),
            // The panel is shut by whoever keeps it; the page lets go of the issue.
            Action::Panel(None) if here => {
                ui_issues::pick_issue(app, None);
                start::shut(app);
                return false;
            }
            _ => return false,
        }
        true
    }
}

/// An issue tag clicked anywhere: the page moves to the issue's own tracker and opens it.
fn open(app: &mut App, issue: &IssueRef, tx: &mut Tx) {
    // A pull request tagged from the `#` menu is no issue to open here.
    if is_pull(&issue.url) {
        return app.act(Action::OpenUrl(issue.url.clone()), tx);
    }
    let tracker = IssueTracker::of(&issue.identifier);
    let now = ui_issues::issue_tracker(&app.prefs, data(app).plugins());
    if let Some(repo) = issue_start::issue_repo(issue.tracker, &issue.identifier)
        && now != IssueTracker::Github
    {
        ui_issues::set_issue_repo(app, Some(repo));
        ui_issues::set_issue_tracker(app, IssueTracker::Github);
    } else if data(app).plugins().get(tracker).is_some() {
        ui_issues::set_issue_tracker(app, tracker);
    }
    if ui_issues::issue_tracker(&app.prefs, data(app).plugins()) != now {
        page::unfold(app);
    }
    app.nav.page = Page::Issues;
    page::pick(app, Some(issue.clone()), tx);
}

/// A pull request on GitHub, or a merge request on GitLab (`prRepoSlug`).
fn is_pull(url: &str) -> bool {
    let bare = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let number = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
    bare.is_some_and(|bare| {
        let parts: Vec<_> = bare.split('/').collect();
        let merge = bare.split_once("/-/merge_requests/");
        merge.is_some_and(|(_, n)| number(n)) || matches!(parts[..], [_, _, _, "pull", n, ..] if number(n))
    })
}
