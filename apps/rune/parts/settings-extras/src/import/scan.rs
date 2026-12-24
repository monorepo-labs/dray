//! `lib/importSessions.ts`, less its hooks: the counts, the kept scans and the
//! carry from one machine to another.

use std::collections::{BTreeSet, HashMap};

use serde::Deserialize;
use ui_base::{Value, error_text, json};

/// The id React gives the machine this app runs on.
pub const LOCAL: &str = "local";

/// One project holding sessions to bring in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Project {
    pub path: String,
    pub name: String,
    pub agents: Vec<Count>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Count {
    pub harness: String,
    pub count: usize,
}

impl Project {
    pub fn sessions(&self) -> usize {
        self.agents.iter().map(|a| a.count).sum()
    }
}

pub type Picked = BTreeSet<String>;

/// How many sessions importing the `picked` projects brings in.
pub fn sessions_in(projects: &[Project], picked: &Picked) -> usize {
    picked_in(projects, picked).map(Project::sessions).sum()
}

fn picked_in<'a>(projects: &'a [Project], picked: &'a Picked) -> impl Iterator<Item = &'a Project> {
    projects.iter().filter(|p| picked.contains(&p.path))
}

pub fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// "3 projects · 43 sessions".
pub fn total(projects: usize, sessions: usize) -> String {
    format!("{} · {}", plural(projects, "project"), plural(sessions, "session"))
}

/// The picks after a scan: a project listed before keeps the reader's pick,
/// one new to the list comes picked (#2324).
pub fn repick(found: &[Project], seen: &Picked, picked: &Picked) -> Picked {
    found
        .iter()
        .filter(|p| !seen.contains(&p.path) || picked.contains(&p.path))
        .map(|p| p.path.clone())
        .collect()
}

/// Reads a scan's answer. A server with no import answers something else, or nothing.
pub fn read_projects(list: Value) -> Vec<Project> {
    serde_json::from_value(list).unwrap_or_default()
}

/// How long a scan's answer is shown on coming back to Import, while a fresh
/// one runs behind it. Older than this, the page waits on the scan again.
pub const KEEP_MS: i64 = 10 * 60_000;

/// From one machine onto another.
pub type Pair = (String, String);

/// The scans kept across visits, the reader's picks on each, and which are running.
#[derive(Default)]
pub struct Scans {
    kept: HashMap<Pair, (i64, Vec<Project>)>,
    /// The list each pair's picks were made on, and what was picked in it. Kept
    /// beside the scans, never refreshing their age.
    picks: HashMap<Pair, (Picked, Picked)>,
    /// Scans still running, so the page's two askers for one pair share it.
    running: HashMap<Pair, u64>,
    next: u64,
    /// Moves on every import, so a scan begun before one is never kept after it.
    generation: u64,
}

/// A scan under way.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub id: u64,
    pair: Pair,
    generation: u64,
}

impl Scans {
    /// The pair's kept scan, or `None` where there is none or it has expired.
    pub fn kept(&mut self, pair: &Pair, now: i64) -> Option<Vec<Project>> {
        let (at, projects) = self.kept.get(pair)?;
        if now - at <= KEEP_MS {
            return Some(projects.clone());
        }
        self.kept.remove(pair);
        self.picks.remove(pair);
        None
    }

    /// Forgets every kept scan, after an import: what came in must not be
    /// offered again, on this pair or any other landing on the same machine.
    /// Picks stay.
    pub fn forget(&mut self) {
        self.generation += 1;
        self.kept.clear();
        self.running.clear();
    }

    /// Starts a scan, or `Err` with the id of the one already running for the pair.
    pub fn begin(&mut self, pair: &Pair) -> Result<Running, u64> {
        if let Some(id) = self.running.get(pair) {
            return Err(*id);
        }
        self.next += 1;
        self.running.insert(pair.clone(), self.next);
        Ok(Running {
            id: self.next,
            pair: pair.clone(),
            generation: self.generation,
        })
    }

    /// Ends `scan`, keeping what it found unless an import came in between.
    pub fn end(&mut self, scan: &Running, found: Option<&[Project]>, now: i64) {
        if let Some(found) = found
            && scan.generation == self.generation
        {
            self.kept.insert(scan.pair.clone(), (now, found.to_vec()));
        }
        if self.running.get(&scan.pair) == Some(&scan.id) {
            self.running.remove(&scan.pair);
        }
    }

    /// The picks on `found`, a list just shown for the pair, by [`repick`]
    /// against the last list the reader picked on.
    pub fn settle(&mut self, pair: &Pair, found: &[Project]) -> Picked {
        let (seen, was) = self.picks.remove(pair).unwrap_or_default();
        let picked = repick(found, &seen, &was);
        self.pick(pair, found, picked.clone());
        picked
    }

