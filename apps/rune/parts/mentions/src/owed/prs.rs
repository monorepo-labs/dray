//! For `ui-prs` (`usePrMarks`): one repository's open pull
//! requests, read for the `#` menu.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use dray_core::github::{PrMark, PrMarkState};
use ui_base::{App, Reply, Value, json};

use crate::{Held, later, round};

/// How often the list is looked at while it is up, and an open one read again.
const TICK: Duration = Duration::from_millis(14_500);
const POLL: Duration = Duration::from_secs(29);
/// How long an answer is drawn without asking again.
const FRESH: Duration = Duration::from_secs(120);

#[derive(Default)]
pub struct Prs {
    held: HashMap<String, Marks>,
}

#[derive(Default)]
struct Marks {
    prs: Option<Vec<PrMark>>,
    error: Option<String>,
    at: Option<Instant>,
    /// Reads failed since one landed, and when the last did.
    failed: Option<(u32, Instant)>,
    /// The newest read answered: an older one landing late says nothing.
    round: u64,
}

impl Marks {
    /// Whether to ask again: a list with something open in it, or a failure
    /// that may mend, a little longer each time.
    fn due(&self) -> bool {
        let gave_up = matches!(self.error.as_deref(), Some("no_cli" | "no_glab" | "no_remote"));
        match (&self.failed, &self.prs) {
            (Some(_), _) if gave_up => false,
            (Some((count, at)), _) => at.elapsed() >= retry_delay(*count),
            (None, Some(prs)) => !prs.is_empty() && self.at.is_some_and(|at| at.elapsed() >= POLL),
            (None, None) => false,
        }
    }
}

fn retry_delay(failures: u32) -> Duration {
    let wait = 15 * 2u64.saturating_pow(failures.saturating_sub(1));
    Duration::from_secs(wait.min(600))
}

impl Prs {
    /// `slug`'s open pull requests, newest activity first. `None` while the
    /// first answer is on its way.
    pub fn open(&self, slug: &str) -> Option<&[PrMark]> {
        let marks = self.held.get(slug)?;
        marks.prs.as_deref().or(marks.error.is_some().then_some(&[]))
    }

    pub fn error(&self, slug: &str) -> Option<&str> {
        self.held.get(slug)?.error.as_deref()
    }
}

/// Reads `slug` now, and again every so often for as long as `wanted` says so.
pub fn watch(app: &mut App, slug: String, wanted: impl Fn(&mut App) -> bool + Send + 'static) {
    let fresh = |m: &Marks| m.at.is_some_and(|at| at.elapsed() < FRESH);
    if !app.part_mut::<Held>().prs.held.get(&slug).is_some_and(fresh) {
        read(app, slug.clone());
    }
    poll(app, slug, wanted);
}

fn poll(app: &mut App, slug: String, wanted: impl Fn(&mut App) -> bool + Send + 'static) {
    // A snapshot has no clock to come back on.
    if app.handle().is_none() {
        return;
    }
    later(app, TICK, move |app, _| {
        if wanted(app) {
            if app.part_mut::<Held>().prs.held.get(&slug).is_some_and(Marks::due) {
                read(app, slug.clone());
            }
            poll(app, slug, wanted);
        }
    });
}

fn read(app: &mut App, slug: String) {
    let key = match slug.starts_with("gitlab:") {
        true => slug.clone(),
        false => format!("github:{slug}"),
    };
    let args = json!({ "cwd": key, "listing": true });
    let round = round();
    app.call("pr_marks", args, move |app, reply, _| land(app, slug, round, reply));
}

fn land(app: &mut App, slug: String, round: u64, reply: Reply) {
    let marks = app.part_mut::<Held>().prs.held.entry(slug).or_default();
    if round < marks.round {
        return;
    }
    marks.round = round;
    match reply.map(serde_json::from_value::<Vec<PrMark>>) {
        Ok(Ok(mut prs)) => {
            prs.retain(|p| p.state == PrMarkState::Open);
            let updated = |p: &PrMark| p.listing.as_ref().map(|l| l.updated_at.clone());
            prs.sort_by_key(|p| std::cmp::Reverse(updated(p)));
            *marks = Marks {
                prs: Some(prs),
                at: Some(Instant::now()),
                round,
                ..Marks::default()
            };
            return;
        }
        Ok(Err(e)) => marks.error = Some(e.to_string()),
        Err(e) => {
            let kind = e.get("kind").and_then(Value::as_str).unwrap_or("other");
            marks.error = Some(kind.into());
        }
    }
    let count = marks.failed.map_or(0, |(count, _)| count);
    marks.failed = Some((count + 1, Instant::now()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(number: u64, title: &str, branch: &str) -> PrMark {
        let mark = crate::fixture::pr(number, title, branch, "OPEN", false);
        serde_json::from_value(mark).unwrap()
    }

    #[test]
    fn asks_again_only_where_an_answer_can_change() {
        let long_ago = Instant::now().checked_sub(Duration::from_secs(60));
        let open = Marks {
            prs: Some(vec![pr(1, "One", "b")]),
            at: long_ago,
            ..Marks::default()
        };
        assert!(open.due());
        let none = Marks {
            prs: Some(vec![]),
            at: long_ago,
            ..Marks::default()
        };
        assert!(!none.due());
        let failed = |kind: &str, count| Marks {
            error: Some(kind.into()),
            failed: long_ago.map(|at| (count, at)),
            ..Marks::default()
        };
        assert!(failed("not_authenticated", 1).due(), "signing in mends it");
        assert!(!failed("not_authenticated", 4).due(), "two minutes by now");
        assert!(!failed("no_cli", 1).due());
        let waits = [1, 2, 3, 9].map(|n| retry_delay(n).as_secs());
        assert_eq!(waits, [15, 30, 60, 600]);
    }
}
