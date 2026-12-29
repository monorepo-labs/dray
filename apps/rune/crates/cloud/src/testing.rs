//! What the tests stand in for: the app's servers, and machines to place on.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use dray_core::projects::Project;
use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use serde_json::{Map, Value, json};
use ui_wire::{Reply, error_text};

use crate::{Cloud, CloudOrg, CloudPlan, Error, Host, PlaceIo, Runner, Server, Unsent};

type Answers = Arc<dyn Fn(&str, &Value) -> Result<Value, String> + Send + Sync>;
type Done = Box<dyn FnOnce(Reply) + Send>;

#[derive(Default)]
struct Seen {
    calls: Vec<(String, String, Value)>,
    answers: HashMap<String, Answers>,
    /// Commands left waiting, and who waits on each.
    held: HashMap<String, VecDeque<Done>>,
    saved: Map<String, Value>,
    opened: Vec<String>,
    /// Each composer's text.
    written: HashMap<String, String>,
}

/// Every server at once, answering as the test says. A clone is the same one.
#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<Seen>>);

impl Fake {
    pub fn new() -> Fake {
        Fake::default()
    }

    /// A store on it with what it has kept: one more is a new launch.
    pub fn cloud(&self) -> Cloud {
        let runner = tokio::runtime::Handle::try_current().map_or(Runner::Still, Runner::Tokio);
        let saved = self.0.lock().unwrap().saved.clone();
        Cloud::new(Arc::new(self.clone()), runner, saved)
    }

    pub fn on(&self, cmd: &str, answer: impl Fn(&str, &Value) -> Result<Value, String> + Send + Sync + 'static) {
        self.0.lock().unwrap().answers.insert(cmd.into(), Arc::new(answer));
    }

    /// Leaves `cmd`'s calls waiting for [`Fake::answer`].
    pub fn hold(&self, cmd: &str) {
        self.0.lock().unwrap().held.insert(cmd.into(), VecDeque::new());
    }

    /// Answers the oldest waiting call.
    pub fn answer(&self, cmd: &str, reply: Result<Value, String>) {
        let done = self.0.lock().unwrap().held.get_mut(cmd).and_then(VecDeque::pop_front);
        done.expect("nothing waits on it")(reply.map_err(Value::String));
    }

    /// Answers `cmd` again, leaving whoever waits on it waiting.
    pub fn release(&self, cmd: &str) {
        let waiting = self.0.lock().unwrap().held.remove(cmd);
        std::mem::forget(waiting);
    }

    pub fn write(&self, session: &str, text: &str) {
        self.0.lock().unwrap().written.insert(session.into(), text.into());
    }

    pub fn written(&self, session: &str) -> String {
        self.0.lock().unwrap().written.get(session).cloned().unwrap_or_default()
    }

    /// Each call of `cmd`: which server, and with what.
    pub fn calls(&self, cmd: &str) -> Vec<(String, Value)> {
        let seen = self.0.lock().unwrap();
        let of = seen.calls.iter().filter(|(_, c, _)| c == cmd);
        of.map(|(server, _, args)| (server.clone(), args.clone())).collect()
    }

    pub fn keep(&self, key: &str, value: Value) {
        self.0.lock().unwrap().saved.insert(key.into(), value);
    }

    pub fn saved(&self, key: &str) -> Option<Value> {
        self.0.lock().unwrap().saved.get(key).cloned()
    }

    pub fn opened(&self) -> Vec<String> {
        self.0.lock().unwrap().opened.clone()
    }
}

impl Host for Fake {
    fn call(&self, server: &str, cmd: &str, args: Value, done: Done) {
        let answer = {
            let mut seen = self.0.lock().unwrap();
            seen.calls.push((server.into(), cmd.into(), args.clone()));
            if let Some(waiting) = seen.held.get_mut(cmd) {
                return waiting.push_back(done);
            }
            seen.answers.get(cmd).cloned()
        };
        done(match answer {
            Some(answer) => answer(server, &args).map_err(Value::String),
            None => Err(Value::String(format!("unknown command {cmd}"))),
        });
    }

    fn changed(&self) {}

    fn save(&self, key: &str, value: Value) {
        self.keep(key, value);
    }

