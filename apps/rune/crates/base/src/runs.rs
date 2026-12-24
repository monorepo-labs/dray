use std::collections::HashMap;

use ui_turns::Run;

/// A run opened as a tab of its session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunTab {
    pub id: String,
    /// Kept from the open: a transcript let go of and read again has no run to
    /// name the tab by for a moment.
    pub title: String,
}

/// Which subagents and background tasks the reader has open. Here and not in a
/// part, since the chat and the panel open one, `runs` draws it and the
/// titlebar lists its tab.
#[derive(Default)]
pub struct OpenRuns {
    /// The one expanded in the panel, by its spawning call. One for the whole app.
    pub expanded: Option<String>,
    tabs: HashMap<String, Vec<RunTab>>,
    lit: HashMap<String, String>,
}

impl OpenRuns {
    /// A session's run tabs, in the order they were opened.
    pub fn tabs(&self, session: &str) -> &[RunTab] {
        self.tabs.get(session).map_or(&[], Vec::as_slice)
    }

    /// The tab on screen while the session's view is `View::Run`. `None` once it
    /// is closed, which leaves the session on its chat.
    pub fn lit(&self, session: &str) -> Option<&RunTab> {
        let id = self.lit.get(session)?;
        self.tabs(session).iter().find(|t| t.id == *id)
    }

    /// Puts `run` in the session's row, where it is not already, and lights it.
    pub fn open(&mut self, session: &str, run: &Run) {
        let tabs = self.tabs.entry(session.into()).or_default();
        if !tabs.iter().any(|t| t.id == run.id) {
            let title = run.description.as_ref().or(run.label.as_ref());
            tabs.push(RunTab {
                id: run.id.clone(),
                title: title.map_or("Subagent", String::as_str).into(),
            });
        }
        self.light(session, &run.id);
    }

    /// Lights a tab already in the row.
    pub fn light(&mut self, session: &str, run: &str) {
        self.lit.insert(session.into(), run.into());
    }

    /// Takes a tab out of the row. Callers go through [`App::close_run`](crate::App::close_run).
    pub(crate) fn close(&mut self, session: &str, run: &str) {
        if let Some(tabs) = self.tabs.get_mut(session) {
            tabs.retain(|t| t.id != run);
        }
    }

    /// Drops a deleted session's tabs.
    pub fn forget(&mut self, session: &str) {
        self.tabs.remove(session);
        self.lit.remove(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;
    use std::sync::Arc;
    use ui_store::fixture::event_json;
    use ui_turns::Transcript;

    fn runs() -> Transcript {
        let started = |call: &str, seq, description: Option<&str>| {
            let mut e = event_json(
                "s",
                call,
                seq,
                json!({ "type": "subagent_started", "agentId": call, "label": "Explore", "description": description, "prompt": null }),
            );
            e["subagent"] = json!({ "id": call, "label": "Explore" });
            Arc::new(serde_json::from_value(e).expect("an event"))
        };
        let log = [started("a", 0, Some("Find it")), started("b", 1, None)];
        Transcript::build(&log, true, &HashSet::new())
    }

    #[test]
    fn a_run_opened_twice_is_one_tab_and_lights() {
        let (t, mut open) = (runs(), OpenRuns::default());
        for id in ["a", "b", "a"] {
            open.open("s", t.run(id).unwrap());
        }
        let titles: Vec<_> = open.tabs("s").iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Find it", "Explore"]);
        assert_eq!(open.lit("s").unwrap().id, "a");
        assert!(open.lit("other").is_none());
    }

    #[test]
    fn closing_the_lit_tab_lights_none() {
        let (t, mut open) = (runs(), OpenRuns::default());
        open.open("s", t.run("a").unwrap());
        open.open("s", t.run("b").unwrap());
        open.close("s", "b");
        assert!(open.lit("s").is_none());
        open.light("s", "a");
        assert_eq!(open.lit("s").unwrap().id, "a");
        open.forget("s");
        assert!(open.lit("s").is_none() && open.tabs("s").is_empty());
    }
}
