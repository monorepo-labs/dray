//! One issue: its body, its comments and its files, and the form that files a
//! new one. `port/issues.md` lists what the React app does.
//!
//! | Module | React |
//! |---|---|
//! | `panel` | `IssuePanel.tsx` |
//! | `asset`, `uploads` | `IssueAsset.tsx` |
//! | `comment` | `trackers/CommentBox.tsx` |
//! | `dialog`, `new_issue` | `trackers/NewIssueDialog.tsx`, `lib/newIssue.ts` |
//! | `data`, `marks` | stand-ins for `ui-issues` |

mod asset;
mod comment;
mod data;
mod dialog;
mod marks;
mod new_issue;
mod panel;
#[doc(hidden)]
pub mod scene;
mod uploads;

use ui_base::rune::{El, Tx};
use ui_base::{Action, App, PanelTab, Part, Place, TabFacts, Value};

pub struct IssuePanel;

impl Part for IssuePanel {
    fn id(&self) -> &'static str {
        "issue-panel"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Panel(PanelTab::Issue, session) => Some(panel::session(app, session)),
            Place::Issue(issue) => Some(panel::alone(app, issue)),
            Place::Overlay => {
                dialog::draw(app);
                asset::lightbox(app);
                None
            }
            _ => None,
        }
    }

    fn panel_tab(&self, tab: PanelTab, session: &str, app: &App) -> Option<TabFacts> {
        if tab != PanelTab::Issue {
            return None;
        }
        Some(TabFacts {
            refreshing: Some(panel::reading(app, session)?),
            ..TabFacts::default()
        })
    }

    fn connected(&self, app: &mut App) {
        data::read_trackers(app);
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        // `dray plugin add` and `dray issue connect` land behind the app.
        if name == "plugins_changed" {
            data::trackers_moved(app);
        }
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::ShowIssue { session, issue } => panel::show(app, session, issue, tx),
            Action::NewIssue(Some((tracker, place))) => dialog::open(app, *tracker, place.clone()),
            Action::NewIssue(None) => dialog::drop_form(app),
            Action::RefreshPanel(PanelTab::Issue) => data::refresh(app),
            _ => return false,
        }
        true
    }
}
