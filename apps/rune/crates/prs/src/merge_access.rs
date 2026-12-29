//! Whether Merge is offered for a task whose own machine is down. That merge
//! runs as another machine's `gh`, so it is offered only where that account can
//! write to the repo and is the one the task's machine used. `mergeAccess.ts`.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::Deserialize;

use crate::paths::{LOCAL, qualify};
use crate::pr::slug_key;

/// How long an answer stands before the merging machine is asked again. One
/// GitHub could not give is asked again sooner, or a blip would hold Merge back.
const ACCESS_FOR: i64 = 2 * 60_000;
const UNKNOWN_FOR: i64 = 60_000;

/// `merge_access`'s answer: who that machine's `gh` is, and whether it can merge.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Answer {
    pub login: Option<String>,
    pub can_merge: Option<bool>,
}

/// A merge another machine would run, for a task whose own is down.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MergeVia {
    /// The task's machine, and what the reader calls it.
    pub server: String,
    pub name: String,
    pub slug: String,
    /// The machine that would merge: [`MergeVia::here`] or the chat's.
    pub via: String,
    pub via_name: String,
}

impl MergeVia {
    /// Through This Mac, as a task row merges.
    pub fn here(server: impl Into<String>, name: impl Into<String>, slug: impl Into<String>) -> MergeVia {
        MergeVia {
            server: server.into(),
            name: name.into(),
            slug: slug.into(),
            via: LOCAL.into(),
            via_name: "this machine".into(),
        }
    }

    fn key(&self) -> (String, String) {
        (self.via.clone(), self.slug.clone())
    }

    /// Where the merging machine is asked from: the repo by name, needing no checkout.
    pub(crate) fn cwd(&self) -> String {
        let key = slug_key(&self.slug);
        match self.via == LOCAL {
            true => key,
            false => qualify(&format!("/{key}"), &self.via),
        }
    }
}

#[derive(Default)]
pub(crate) struct Access {
    /// Each machine's `gh` login as last heard, `None` signed out.
    logins: HashMap<String, Option<String>>,
    /// By merging machine and slug: whether it can merge, and when it said so.
    known: HashMap<(String, String), (Option<bool>, i64)>,
    asking: HashSet<(String, String)>,
    watched: BTreeSet<MergeVia>,
    away: bool,
    asks: Vec<MergeVia>,
}

impl Access {
    pub fn take_asks(&mut self) -> Vec<MergeVia> {
        std::mem::take(&mut self.asks)
    }

    /// The merges on screen, asked about while they stay there.
    pub fn watch(&mut self, merges: BTreeSet<MergeVia>, now: i64) {
        self.watched = merges;
        self.tick(now);
    }

    #[cfg(test)]
    pub fn watched(&self) -> &BTreeSet<MergeVia> {
        &self.watched
    }

    pub fn focus(&mut self, on: bool, now: i64) {
        self.away = !on;
        self.tick(now);
    }

    fn stale_at(&self, merge: &MergeVia) -> i64 {
        match self.known.get(&merge.key()) {
            None => i64::MIN,
            Some((None, at)) => at + UNKNOWN_FOR,
            Some((_, at)) => at + ACCESS_FOR,
        }
    }

    pub fn due(&self) -> Option<i64> {
        let waiting = |m: &&MergeVia| !self.away && !self.asking.contains(&m.key());
        self.watched.iter().filter(waiting).map(|m| self.stale_at(m)).min()
    }

    pub fn tick(&mut self, now: i64) {
        if self.away {
            return;
        }
        for merge in self.watched.clone() {
            if self.stale_at(&merge) <= now && self.asking.insert(merge.key()) {
                self.asks.push(merge);
            }
        }
    }

    /// The merging machine's answer, `None` where it gave none. Its login
    /// replaces the one heard on connect, so an account switched since is what
    /// gets compared.
    pub fn land(&mut self, merge: &MergeVia, answer: Option<Answer>, now: i64) {
        let answer = answer.unwrap_or_default();
        self.asking.remove(&merge.key());
        self.known.insert(merge.key(), (answer.can_merge, now));
        if answer.login.is_some() && on_github_com(&merge.slug) {
            self.logins.insert(merge.via.clone(), answer.login);
        }
    }

    pub fn heard(&mut self, server: &str, login: Option<String>) {
        self.logins.insert(server.into(), login);
    }

    /// A login as the machine's cache kept it, unless one was heard this run.
    pub fn seed(&mut self, server: &str, login: Option<String>) {
        self.logins.entry(server.into()).or_insert(login);
    }

    /// The outer `None` is never heard, the inner signed out.
    pub fn login(&self, server: &str) -> Option<Option<&str>> {
        self.logins.get(server).map(Option::as_deref)
    }

    /// Why Merge is not offered, or `None` where it is.
    pub fn block(&self, merge: &MergeVia) -> Option<String> {
        // Only github.com's logins are known for both machines, so a repo on
        // another host is judged on access alone.
        let login = |server: &str| match on_github_com(&merge.slug) {
            true => self.login(server).flatten(),
            false => None,
        };
        block_reason(Asked {
            machine: &merge.name,
            merger: &merge.via_name,
            slug: &merge.slug,
            here: login(&merge.via),
            there: login(&merge.server),
            can: self.known.get(&merge.key()).map(|(can, _)| *can),
        })
    }
}

