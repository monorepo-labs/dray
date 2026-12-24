//! One set of tools over every server a person's connection reaches: each call
//! goes to the server it is about, and a list asks them all and joins what
//! they say.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use chrono::{DateTime, Utc};
use dray_mcp::{
    catalog::{self, HERE_ONLY},
    wire::{Ask, Reply, What},
    Access,
};
use futures_util::future::join_all;
use serde_json::{json, Value};

use crate::{
    lines::{Lines, Lost},
    protocol::{self, Tools},
    site::{Server, Session},
};

/// How long a call waits for a server that isn't there: a restart's worth.
const COMING_BACK: Duration = Duration::from_secs(10);
/// How long each server gets in a list or a search, so a slow one doesn't
/// hold up the rest.
const EACH: Duration = Duration::from_secs(5);
/// How long one call may run, under the ~100s at which clients drop it.
const CALL: Duration = Duration::from_secs(90);
/// Sessions whose server is remembered.
const MOST_FOUND: usize = 10_000;
/// Machines that are no machine until a server starts one.
const SANDBOXES: [&str; 4] = ["boat", "instabox", "agent37", "e2b"];

const INSTRUCTIONS: &str = "Dray runs coding agents on your user's own computers. start_session gives one a task and returns at once; \
    follow it with wait_for_session, calling again while timed_out is true.";
const BOTS: &str = "A bot is one ongoing chat that can start tasks of its own: message it with send_to_bot and follow it with wait_for_bot. \
    Your user may have several servers: every answer names its own as machine, and lists cover them all.";

/// Which server each session was last found on. In memory alone, and only a
/// hint: a server is asked under the caller's own permit or not at all.
#[derive(Default)]
pub struct Found(Mutex<HashMap<String, String>>);

impl Found {
    fn get(&self, session: &str) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(session).cloned()
    }

    fn put(&self, session: &str, server: &str) {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if held.len() >= MOST_FOUND {
            held.clear();
        }
        held.insert(session.into(), server.into());
    }

    fn drop(&self, session: &str) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(session);
    }
}

/// One caller's servers behind the protocol.
pub struct Everywhere<'a> {
    pub session: Arc<Session>,
    pub lines: &'a Lines,
    pub found: &'a Found,
    pub health: &'a crate::health::Health,
    /// drayhq.com, for where it sends a person with no server.
    pub site: &'a str,
    /// The server its latest call went to.
    pub on: Mutex<Option<String>>,
}

/// Where a call goes: a server, and one it reaches where it said so.
struct Place<'a> {
    server: &'a Server,
    machine: Option<String>,
}

impl Tools for Everywhere<'_> {
    fn instructions(&self) -> String {
        format!("{INSTRUCTIONS} {} {BOTS}", protocol::CARDS)
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn list(&self) -> Vec<Value> {
        catalog::list(self.session.access)
    }

    async fn call(&self, params: &Value) -> Option<Value> {
        let name = params["name"].as_str().unwrap_or_default();
        let read = catalog::reads(name)?;
        if !read && self.session.access != Access::Full {
            let why = "This assistant was connected read-only. Connect it again with full access to change anything.";
            return Some(protocol::result(Err(why.into())));
        }
        let args = match &params["arguments"] {
            args @ Value::Object(_) => args.clone(),
            _ => json!({}),
        };
        Some(protocol::result(self.run(name, args).await))
    }
}