    /// Held and refused as a call named `save` is. In the file once it is answered.
    fn save_now(&self, key: &str, value: Value) -> BoxFuture<'static, Result<(), String>> {
        let (send, saved) = oneshot::channel();
        let (fake, key) = (self.clone(), key.to_string());
        let done: Done = Box::new(move |reply| {
            if reply.is_ok() {
                fake.keep(&key, value);
            }
            drop(send.send(reply.map(drop).map_err(|e| error_text(&e))));
        });
        let mut seen = self.0.lock().unwrap();
        if let Some(waiting) = seen.held.get_mut("save") {
            waiting.push_back(done);
        } else {
            let answer = seen.answers.get("save").cloned();
            drop(seen);
            let reply = answer.map_or(Ok(Value::Null), |a| a("", &Value::Null));
            done(reply.map_err(Value::String));
        }
        saved.map(|r| r.unwrap_or_else(|_| Err("closed".into()))).boxed()
    }

    fn open_url(&self, url: &str) -> BoxFuture<'static, Result<(), String>> {
        self.0.lock().unwrap().opened.push(url.into());
        futures::future::ready(Ok(())).boxed()
    }

    fn take_unsent(&self, session: &str) -> BoxFuture<'static, Unsent> {
        let text = self.0.lock().unwrap().written.remove(session).unwrap_or_default();
        futures::future::ready(Unsent {
            text,
            files: Vec::new(),
        })
        .boxed()
    }

    fn put_unsent(&self, session: &str, unsent: Unsent) {
        self.write(session, &unsent.text);
    }
}

/// Lets everything already able to run do so.
pub async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

/// A server added here, switched on and connected unless `more` says otherwise.
pub fn server(id: &str, more: Value) -> Server {
    let mut row = json!({ "id": id, "name": id, "on": true, "status": "connected", "kind": "linux" });
    row.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(row).unwrap()
}

pub fn project(path: &str, remote: &str) -> Project {
    let row = json!({ "path": path, "name": "app", "space": null, "remote": remote, "lastSelected": "" });
    serde_json::from_value(row).unwrap()
}

pub fn plan() -> CloudPlan {
    CloudPlan {
        name: "Starter".into(),
        price_cents: 2000.0,
        included_cents: 2000.0,
        cents_per_hour: 10.0,
        period_start: "2026-11-18T00:00:00Z".into(),
        period_end: "2026-12-18T00:00:00Z".into(),
        ..Default::default()
    }
}

/// An org on a plan, linking `github`.
pub fn org(id: &str, github: &[&str]) -> CloudOrg {
    CloudOrg {
        id: id.into(),
        name: id.into(),
        slug: id.into(),
        github: github.iter().map(|g| g.to_string()).collect(),
        plan: Some(plan()),
        ..Default::default()
    }
}

/// Has the account read, with these orgs.
pub fn account(cloud: &Cloud, orgs: Vec<CloudOrg>) {
    cloud.state().account.now.orgs = Some(Arc::new(orgs));
}

/// What was asked of [`Machines`].
#[derive(Clone, Default)]
pub struct Did {
    pub started: usize,
    pub repos: Vec<String>,
    pub clones: Vec<String>,
    pub dropped: Vec<String>,
}

#[derive(Default)]
struct Made {
    did: Did,
    fail_start: Option<String>,
    fail_clone: Option<String>,
    /// Starts wait on [`Machines::release`] rather than answering at once.
    holding: bool,
    waiting: Vec<oneshot::Sender<()>>,
}

/// Machines `m1`, `m2`… each listing one project after its clone, whose remote
/// is the one given.
pub struct Machines {
    remote: String,
    made: Mutex<Made>,
}

impl Machines {
    pub fn new(remote: &str) -> Machines {
        Machines {
            remote: remote.into(),
            made: Mutex::default(),
        }
    }

    pub fn did(&self) -> Did {
        self.made.lock().unwrap().did.clone()
    }

    pub fn fail_start(&self, why: &str) {
        self.made.lock().unwrap().fail_start = Some(why.into());
    }

    pub fn fail_clone(&self, why: &str) {
        self.made.lock().unwrap().fail_clone = Some(why.into());
    }

    pub fn hold(&self) {
        self.made.lock().unwrap().holding = true;
    }

    pub fn release(&self) {
        let mut made = self.made.lock().unwrap();
        made.holding = false;
        made.waiting.drain(..).for_each(|w| w.send(()).unwrap_or_default());
    }
}

impl PlaceIo for Machines {
    fn start(&self, slug: &str) -> BoxFuture<'static, Result<String, Error>> {
        let mut made = self.made.lock().unwrap();
        made.did.repos.push(slug.into());
        if let Some(why) = &made.fail_start {
            return futures::future::ready(Err(Error::new(why.clone()))).boxed();
        }
        made.did.started += 1;
        let id = format!("m{}", made.did.started);
        let (up, waits) = oneshot::channel();
        match made.holding {
            true => made.waiting.push(up),
            false => up.send(()).unwrap_or_default(),
        }
        waits.map(|_| Ok(id)).boxed()
    }

    fn clone_repo(&self, server: &str, slug: &str) -> BoxFuture<'static, Result<Vec<Project>, Error>> {
        let mut made = self.made.lock().unwrap();
        made.did.clones.push(format!("{server}:{slug}"));
        let reply = match &made.fail_clone {
            Some(why) => Err(Error::new(why.clone())),
            None => Ok(vec![project(&format!("dray://{server}/root/dray/app"), &self.remote)]),
        };
        futures::future::ready(reply).boxed()
    }

    fn drop_machine(&self, server: &str) {
        self.made.lock().unwrap().did.dropped.push(server.into());
    }
}