/// Its slug is `owner/name`, where another host's carries the host first.
fn on_github_com(slug: &str) -> bool {
    slug.split('/').count() == 2
}

struct Asked<'a> {
    machine: &'a str,
    merger: &'a str,
    slug: &'a str,
    /// The merging machine's login, and the task machine's. One never heard is
    /// not held against it: its tasks were made before anyone asked.
    here: Option<&'a str>,
    there: Option<&'a str>,
    /// `None` while asking, `Some(None)` where GitHub could not say.
    can: Option<Option<bool>>,
}

fn block_reason(asked: Asked) -> Option<String> {
    let Asked {
        machine, merger, slug, ..
    } = asked;
    let later = format!("Merge once {machine} is back.");
    let here = asked.here.filter(|l| !l.is_empty());
    if let (Some(here), Some(there)) = (here, asked.there.filter(|l| !l.is_empty()))
        && here != there
    {
        return Some(format!(
            "{machine} used GitHub as {there}, and {merger} is signed in as {here}. {later}"
        ));
    }
    match asked.can {
        None => Some(format!("Checking whether {merger} can merge into {slug}…")),
        Some(None) => Some(format!("Couldn't check {merger}'s GitHub access to {slug}. {later}")),
        Some(Some(false)) => {
            let who = here.map_or(String::new(), |here| format!(" ({here})"));
            let merger = capitalize(merger);
            Some(format!(
                "{merger}'s GitHub account{who} can't merge into {slug}. {later}"
            ))
        }
        Some(Some(true)) => None,
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Asked = Asked {
        machine: "box",
        merger: "this machine",
        slug: "acme/app",
        here: Some("yo"),
        there: Some("yo"),
        can: Some(Some(true)),
    };

    #[test]
    fn offers_merge_where_this_account_can_write_and_is_the_one_the_machine_used() {
        assert_eq!(block_reason(BASE), None);
        assert_eq!(block_reason(Asked { there: None, ..BASE }), None);
    }

    #[test]
    fn holds_merge_for_a_different_account_even_one_that_could_merge() {
        let other = Asked {
            there: Some("bot-account"),
            ..BASE
        };
        assert_eq!(
            block_reason(other).unwrap(),
            "box used GitHub as bot-account, and this machine is signed in as yo. Merge once box is back."
        );
    }

    #[test]
    fn names_the_machine_the_merge_runs_through() {
        let studio = Asked {
            merger: "studio",
            can: Some(Some(false)),
            ..BASE
        };
        assert_eq!(
            block_reason(studio).unwrap(),
            "Studio's GitHub account (yo) can't merge into acme/app. Merge once box is back."
        );
    }

    #[test]
    fn holds_merge_without_write_access_and_while_it_cannot_tell() {
        let can = |can| block_reason(Asked { can, ..BASE }).unwrap();
        assert_eq!(
            can(Some(Some(false))),
            "This machine's GitHub account (yo) can't merge into acme/app. Merge once box is back."
        );
        assert!(can(Some(None)).starts_with("Couldn't check"));
        assert!(can(None).starts_with("Checking"));
    }

    fn answer(login: &str, can: Option<bool>) -> Option<Answer> {
        Some(Answer {
            login: Some(login.into()),
            can_merge: can,
        })
    }

    #[test]
    fn asks_once_for_what_is_on_screen_and_again_when_the_answer_is_old() {
        let mut access = Access::default();
        let merge = MergeVia::here("box", "box", "acme/app");
        access.watch([merge.clone()].into(), 0);
        access.tick(10);
        assert_eq!(access.take_asks(), std::slice::from_ref(&merge));
        assert_eq!(access.due(), None);
        access.land(&merge, answer("yo", Some(true)), 100);
        assert_eq!(access.block(&merge), None);
        assert_eq!(access.due(), Some(100 + ACCESS_FOR));
        access.tick(100 + ACCESS_FOR);
        assert_eq!(access.take_asks().len(), 1);
        access.land(&merge, None, 200_000);
        assert!(access.block(&merge).unwrap().starts_with("Couldn't check"));
        assert_eq!(access.due(), Some(200_000 + UNKNOWN_FOR));
        access.focus(false, 300_000);
        assert_eq!(access.due(), None);
        assert!(access.take_asks().is_empty());
    }

    #[test]
    fn compares_accounts_on_github_com_alone() {
        let mut access = Access::default();
        access.heard("box", Some("bot".into()));
        access.seed("box", Some("old".into()));
        assert_eq!(access.login("box"), Some(Some("bot")));
        let merge = MergeVia::here("box", "box", "acme/app");
        access.land(&merge, answer("yo", Some(true)), 0);
        assert!(access.block(&merge).unwrap().starts_with("box used GitHub as bot"));
        let elsewhere = MergeVia::here("box", "box", "git.corp.example/acme/app");
        access.land(&elsewhere, answer("corp", Some(true)), 0);
        assert_eq!(access.block(&elsewhere), None);
        assert_eq!(access.login(LOCAL), Some(Some("yo")));
    }

    #[test]
    fn asks_the_merging_machine_by_the_repos_name() {
        let here = MergeVia::here("box", "box", "acme/app");
        assert_eq!(here.cwd(), "github:acme/app");
        let there = MergeVia {
            via: "studio".into(),
            ..here
        };
        assert_eq!(there.cwd(), "dray://studio/github:acme/app");
    }
}
