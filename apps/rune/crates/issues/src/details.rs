//! Whole issues, for the pane beside the list and a task's Issue tab
//! (`useSessionIssues` and the detail cache of `hooks/useIssues.ts`).

use std::sync::Arc;

use dray_core::issues::{IssueDetail, IssueRef};
use serde_json::json;

use crate::Issues;
use crate::flow::{Flow, Then};
use crate::lists::fresh;
use crate::model::{IssueUnavailable, as_unavailable, read};
use crate::writes::with_picks_detail;

/// Larger than the lists' cap: these are one issue at a time.
const MAX_DETAILS: usize = 24;

/// One opened issue, under the identifier it was asked for by, which a team
/// move can leave different from the one it now has.
pub(crate) struct HeldDetail {
    pub identifier: String,
    pub detail: Arc<IssueDetail>,
    pub at: Option<i64>,
}

/// Where a whole issue is shown. Each reads for itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// The pane beside the issues page.
    Page,
    /// A task's Issue tab.
    Task,
}

type Details = Vec<(String, Arc<IssueDetail>)>;
pub(crate) type DetailRead = Result<Arc<IssueDetail>, IssueUnavailable>;

impl Issues {
    pub(crate) fn detail(&self, identifier: &str) -> Option<&HeldDetail> {
        self.details.iter().find(|h| h.identifier == identifier)
    }

    pub(crate) fn remember_detail(&mut self, identifier: &str, detail: Arc<IssueDetail>, reading: u64, now: i64) {
        if reading != self.generation {
            return;
        }
        let at = Some(now);
        match self.details.iter_mut().find(|h| h.identifier == identifier) {
            Some(held) => (held.detail, held.at) = (detail, at),
            None => self.details.push(HeldDetail {
                identifier: identifier.into(),
                detail,
                at,
            }),
        }
        let over = self.details.len().saturating_sub(MAX_DETAILS);
        self.details.drain(..over);
    }

    fn cached_details(&self, identifiers: &[String]) -> Details {
        let held = identifiers.iter().filter_map(|i| self.detail(i));
        held.map(|h| (h.identifier.clone(), h.detail.clone())).collect()
    }

    /// The issue's body, comments and statuses as last read, if they are held.
    pub fn held_detail(&self, identifier: &str) -> Option<&Arc<IssueDetail>> {
        self.detail(identifier).map(|h| &h.detail)
    }

    fn pane_waiting(&mut self, spot: Spot, run: u64) -> Option<&mut Pane> {
        Some(&mut self.panes[spot as usize]).filter(|p| p.run == run)
    }
}

#[derive(Clone, PartialEq)]
struct PaneDeps {
    names: Vec<String>,
    active: bool,
    refresh: u64,
    connection: u64,
}

/// The issues one place shows whole.
#[derive(Default)]
pub struct Pane {
    refs: Vec<IssueRef>,
    active: bool,
    refresh: u64,
    /// What was read, the names it was read for and the connection it was read under.
    held: (Vec<String>, u64, Details),
    /// Answers still out, and whether any has come.
    out: usize,
    any: bool,
    loading: bool,
    failed: Option<(Vec<String>, IssueUnavailable)>,
    run: u64,
    deps: Option<PaneDeps>,
    shown: Details,
}

impl Pane {
    /// The issues it was given, which draw a row before any body lands.
    pub fn issues(&self) -> &[IssueRef] {
        &self.refs
    }

    /// An issue's body, comments and statuses, once read.
    pub fn detail(&self, identifier: &str) -> Option<&Arc<IssueDetail>> {
        self.shown.iter().find(|(id, _)| id == identifier).map(|(_, d)| d)
    }

    /// A read is out, whatever is held already: each row draws its own body
    /// when it has one, and one without must read as on its way.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Why an issue here couldn't be read. One issue's failure is not the next one's.
    pub fn unavailable(&self) -> Option<&IssueUnavailable> {
        let (names, e) = self.failed.as_ref()?;
        self.refs.iter().map(|r| &r.identifier).eq(names).then_some(e)
    }

    pub(crate) fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    fn names(&self) -> Vec<String> {
        self.refs.iter().map(|r| r.identifier.clone()).collect()
    }
}