    /// Remembers what the reader has picked in `shown`.
    pub fn pick(&mut self, pair: &Pair, shown: &[Project], picked: Picked) {
        let seen = shown.iter().map(|p| p.path.clone()).collect();
        self.picks.insert(pair.clone(), (seen, picked));
    }
}

/// Moves the sessions one machine offers onto another: `from` packs their
/// files, this app carries the pack across a chunk at a time, and `onto`
/// imports it. A stepper, since each call's reply is what makes the next.
pub struct Carry {
    from: String,
    onto: String,
    projects: Vec<String>,
    at: Leg,
}

enum Leg {
    Start,
    Known,
    Pack,
    Read(Pack, u64),
    Receive(Pack, bool),
    Unpack,
}

#[derive(Clone)]
struct Pack {
    token: String,
    bytes: u64,
}

/// What a [`Carry`] wants next.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Ask this machine this, and hand the answer to [`Carry::next`].
    Ask(String, &'static str, Value),
    /// The import's own result.
    Done(Value),
}

impl Carry {
    pub fn new(from: &str, onto: &str, projects: Vec<String>) -> Carry {
        Carry {
            from: from.into(),
            onto: onto.into(),
            projects,
            at: Leg::Start,
        }
    }

    /// The step after `answer`, the last one's. `Null` to start.
    pub fn next(&mut self, answer: Value) -> Step {
        let (from, onto) = (self.from.clone(), self.onto.clone());
        let read = |pack: &Pack, offset: u64| {
            let args = json!({ "token": pack.token, "offset": offset });
            Step::Ask(from.clone(), "import_read", args)
        };
        let (at, step) = match std::mem::replace(&mut self.at, Leg::Start) {
            Leg::Start => (Leg::Known, Step::Ask(onto, "import_known", json!({}))),
            Leg::Known => {
                let args = json!({ "projects": self.projects, "onto": answer });
                (Leg::Pack, Step::Ask(from, "import_pack", args))
            }
            Leg::Pack => {
                let pack = Pack {
                    token: answer["token"].as_str().unwrap_or_default().into(),
                    bytes: answer["bytes"].as_u64().unwrap_or_default(),
                };
                let step = read(&pack, 0);
                (Leg::Read(pack, 0), step)
            }
            Leg::Read(pack, offset) => {
                // An empty chunk is the end, whatever the size said.
                let last = answer.as_str().is_none_or(str::is_empty);
                let args = json!({ "token": pack.token, "offset": offset, "data": answer });
                (Leg::Receive(pack, last), Step::Ask(onto, "import_receive", args))
            }
            Leg::Receive(pack, last) => match answer.as_u64().unwrap_or(pack.bytes) {
                offset if last || offset >= pack.bytes => {
                    let args = json!({ "token": pack.token });
                    (Leg::Unpack, Step::Ask(onto, "import_unpack", args))
                }
                offset => {
                    let step = read(&pack, offset);
                    (Leg::Read(pack, offset), step)
                }
            },
            Leg::Unpack => (Leg::Unpack, Step::Done(answer)),
        };
        self.at = at;
        step
    }
}

/// What a machine's row says it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found {
    Counted {
        projects: usize,
        sessions: usize,
    },
    /// Its server predates importing.
    Old,
}

impl Found {
    pub fn count(projects: &[Project]) -> Found {
        Found::Counted {
            projects: projects.len(),
            sessions: projects.iter().map(Project::sessions).sum(),
        }
    }

