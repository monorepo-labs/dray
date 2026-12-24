//! The connected trackers, and the writes that change them
//! (`hooks/useIntegrations.ts`).

use std::collections::BTreeMap;

use dray_core::issues::IssueTracker;
use serde_json::{Value, json};
use ui_base::{Action, error_text};

use crate::flow::{Flow, Then};
use crate::issue::tracker_of;
use crate::model::{IntegrationsView, IssueUnavailable, read, tracker_id};
use crate::server::FINISHING_UPDATE;
use crate::tracker::{Connected, OnIssues, carry_github, connected_trackers, gitlab, trackers_on_issues};

/// glab takes up to ten seconds to read a host out of reach, and the server
/// answers without it rather than hold the others.
const GITLAB_AGAIN: u64 = 5_000;
const GITLAB_RECHECK: u64 = 3_000;
const GITLAB_TRIES: u32 = 4;

/// Why a change was refused, or `None` where it went through.
pub type Refused = Option<String>;

/// The issue trackers on this server.
#[derive(Default)]
pub struct Trackers {
    view: Option<IntegrationsView>,
    failed: Option<String>,
    busy: bool,
    /// Moved by every write that lands, so a read asked before one can't put
    /// back what it changed.
    writes: u64,
    /// The newest read asked and the newest drawn, so of two out at once the
    /// older landing last changes nothing.
    reads: u64,
    drawn: u64,
    /// Moves with every answer drawn, which starts GitLab's wait over.
    drawn_at: u64,
}

impl Trackers {
    /// The server's answer. `None` until the first lands.
    pub fn view(&self) -> Option<&IntegrationsView> {
        self.view.as_ref()
    }

    /// Why nothing could be read at all, until something is.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// A change is on its way.
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// What the composer's `#` menu can read.
    pub fn connected(&self) -> Connected {
        connected_trackers(self.view())
    }

    /// What the Issues page lists.
    pub fn on_issues(&self) -> Vec<OnIssues> {
        trackers_on_issues(self.view())
    }
}

fn said(e: IssueUnavailable) -> String {
    match e {
        IssueUnavailable::Offline(said) | IssueUnavailable::Other(said) => said,
        IssueUnavailable::NotConnected => "not_connected".into(),
        IssueUnavailable::Unauthorized => "unauthorized".into(),
    }
}

type ViewRead = Result<IntegrationsView, String>;