impl Everywhere<'_> {
    /// The same tools over what `session` reaches.
    pub fn under(&self, session: Arc<Session>) -> Everywhere<'_> {
        Everywhere { session, on: Mutex::default(), ..*self }
    }

    /// The server a running call waits on, once it is known.
    pub fn waiting_on(&self) -> Option<String> {
        self.on.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    async fn run(&self, name: &str, mut args: Value) -> Result<Value, String> {
        if self.session.servers.is_empty() {
            return Err(format!(
                "This connection reaches no server. Your user can add one, or pick one for this assistant: {}/docs/reference/missing-server",
                self.site
            ));
        }
        if name == "list_machines" {
            return Ok(self.machines().await);
        }
        let named = given(&args, "machine");
        args.as_object_mut().map(|a| a.remove("machine"));
        if let Some(named) = named {
            let place = self.named(&named, name == "start_session").await?;
            if place.machine.is_some() && HERE_ONLY.contains(&name) {
                return Err(format!("{name} is about a server itself. Pass {} alone as machine.", self.label(place.server)));
            }
            return self.send(name, args, place).await;
        }
        if let Some(id) = given(&args, "session_id") {
            return self.about_session(name, args, &id).await;
        }
        let about = given(&args, "bot").map(What::Bot).or_else(|| given(&args, "project").map(What::Project));
        // The rest of these name what is made, or an id no server is asked for.
        let lists = name.starts_with("list_") || name == "bot_memory";
        let servers: Vec<&Server> = match (&about, self.session.servers.as_slice()) {
            (_, [only]) => vec![only],
            (Some(what), _) => self.holding(what).await?,
            (None, all) => all.iter().collect(),
        };
        match servers.as_slice() {
            [only] => self.send(name, args, Place { server: only, machine: None }).await,
            many if lists => self.join(name, &args, many).await,
            many => Err(format!("Which server: {}? Ask your user if they haven't said, then pass it as machine.", self.names(many))),
        }
    }

    async fn about_session(&self, name: &str, args: Value, id: &str) -> Result<Value, String> {
        let known = self.found.get(id).and_then(|on| self.session.servers.iter().find(|s| s.id == on));
        let server = match (known, self.session.servers.as_slice()) {
            (Some(server), _) => server,
            (None, [only]) => only,
            (None, _) => match self.holding(&What::Session(id.into())).await?.as_slice() {
                [one] => one,
                several => return Err(format!("That session is on more than one server. Pass one as machine: {}.", self.names(several))),
            },
        };
        self.found.put(id, &server.id);
        let answer = self.send(name, args, Place { server, machine: None }).await;
        if answer.is_err() {
            self.found.drop(id);
        }
        answer
    }

    /// The servers that have `what`, at least one. Those that are off are
    /// waited for only where none of the rest has it.
    async fn holding(&self, what: &What) -> Result<Vec<&Server>, String> {
        let (up, down): (Vec<_>, Vec<_>) = self.session.servers.iter().partition(|s| self.lines.online(&s.id));
        let mut silent = Vec::new();
        for (servers, wait) in [(up, Duration::ZERO), (down, COMING_BACK)] {
            let asked = servers.iter().map(|s| async {
                if !wait.is_zero() && !self.lines.wait_for(&s.id, wait).await {
                    return Err(self.offline(s));
                }
                self.find(s, what).await.map(|(here, on)| (*s, here, on)).ok_or_else(|| match self.lines.online(&s.id) {
                    true => format!("{} did not answer in time.", self.label(s)),
                    false => self.offline(s),
                })
            });
            let mut here = Vec::new();
            let mut through = Vec::new();
            for answer in join_all(asked).await {
                match answer {
                    Ok((server, true, _)) => here.push(server),
                    Ok((server, false, on)) if !on.is_empty() => through.push(server),
                    Ok(_) => {}
                    Err(why) => silent.push(why),
                }
            }
            if !here.is_empty() {
                return Ok(here);
            }
            // On a machine with no link of its own, which any of these reaches.
            if let Some(one) = through.first() {
                return Ok(vec![one]);
            }
        }
        let what = match what {
            What::Session(id) => format!("session {id}"),
            What::Bot(key) => format!("bot {key}"),
            What::Project(name) => format!("project {name}"),
            What::Machine(name) => format!("machine {name}"),
        };
        Err(match silent.is_empty() {
            true => format!("There is no {what} on any of your user's servers: {}.", self.names(&self.session.servers.iter().collect::<Vec<_>>())),
            false => format!("No server that answered has {what}. {} Nothing was sent.", silent.join(" ")),
        })
    }

    async fn find(&self, server: &Server, what: &What) -> Option<(bool, Vec<String>)> {
        let ask = |id| Ask::Find { id, permit: server.permit.clone(), what: what.clone() };
        match self.lines.ask(&server.id, EACH, ask).await {
            Ok(Reply::Found { here, on }) => Some((here, on)),
            _ => None,
        }
    }

    /// The place an assistant named: a server by its label, name or id, one a
    /// server reaches as `server/machine`, or that machine alone where only
    /// one server reaches it.
    async fn named(&self, asked: &str, starts: bool) -> Result<Place<'_>, String> {
        let is = |s: &&Server, key: &str| s.id == key || same(&self.label(s), key) || same(&s.name, key);
        let matching = |key: &str| self.session.servers.iter().filter(|s| is(s, key)).collect::<Vec<_>>();
        // Whole first: a server's own name may hold a slash.
        let splits = asked.match_indices('/').map(|(at, _)| (&asked[..at], Some(&asked[at + 1..])));
        for (key, rest) in std::iter::once((asked, None)).chain(splits) {
            match matching(key.trim()).as_slice() {
                [] => {}
                [server] => {
                    let machine = rest.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
                    return Ok(Place { server, machine });
                }
                several => return Err(format!("More than one server is called {key}. Pass one of: {}.", self.names(several))),
            }
        }
        let all: Vec<&Server> = self.session.servers.iter().collect();
        // A sandbox to start, which only the server knows all the kinds of.
        if let (true, [only]) = (starts, all.as_slice()) {
            return Ok(Place { server: only, machine: Some(asked.into()) });
        }
        if starts && SANDBOXES.contains(&asked) {
            return Err(format!("Say which server starts it, like {}/{asked}. One of: {}.", self.label(all[0]), self.names(&all)));
        }
        match self.holding(&What::Machine(asked.into())).await?.as_slice() {
            [server] => Ok(Place { server, machine: Some(asked.into()) }),
            several => Err(format!("More than one server reaches {asked}. Pass server/{asked}, with one of: {}.", self.names(several))),
        }
    }

    /// Sends one call, and says plainly what became of it.
    async fn send(&self, name: &str, mut args: Value, place: Place<'_>) -> Result<Value, String> {
        let Place { server, machine } = place;
        *self.on.lock().unwrap_or_else(|e| e.into_inner()) = Some(server.id.clone());
        let label = self.label(server);
        let on = match &machine {
            Some(machine) => format!("{label}/{machine}"),
            None => label.clone(),
        };
        if let Some(machine) = machine {
            args["machine"] = json!(machine);
        }
        if !self.lines.wait_for(&server.id, COMING_BACK).await {
            self.health.count("offline");
            return Err(format!("{} Nothing was sent.", self.offline(server)));
        }
        let ask = |id| Ask::Call { id, permit: server.permit.clone(), tool: name.into(), args };
        match self.lines.ask(&server.id, CALL, ask).await {
            Ok(Reply::Ok(mut value)) => {
                if let Some(fields) = value.as_object_mut() {
                    // Null where the tool has the field and it ran right there.
                    if fields.get("machine").is_none_or(Value::is_null) {
                        fields.insert("machine".into(), json!(on));
                    }
                }
                Ok(value)
            }
            Ok(Reply::Failed(why)) if self.session.servers.len() > 1 => Err(format!("{on}: {why}")),
            Ok(Reply::Failed(why)) => Err(why),
            Ok(Reply::UnknownTool) => Err(format!("Dray on {label} is too old for {name}. Update it there.")),
            Ok(Reply::Refused(why)) => {
                self.health.count("refused");
                Err(format!("{label} did not accept this sign-in ({why}). Try again in a minute."))
            }
            Ok(Reply::Found { .. }) => Err(format!("{label} gave an answer that makes no sense here.")),
            Err(Lost::Offline) => {
                self.health.count("offline");
                Err(format!("{} Nothing was sent.", self.offline(server)))
            }
            Err(Lost::Midway) => {
                self.health.count("midway");
                Err(match catalog::changes(name) {
                    true => format!("The connection to {label} was lost before it answered. This may have gone through: check before trying again."),
                    false => format!("The connection to {label} was lost before it answered. Try again."),
                })
            }
        }
    }

    /// Every one of `servers`' answers to one list, as one.
    async fn join(&self, name: &str, args: &Value, servers: &[&Server]) -> Result<Value, String> {
        // Right after a restart of ours none is back yet.
        if !servers.iter().any(|s| self.lines.online(&s.id)) {
            self.any_back(servers).await;
        }
        let answers = join_all(servers.iter().map(|s| self.each(s, name, args))).await;
        let mut joined = serde_json::Map::new();
        let mut missing = Vec::new();
        for (server, answer) in servers.iter().zip(answers) {
            let label = self.label(server);
            let fields = match answer {
                Ok(Value::Object(fields)) => fields,
                Ok(_) => continue,
                Err(why) => {
                    missing.push(why);
                    continue;
                }
            };
            for (key, value) in fields {
                // One named thing, as `list_plugins` with a name, is a row too.
                let rows = match value {
                    Value::Array(rows) => rows,
                    Value::Object(_) => vec![value],
                    _ => continue,
                };
                let all = joined.entry(key).or_insert_with(|| json!([]));
                let Some(all) = all.as_array_mut() else { continue };
                all.extend(rows.into_iter().map(|mut row| {
                    if let Some(row) = row.as_object_mut() {
                        let on = row.get("machine").and_then(Value::as_str).map(|m| format!("{label}/{m}"));
                        row.insert("machine".into(), json!(on.unwrap_or_else(|| label.clone())));
                    }
                    row
                }));
            }
        }
        if missing.len() == servers.len() {
            return Err(missing.join(" "));
        }
        if let Some(sessions) = joined.get_mut("sessions").and_then(Value::as_array_mut) {
            sessions.sort_by_key(|s| std::cmp::Reverse(newest(s)));
            sessions.truncate(args["limit"].as_u64().map_or(30, |l| l.clamp(1, 100)) as usize);
        }
        if !missing.is_empty() {
            joined.insert("unreachable".into(), json!(missing));
        }
        Ok(Value::Object(joined))
    }

    /// One server's part of a list, or a sentence saying why there is none.
    async fn each(&self, server: &Server, name: &str, args: &Value) -> Result<Value, String> {
        let label = self.label(server);
        let ask = |id| Ask::Call { id, permit: server.permit.clone(), tool: name.into(), args: args.clone() };
        match self.lines.ask(&server.id, EACH, ask).await {
            Ok(Reply::Ok(value)) => Ok(value),
            Ok(Reply::Failed(why)) => Err(format!("{label}: {why}")),
            Ok(Reply::UnknownTool) => Err(format!("Dray on {label} is too old for {name}. Update it there.")),
            Ok(_) => Err(format!("{label} did not accept this sign-in.")),
            Err(Lost::Offline) => Err(self.offline(server)),
            Err(Lost::Midway) => Err(format!("{label} did not answer in time.")),
        }
    }

    async fn any_back(&self, servers: &[&Server]) {
        let waits = servers.iter().map(|s| Box::pin(self.lines.wait_for(&s.id, COMING_BACK)));
        futures_util::future::select_all(waits).await;
    }

    async fn machines(&self) -> Value {
        let servers: Vec<&Server> = self.session.servers.iter().collect();
        if !servers.iter().any(|s| self.lines.online(&s.id)) {
            self.any_back(&servers).await;
        }
        let rows = servers.iter().map(|s| async {
            let online = self.lines.online(&s.id);
            let mut row = json!({ "name": self.label(s), "organization": s.org, "online": online });
            if !online {
                row["last_seen"] = json!(self.last_seen(s).map_or("not lately".into(), ago));
            }
            // One it reaches is out of a read-only connection's range.
            if online && self.session.access == Access::Full {
                let answer = self.each(s, "list_machines", &json!({})).await.unwrap_or_default();
                let others: Vec<Value> = answer["servers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    // One with a link of its own is in this list by itself.
                    .filter(|m| !m["name"].as_str().is_some_and(|n| servers.iter().any(|s| same(&s.name, n))))
                    .map(|m| {
                        let mut m = m.clone();
                        m["name"] = json!(format!("{}/{}", self.label(s), m["name"].as_str().unwrap_or_default()));
                        m
                    })
                    .collect();
                if !others.is_empty() {
                    row["reaches"] = json!(others);
                }
            }
            row
        });
        json!({ "machines": join_all(rows).await })
    }

    /// A server's name, with its org where another has the same one, and the
    /// start of its id where even that doesn't tell them apart.
    fn label(&self, server: &Server) -> String {
        let twins: Vec<_> = self.session.servers.iter().filter(|s| s.id != server.id && same(&s.name, &server.name)).collect();
        match twins.is_empty() {
            true => server.name.clone(),
            false if twins.iter().any(|s| same(&s.org, &server.org)) => {
                format!("{} ({}, {})", server.name, server.org, server.id.chars().take(6).collect::<String>())
            }
            false => format!("{} ({})", server.name, server.org),
        }
    }

    fn names(&self, servers: &[&Server]) -> String {
        servers.iter().map(|s| self.label(s)).collect::<Vec<_>>().join(", ")
    }

    fn last_seen(&self, server: &Server) -> Option<DateTime<Utc>> {
        self.lines.last_seen(&server.id).max(server.seen_at)
    }

    fn offline(&self, server: &Server) -> String {
        match self.last_seen(server) {
            Some(at) => format!("{} is offline, last seen {}.", self.label(server), ago(at)),
            None => format!("{} is offline.", self.label(server)),
        }
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// When a session last changed. Off the timestamp, whose offset is each
/// machine's own, never its text.
fn newest(session: &Value) -> Option<DateTime<Utc>> {
    let at = DateTime::parse_from_rfc3339(session["modified"].as_str()?).ok()?;
    Some(at.with_timezone(&Utc))
}

fn given(args: &Value, key: &str) -> Option<String> {
    args[key].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn ago(at: DateTime<Utc>) -> String {
    let minutes = (Utc::now() - at).num_minutes();
    let (n, unit) = match minutes {
        ..=0 => return "just now".into(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests;
