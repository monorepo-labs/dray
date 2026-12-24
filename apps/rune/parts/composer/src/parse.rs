//! The box's reading of a draft: the transcript's own (`lib/highlight.ts`), so a
//! word can't be coloured in one and plain in the other.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use ui_base::App;
use ui_editor::{Kind, Parse, Run};
use ui_issues::Issues;
use ui_text::highlight::{self, Known, highlight_segments, with_issue_titles};

use crate::state::{self, Key};

/// Moves with whatever a tag is read against.
pub type Version = u64;

pub fn version(app: &App, key: &Key) -> Version {
    let mut h = DefaultHasher::new();
    let mut names: Vec<_> = state::commands(app, key).into_iter().collect();
    names.sort_unstable();
    names.hash(&mut h);
    app.store.bots.iter().for_each(|b| b.id.hash(&mut h));
    app.part::<Issues>().map(Issues::version).hash(&mut h);
    h.finish()
}

/// What reads `key`'s draft, and what it was made for.
pub fn parser(app: &App, key: &Key) -> (Version, Parse) {
    let commands = state::commands(app, key);
    let bots: HashSet<String> = app.store.bots.iter().map(|b| b.id.clone()).collect();
    let issues = app.part::<Issues>();
    let trackers: HashSet<String> = issues
        .into_iter()
        .flat_map(|i| i.plugins().all().iter().map(|p| p.id.to_string()))
        .collect();
    let titles: HashMap<String, String> = issues.map(Issues::placed_titles).unwrap_or_default();
    let parse = move |text: &str| {
        let known = Known {
            commands: Some(&commands),
            claims: &[],
            bot: &|id| bots.contains(id),
            tracker: &|id| trackers.contains(id),
        };
        let runs = with_issue_titles(highlight_segments(text, &known), |id| titles.get(id).cloned());
        runs.into_iter().map(run).collect()
    };
    (version(app, key), Rc::new(parse))
}

fn run(segment: highlight::Segment) -> Run {
    let kind = match segment.kind {
        highlight::Kind::Command => Kind::Command,
        highlight::Kind::Mention => Kind::Mention,
        highlight::Kind::Issue => Kind::Issue,
        highlight::Kind::Session => Kind::Session,
        highlight::Kind::Bot => Kind::Bot,
        _ => Kind::Text,
    };
    let run = Run::new(kind, segment.text);
    match segment.inner.filter(|_| kind != Kind::Text) {
        Some(inner) => run.inner(inner),
        None => run,
    }
}
