//! `watch_docs` across servers.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dray_core::servers::LOCAL;
use serde_json::json;

use crate::Host;
use ui_wire::server_of_path as server_of;

#[derive(Default)]
pub(crate) struct Watches(BTreeMap<String, Scope>);

#[derive(Default)]
struct Scope {
    /// Its last path list, kept to arm a server again that reconnects.
    paths: Vec<String>,
    /// The servers holding a set now.
    armed: BTreeSet<String>,
    jobs: VecDeque<Job>,
    /// Calls of the job running now, still out.
    out: usize,
}

enum Job {
    Watch(Vec<String>),
    Rearm(String),
}

impl Scope {
    fn calls(&mut self, job: Job) -> Vec<(String, Vec<String>)> {
        match job {
            // Read when the job runs, not when it is queued, so this sends the
            // newest set rather than the one open when the server came back.
            Job::Rearm(server) => {
                let mine = |p: &&String| server_of(p) == server;
                let paths: Vec<String> = self.paths.iter().filter(mine).cloned().collect();
                if paths.is_empty() {
                    Vec::new()
                } else {
                    vec![(server, paths)]
                }
            }
            Job::Watch(paths) => {
                let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for path in paths {
                    by.entry(server_of(&path).into()).or_default().push(path);
                }
                let holding = by.keys().cloned().collect();
                // One with no share now is disarmed, or it would go on
                // watching a set nothing on screen holds.
                for server in std::mem::replace(&mut self.armed, holding) {
                    by.entry(server).or_default();
                }
                if by.is_empty() {
                    by.insert(LOCAL.into(), Vec::new());
                }
                by.into_iter().collect()
            }
        }
    }
}

/// Has every server watch its own share of `paths`, in place of what `scope`
/// watched before. An empty list disarms.
pub fn watch_docs<H: Host>(app: &mut H, scope: &str, paths: Vec<String>) {
    let held = app.machines().watches.0.entry(scope.into()).or_default();
    held.paths = paths.clone();
    held.jobs.push_back(Job::Watch(paths));
    run(app, scope);
}

pub(crate) fn rearm<H: Host>(app: &mut H, server: &str) {
    let scopes: Vec<String> = app.machines().watches.0.keys().cloned().collect();
    for scope in scopes {
        if let Some(held) = app.machines().watches.0.get_mut(&scope) {
            held.jobs.push_back(Job::Rearm(server.into()));
        }
        run(app, &scope);
    }
}

/// Runs `scope`'s next job once the last has landed: each one replaces a
/// server's whole set, so they must land in the order they were asked.
fn run<H: Host>(app: &mut H, scope: &str) {
    loop {
        let Some(held) = app.machines().watches.0.get_mut(scope).filter(|s| s.out == 0) else {
            return;
        };
        let Some(job) = held.jobs.pop_front() else { return };
        let calls = held.calls(job);
        held.out = calls.len();
        for (server, paths) in calls {
            let name = scope.to_string();
            let args = json!({ "scope": scope, "paths": paths });
            app.call_on(Some(&server), "watch_docs", args, move |app, _| {
                if let Some(held) = app.machines().watches.0.get_mut(&name) {
                    held.out -= 1;
                }
                run(app, &name);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, up};
    use serde_json::Value;

    fn watched(app: &mut Fake) -> Vec<(String, Value)> {
        let sent = app.take_sent().into_iter();
        sent.map(|c| {
            assert_eq!(c.cmd, "watch_docs");
            (c.server, c.args["paths"].clone())
        })
        .collect()
    }

    #[test]
    fn hands_each_server_its_own_share_and_disarms_one_left_with_none() {
        let mut app = Fake::default();
        watch_docs(&mut app, "docs", vec!["/a".into(), "dray://vps/b".into()]);
        assert_eq!(
            watched(&mut app),
            [(LOCAL.into(), json!(["/a"])), ("vps".into(), json!(["dray://vps/b"]))]
        );
        watch_docs(&mut app, "docs", vec!["/a".into()]);
        assert_eq!(
            watched(&mut app),
            [(LOCAL.into(), json!(["/a"])), ("vps".into(), json!([]))]
        );
        watch_docs(&mut app, "docs", Vec::new());
        assert_eq!(watched(&mut app), [(LOCAL.into(), json!([]))]);
        watch_docs(&mut app, "docs", Vec::new());
        assert_eq!(watched(&mut app), [(LOCAL.into(), json!([]))]);
    }

    #[test]
    fn sends_one_set_at_a_time_per_scope() {
        let mut app = Fake {
            slow: true,
            ..Fake::default()
        };
        watch_docs(&mut app, "docs", vec!["/a".into()]);
        watch_docs(&mut app, "docs", vec!["/b".into()]);
        watch_docs(&mut app, "files", vec!["/c".into()]);
        assert_eq!(
            watched(&mut app),
            [(LOCAL.into(), json!(["/a"])), (LOCAL.into(), json!(["/c"]))]
        );
        app.land_next(Err("gone".into()));
        assert_eq!(watched(&mut app), [(LOCAL.into(), json!(["/b"]))]);
    }

    #[test]
    fn arms_a_server_again_once_it_is_back_with_the_newest_set() {
        let mut app = Fake::default();
        up(&mut app, "vps", false);
        watch_docs(&mut app, "docs", vec!["dray://vps/a".into()]);
        watch_docs(&mut app, "files", vec!["/here".into()]);
        app.take_sent();
        up(&mut app, "vps", true);
        assert_eq!(watched(&mut app), [("vps".into(), json!(["dray://vps/a"]))]);
        // Still up: nothing was lost.
        up(&mut app, "vps", true);
        assert_eq!(watched(&mut app), []);
    }
}
