//! Issue commands a server may be too old for (`lib/issueServer.ts`).

use dray_core::issues::IssueTracker;
use serde_json::{Value, json};
use ui_base::{Reply, error_text};

use crate::flow::{Flow, Then};
use crate::model::{IntegrationsView, IssueUnavailable, as_unavailable, read, tracker_id};

/// Right after an update the last version's server runs on until no agent is
/// working, and has none of the commands trackers came with.
pub const FINISHING_UPDATE: &str = "Dray is still finishing its update. Try again once no agent is working.";

pub(crate) fn lacks(e: &Value) -> bool {
    error_text(e).starts_with("unknown command")
}

impl Flow<'_> {
    /// A call for an issue command a server from before tracker plugins lacks.
    pub fn call_issues(
        &mut self,
        cmd: &'static str,
        args: Value,
        land: impl FnOnce(&mut Flow, Reply) + Send + 'static,
    ) {
        self.call(cmd, args, move |flow, reply| {
            let named = reply.map_err(|e| if lacks(&e) { FINISHING_UPDATE.into() } else { e });
            land(flow, named);
        });
    }

    /// Puts a signed-in tracker on the Issues page. An older server keeps no
    /// such list and shows GitHub by itself, so there what was `held` is right.
    pub fn put_on_issues(
        &mut self,
        tracker: IssueTracker,
        held: IntegrationsView,
        done: Then<Result<IntegrationsView, IssueUnavailable>>,
    ) {
        let args = json!({ "tracker": tracker_id(tracker), "on": true });
        self.call("set_issue_tracker", args, move |flow, reply| {
            let next = match reply {
                Err(e) if lacks(&e) => Ok(held),
                reply => reply.map_err(|e| as_unavailable(&e)).and_then(read),
            };
            done(flow, next);
        });
    }
}