    /// A machine that could not scan holds nothing to import, bar one too old to.
    pub fn failed(error: &Value) -> Found {
        if error_text(error).contains("unknown command") {
            return Found::Old;
        }
        Found::count(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(path: &str, agents: &[(&str, usize)]) -> Project {
        Project {
            path: path.into(),
            name: path[1..].into(),
            agents: agents
                .iter()
                .map(|(h, count)| Count {
                    harness: h.to_string(),
                    count: *count,
                })
                .collect(),
        }
    }

    fn projects() -> Vec<Project> {
        vec![
            project("/a", &[("claude_code", 20), ("codex", 2)]),
            project("/b", &[("pi", 1), ("claude_code", 3)]),
        ]
    }

    fn set(paths: &[&str]) -> Picked {
        paths.iter().map(|p| p.to_string()).collect()
    }

    fn pair(from: &str, onto: &str) -> Pair {
        (from.into(), onto.into())
    }

    #[test]
    fn counts_only_the_picked_projects_sessions() {
        assert_eq!(sessions_in(&projects(), &set(&["/a", "/b"])), 26);
        assert_eq!(sessions_in(&projects(), &set(&["/b"])), 4);
        assert_eq!(sessions_in(&projects(), &set(&[])), 0);
    }

    #[test]
    fn says_a_total_as_projects_and_sessions() {
        assert_eq!(total(2, 26), "2 projects · 26 sessions");
        assert_eq!(total(1, 4), "1 project · 4 sessions");
        assert_eq!(total(0, 0), "0 projects · 0 sessions");
    }

    #[test]
    fn keeps_an_unpicked_project_unpicked_across_a_scan_and_picks_a_new_one() {
        let mut after = projects();
        after.push(project("/c", &[("pi", 1)]));
        assert_eq!(repick(&after, &set(&["/a", "/b"]), &set(&["/a"])), set(&["/a", "/c"]));
        assert_eq!(repick(&projects()[1..], &set(&["/a", "/b"]), &set(&["/a"])), set(&[]));
        assert_eq!(repick(&projects(), &set(&[]), &set(&[])), set(&["/a", "/b"]));
    }

    #[test]
    fn carries_a_pack_from_one_machine_to_the_other_a_chunk_at_a_time() {
        let pack = "abcdefghij";
        let known = json!({ "dray": ["x"], "imported": [] });
        let (mut calls, mut received) = (Vec::new(), String::new());
        let mut carry = Carry::new("vps", LOCAL, vec!["/a".into()]);
        let mut answer = Value::Null;
        let result = loop {
            let (server, cmd, args) = match carry.next(answer) {
                Step::Ask(server, cmd, args) => (server, cmd, args),
                Step::Done(result) => break result,
            };
            calls.push(format!("{server}:{cmd}"));
            answer = match cmd {
                "import_known" => known.clone(),
                "import_pack" => {
                    assert_eq!(args, json!({ "projects": ["/a"], "onto": known }));
                    json!({ "token": "t1", "bytes": pack.len(), "sessions": 2 })
                }
                "import_read" => {
                    let at = args["offset"].as_u64().unwrap() as usize;
                    json!(pack[at..(at + 4).min(pack.len())])
                }
                "import_receive" => {
                    assert_eq!(args["offset"], received.len());
                    received += args["data"].as_str().unwrap();
                    json!(received.len())
                }
                "import_unpack" => json!({ "imported": 2, "projects": [], "missing": [] }),
                _ => panic!("{cmd}"),
            };
        };
        assert_eq!(received, pack);
        assert_eq!(result["imported"], 2);
        assert_eq!(calls[0], "local:import_known");
        assert_eq!(calls[1], "vps:import_pack");
        assert_eq!(calls.iter().filter(|c| *c == "vps:import_read").count(), 3);
        assert_eq!(calls.last().unwrap(), "local:import_unpack");
    }

    #[test]
    fn an_empty_chunk_ends_the_carry_whatever_the_size_said() {
        let mut carry = Carry::new("vps", LOCAL, Vec::new());
        for answer in [json!(null), json!({}), json!({ "token": "t", "bytes": 9 }), json!("")] {
            carry.next(answer);
        }
        assert!(matches!(carry.next(json!(0)), Step::Ask(_, "import_unpack", _)));
    }

    #[test]
    fn keeps_a_scan_until_it_expires_and_shares_one_still_running() {
        let mut scans = Scans::default();
        let there = pair("vps", LOCAL);
        let scan = scans.begin(&there).unwrap();
        assert_eq!(scans.begin(&there), Err(scan.id));
        scans.end(&scan, Some(&projects()), 0);
        assert!(scans.begin(&there).is_ok(), "a finished scan can run again");
        assert_eq!(scans.kept(&there, KEEP_MS), Some(projects()));
        assert_eq!(scans.kept(&pair(LOCAL, "vps"), 0), None);
        assert_eq!(scans.kept(&there, KEEP_MS + 1), None);
        assert_eq!(scans.kept(&there, 0), None);
    }

    #[test]
    fn never_keeps_a_scan_begun_before_an_import() {
        let mut scans = Scans::default();
        let here = pair(LOCAL, LOCAL);
        let scan = scans.begin(&here).unwrap();
        scans.forget();
        scans.end(&scan, Some(&projects()), 0);
        assert_eq!(scans.kept(&here, 0), None);
    }

    #[test]
    fn a_machine_too_old_to_import_says_so_and_any_other_failure_holds_nothing() {
        assert_eq!(Found::failed(&json!("unknown command: import_scan")), Found::Old);
        assert_eq!(Found::failed(&json!("refused")), Found::count(&[]));
    }
}