/// The tracker's own id, where it has given one. A link made blind holds the
/// identifier in both, which names nothing on its side.
fn stable_id<'a>(id: &'a str, identifier: &str) -> Option<&'a str> {
    (!id.is_empty() && id != identifier).then_some(id)
}

impl Flow<'_> {
    /// One issue whole, from the cache while fresh, else read and kept.
    pub fn read_detail(&mut self, identifier: String, id: &str, done: Then<DetailRead>) {
        if let Some(held) = self.data.detail(&identifier).filter(|h| fresh(h.at, self.now)) {
            let detail = held.detail.clone();
            return done(self, Ok(detail));
        }
        let reading = self.data.generation;
        let args = json!({ "identifier": identifier, "id": stable_id(id, &identifier) });
        self.call("get_issue", args, move |flow, reply| {
            let detail = reply
                .map_err(|e| as_unavailable(&e))
                .and_then(read::<IssueDetail>)
                .map(Arc::new);
            if let Ok(detail) = &detail {
                flow.data
                    .remember_detail(&identifier, detail.clone(), reading, flow.now);
            }
            done(flow, detail);
        });
    }

    /// What `spot` shows, and whether it is on screen.
    pub fn show_pane(&mut self, spot: Spot, refs: Vec<IssueRef>, active: bool) {
        let pane = &mut self.data.panes[spot as usize];
        (pane.refs, pane.active) = (refs, active);
    }

    pub fn refresh_pane(&mut self, spot: Spot) {
        let names = self.data.panes[spot as usize].names();
        self.data.details.retain(|h| !names.contains(&h.identifier));
        self.data.panes[spot as usize].refresh += 1;
        // Every read, not just these: an upload that failed to fetch is kept
        // under the generation too, and Refresh asks for that again.
        self.data.new_generation();
    }

    pub(crate) fn catch_up_pane(&mut self, spot: Spot) {
        let mut pane = std::mem::take(&mut self.data.panes[spot as usize]);
        let connection = self.data.generation;
        let deps = PaneDeps {
            names: pane.names(),
            active: pane.active,
            refresh: pane.refresh,
            connection,
        };
        if pane.deps.as_ref() != Some(&deps) {
            pane.run = self.data.tick();
            if deps.active && !deps.names.is_empty() {
                self.read_pane(spot, &mut pane, &deps.names);
            }
            pane.deps = Some(deps);
        }
        // Read under other names, or before a write settled, and it is not this.
        let names = pane.names();
        let base = if pane.held.0 == names && pane.held.1 == connection {
            pane.held.2.clone()
        } else {
            self.data.cached_details(&names)
        };
        let picks = &self.data.picks;
        pane.shown = base
            .into_iter()
            .map(|(name, d)| {
                let d = with_picks_detail(&d, picks).map_or(d, Arc::new);
                (name, d)
            })
            .collect();
        self.data.panes[spot as usize] = pane;
    }

    fn read_pane(&mut self, spot: Spot, pane: &mut Pane, names: &[String]) {
        let cached = self.data.cached_details(names);
        if !cached.is_empty() {
            pane.failed = None;
        }
        pane.held = (names.to_vec(), self.data.generation, cached);

        // Only the ones nothing fresh is held for.
        let wanted: Vec<String> = names
            .iter()
            .filter(|n| !self.data.detail(n).is_some_and(|h| fresh(h.at, self.now)))
            .cloned()
            .collect();
        pane.loading = !wanted.is_empty();
        (pane.out, pane.any) = (wanted.len(), false);
        let run = pane.run;
        for name in wanted {
            let id = pane.refs.iter().find(|r| r.identifier == name).map(|r| r.id.clone());
            let names = names.to_vec();
            let land = move |flow: &mut Flow, detail: DetailRead| {
                let Some(pane) = flow.data.pane_waiting(spot, run) else {
                    return;
                };
                pane.out -= 1;
                match detail {
                    Ok(_) => pane.any = true,
                    // It costs its own body, not the panel's.
                    Err(e) => pane.failed = Some((names.clone(), e)),
                }
                if pane.out > 0 {
                    return;
                }
                pane.loading = false;
                if pane.any {
                    pane.failed = None;
                }
                let held = (names.clone(), flow.data.generation, flow.data.cached_details(&names));
                flow.data.panes[spot as usize].held = held;
            };
            self.read_detail(name, &id.unwrap_or_default(), Box::new(land));
        }
    }
}