impl Flow<'_> {
    fn get_integrations(&mut self, done: Then<ViewRead>) {
        self.call("get_integrations", json!({}), move |flow, reply| {
            done(flow, view_of(reply));
        });
    }

    /// Draws an answer, and says so to parts that hold something by it. The
    /// plugins go in with it, so whatever it draws can already ask one its name.
    pub(crate) fn set_view(&mut self, view: IntegrationsView) {
        self.data.plugins.0 = Some(view.plugins.clone());
        let reading = view.gitlab_reading;
        let mine = self.data.tick();
        let trackers = &mut self.data.trackers;
        (trackers.view, trackers.failed, trackers.drawn_at) = (Some(view), None, mine);
        self.tell(|app, tx| app.act(Action::TrackersRead, tx));
        if reading {
            self.wait(GITLAB_AGAIN, move |flow| {
                if flow.data.trackers.drawn_at == mine {
                    flow.read_trackers();
                }
            });
        }
    }

    /// Reads what is connected.
    pub fn read_trackers(&mut self) {
        self.read_trackers_then(Box::new(|_, ()| {}));
    }

    fn read_trackers_then(&mut self, done: Then<()>) {
        let at = self.data.trackers.writes;
        self.data.trackers.reads += 1;
        let mine = self.data.trackers.reads;
        let draw = move |flow: &mut Flow, view: ViewRead| {
            let trackers = &mut flow.data.trackers;
            match view {
                Ok(_) if trackers.writes != at || mine < trackers.drawn => {}
                Ok(view) => {
                    trackers.drawn = mine;
                    flow.set_view(view);
                }
                Err(e) => {
                    log::warn!("integrations: {e}");
                    if mine > trackers.drawn {
                        trackers.failed = Some(e);
                    }
                }
            }
            done(flow, ());
        };
        self.get_integrations(Box::new(move |flow, view| match view {
            // Before it is drawn, or a reader of GitHub issues met the first screen.
            Ok(view) if carry_github(flow.prefs, &view) => {
                let args = json!({ "tracker": "github", "on": true });
                flow.call("set_issue_tracker", args, move |flow, reply| {
                    let next = view_of(reply).unwrap_or(view);
                    draw(flow, Ok(next));
                });
            }
            view => draw(flow, view),
        }));
    }

    /// A tracker plugin came or went behind the app.
    pub fn trackers_moved(&mut self, done: Then<()>) {
        self.data.forget();
        self.read_trackers_then(done);
    }

    /// Asks again whether a tracker's CLI is there and signed in, after the
    /// reader has done something about it. Signed in, it goes on Issues.
    ///
    /// Two caches stand in the way: the server's own of the CLI, and every
    /// answer here, all taken while signed out.
    pub fn recheck(&mut self, tracker: IssueTracker, done: Then<Refused>) {
        self.data.trackers.busy = true;
        let done: Then<Refused> = Box::new(move |flow, refused| {
            flow.data.trackers.busy = false;
            done(flow, refused);
        });
        self.call("recheck_gh", json!({}), move |flow, _| {
            flow.recheck_read(tracker, 0, done)
        });
    }

    fn recheck_read(&mut self, tracker: IssueTracker, tries: u32, done: Then<Refused>) {
        self.get_integrations(Box::new(move |flow, view| {
            let view = match view {
                Ok(view) => view,
                Err(e) => return done(flow, Some(e)),
            };
            if tracker == IssueTracker::Gitlab && view.gitlab_reading && tries < GITLAB_TRIES {
                return flow.wait(GITLAB_RECHECK, move |flow| flow.recheck_read(tracker, tries + 1, done));
            }
            let signed_in = match tracker {
                IssueTracker::Gitlab => gitlab(&view).is_some(),
                _ => view.github.is_some(),
            };
            // An older server doesn't say, rather than saying nobody is.
            let unsaid = tracker == IssueTracker::Gitlab && view.gitlab.is_none();
            flow.data.trackers.writes += 1;
            let land = move |flow: &mut Flow, view: Result<IntegrationsView, IssueUnavailable>| {
                match view {
                    Ok(view) => flow.set_view(view),
                    Err(e) => return done(flow, Some(said(e))),
                }
                flow.data.forget();
                let name = flow.data.plugins.name(tracker);
                let refused = match (unsaid, signed_in) {
                    (true, _) => Some(FINISHING_UPDATE.to_string()),
                    (_, false) => Some(format!("Not signed in to {name} yet.")),
                    _ => None,
                };
                done(flow, refused);
            };
            if signed_in {
                flow.put_on_issues(tracker, view, Box::new(land));
            } else {
                land(flow, Ok(view));
            }
        }));
    }

    /// Connects a tracker or lets go of one.
    fn change(&mut self, cmd: &'static str, args: Value, done: Then<Refused>) {
        self.data.trackers.busy = true;
        let asked = self.data.trackers.reads;
        self.call_issues(cmd, args, move |flow, reply| {
            let refused = match view_of(reply) {
                Ok(view) => {
                    flow.data.trackers.writes += 1;
                    flow.set_view(view);
                    flow.data.forget();
                    // Something else moved while this was out, a plugin added
                    // say, and this answer can be from before it.
                    if flow.data.trackers.reads != asked {
                        flow.read_trackers();
                    }
                    None
                }
                Err(e) => Some(e),
            };
            flow.data.trackers.busy = false;
            done(flow, refused);
        });
    }

    /// Signs in to Linear or a plugin with what its fields ask for, checked by
    /// the tracker before any of it is kept.
    pub fn connect(&mut self, id: IssueTracker, fields: BTreeMap<String, String>, done: Then<Refused>) {
        let (cmd, args) = match id {
            IssueTracker::Linear => {
                let key = fields.get("key").map(String::as_str).unwrap_or_default();
                ("connect_linear", json!({ "key": key }))
            }
            id => ("connect_tracker", json!({ "id": tracker_id(id), "fields": fields })),
        };
        let done = Box::new(move |flow: &mut Flow, refused: Refused| {
            if refused.is_none() {
                flow.data.set_refused(id, false);
            }
            done(flow, refused);
        });
        self.change(cmd, args, done);
    }

    /// Puts GitHub or GitLab on Issues or takes it off, signed in either way.
    pub fn set_tracker_on(&mut self, id: IssueTracker, on: bool, done: Then<Refused>) {
        self.change(
            "set_issue_tracker",
            json!({ "tracker": tracker_id(id), "on": on }),
            done,
        );
    }

    /// Takes a tracker off Issues. GitHub and GitLab keep their sign-in, which
    /// the rest of Dray uses; the others' is forgotten. The issue open beside
    /// the page goes with its tracker.
    pub fn disconnect(&mut self, id: IssueTracker, done: Then<Refused>) {
        let done: Then<Refused> = Box::new(move |flow, refused| {
            if refused.is_none() && flow.data.picked().is_some_and(|i| tracker_of(&i.identifier) == id) {
                flow.pick(None);
            }
            done(flow, refused);
        });
        match id {
            IssueTracker::Linear => self.change("disconnect_linear", json!({}), done),
            IssueTracker::Github | IssueTracker::Gitlab => self.set_tracker_on(id, false, done),
            IssueTracker::Plugin(id) => self.change("disconnect_tracker", json!({ "id": id }), done),
        }
    }
}

fn view_of(reply: ui_base::Reply) -> ViewRead {
    let view = reply.map_err(|e| error_text(&e))?;
    read(view).map_err(said)
}
