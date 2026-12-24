//! `dray issue`'s tracker verbs (#1885): reading and changing issues on any
//! tracker connected to the server, a plugin's included. Tagging a session
//! with one is `link`, in main.rs.

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::{Args, Subcommand};
use dray_proto::{IssueCreate, IssueList, Request, Response, TrackerRequest};
use serde_json::Value;

use crate::{send_once, unexpected};

#[derive(Subcommand)]
pub enum TrackerCommand {
    /// The issue trackers on this server, who each is signed in as, and what a
    /// plugin asks for to connect.
    Trackers(Json),
    /// Sign a tracker plugin in. Give each secret in a file, `--file
    /// token=<path>`, the way `dray secret request` hands one over; a value
    /// that isn't secret goes in `--set site=<value>`. Run it with neither to
    /// see what the tracker needs and where to find it.
    #[command(after_help = "dray issue connect trello --set apiKey=0123… --file token=/path/to/token")]
    Connect(Connect),
    /// Forget a tracker plugin's sign-in. Sessions keep their issue tags.
    Disconnect { id: String },
    /// The projects a tracker holds.
    Projects(Projects),
    /// List or search issues, newest first: open ones assigned to you, unless
    /// you say otherwise.
    #[command(after_help = "dray issue ls --scope all --project Website\n\
                            dray issue ls \"login loop\" --scope all\n\
                            dray issue ls --tracker github --project owner/repo")]
    Ls(Ls),
    /// Print one issue whole: description, comments, and the statuses it can
    /// move to.
    View(View),
    /// Make an issue.
    New(New),
    /// Comment on an issue.
    Comment(Comment),
    /// Move an issue to a status, by the name `view` prints.
    Status(Status),
    /// Move an issue to its tracker's first finished status.
    Close { issue: String },
}

#[derive(Args)]
pub struct Json {
    #[arg(long)]
    json: bool,
}

/// How a plugin's fields are given on the command line.
#[derive(Args)]
pub struct Fields {
    /// A field that isn't secret, as name=value.
    #[arg(long, value_name = "NAME=VALUE")]
    set: Vec<String>,
    /// A field read from a file, as name=path. The way to give a secret.
    #[arg(long, value_name = "NAME=PATH")]
    file: Vec<String>,
}

#[derive(Args)]
pub struct Connect {
    /// The tracker's id, as `trackers` prints it.
    id: String,
    #[command(flatten)]
    fields: Fields,
}

#[derive(Args)]
pub struct Projects {
    /// Which tracker. Not needed where only one is connected.
    #[arg(long)]
    tracker: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct Ls {
    /// Words to search for.
    text: Option<String>,
    /// Which tracker. Not needed where only one is connected.
    #[arg(long)]
    tracker: Option<String>,
    /// assigned, created or all.
    #[arg(long)]
    scope: Option<String>,
    /// Finished and cancelled issues instead of open ones.
    #[arg(long)]
    closed: bool,
    /// A project by name, key or id; a Linear team; owner/repo on GitHub,
    /// group/subgroup/project on GitLab.
    #[arg(long)]
    project: Option<String>,
    #[arg(long)]
    label: Option<String>,
    /// How many at most. 50 unless named, 1000 at the most.
    #[arg(long)]
    limit: Option<usize>,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct View {
    /// The issue, as Dray names it: jira:WEB-12, DRA-53, owner/repo#12.
    issue: String,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct New {
    title: String,
    /// Where it goes: a project by name, key or id; a Linear team; owner/repo
    /// on GitHub, group/subgroup/project on GitLab.
    #[arg(long)]
    project: Option<String>,
    /// The description, in Markdown.
    #[arg(long)]
    body: Option<String>,
    #[arg(long, value_name = "PATH", conflicts_with = "body")]
    body_file: Option<PathBuf>,
    /// The issue's type, by name, where the tracker has them.
    #[arg(long = "type", value_name = "TYPE")]
    kind: Option<String>,
    /// urgent, high, medium, low or none.
    #[arg(long)]
    priority: Option<String>,
    #[arg(long)]
    label: Vec<String>,
    /// Which tracker. Not needed where only one is connected.
    #[arg(long)]
    tracker: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct Comment {
    issue: String,
    /// The comment, in Markdown.
    #[arg(required_unless_present = "body_file")]
    body: Option<String>,
    #[arg(long, value_name = "PATH", conflicts_with = "body")]
    body_file: Option<PathBuf>,
}

#[derive(Args)]
pub struct Status {
    issue: String,
    /// The status's name.
    #[arg(required_unless_present = "priority")]
    status: Option<String>,
    /// urgent, high, medium, low or none.
    #[arg(long)]
    priority: Option<String>,
}

pub fn run(command: TrackerCommand) -> Result<(), String> {
    match command {
        TrackerCommand::Trackers(a) => trackers(a.json),
        TrackerCommand::Connect(c) => connect(c),
        TrackerCommand::Disconnect { id } => {
            ask(TrackerRequest::Disconnect { id: id.clone() })?;
            eprintln!("Disconnected {id}.");
            Ok(())
        }
        TrackerCommand::Projects(p) => {
            let all = ask(TrackerRequest::Projects { tracker: p.tracker })?;
            if p.json {
                return print_json(&all);
            }
            for p in list(&all) {
                println!("{}  {}", text(&p["name"]), text(&p["id"]));
            }
            Ok(())
        }
        TrackerCommand::Ls(l) => {
            let json = l.json;
            let rows = ask(TrackerRequest::List(IssueList {
                tracker: l.tracker,
                text: l.text,
                scope: l.scope,
                closed: l.closed,
                project: l.project,
                label: l.label,
                limit: l.limit,
            }))?;
            if json {
                return print_json(&rows);
            }
            if list(&rows).is_empty() {
                eprintln!("No issues.");
            }
            for row in list(&rows) {
                println!("{}", line(row));
            }
            Ok(())
        }
        TrackerCommand::View(v) => {
            let issue = ask(TrackerRequest::View { issue: v.issue })?;
            if v.json {
                return print_json(&issue);
            }
            print!("{}", whole(&issue));
            Ok(())
        }
        TrackerCommand::New(n) => {
            let body = body(n.body, n.body_file)?;
            let made = ask(TrackerRequest::Create(IssueCreate {
                tracker: n.tracker,
                title: n.title,
                body,
                project: n.project,
                kind: n.kind,
                priority: n.priority,
                labels: n.label,
            }))?;
            if n.json {
                return print_json(&made);
            }
            println!("{}  {}", text(&made["identifier"]), text(&made["url"]));
            Ok(())
        }
        TrackerCommand::Comment(c) => {
            let body = body(c.body, c.body_file)?.unwrap_or_default();
            let on = ask(TrackerRequest::Comment { issue: c.issue, body })?;
            eprintln!("Commented on {}.", text(&on["identifier"]));
            Ok(())
        }
        TrackerCommand::Status(s) => moved(ask(TrackerRequest::Update { issue: s.issue, status: s.status, priority: s.priority })?),
        TrackerCommand::Close { issue } => moved(ask(TrackerRequest::Close { issue })?),
    }
}

fn moved(issue: Value) -> Result<(), String> {
    eprintln!("{} is now {}, priority {}.", text(&issue["identifier"]), text(&issue["state"]["name"]), text(&issue["priority"]));
    Ok(())
}

/// Sends one verb, saying which half is old where the server can't read it.
fn ask(verb: TrackerRequest) -> Result<Value, String> {
    let unsure = verb.unanswered();
    let answer = send_once(Request::Tracker(verb)).map_err(|lost| match unsure {
        Some(unsure) if lost.sent => unsure.to_string(),
        _ => lost.why,
    })?;
    match answer {
        Response::Tracker { data } => Ok(data),
        Response::Error { message } if message.contains("the app speaks v") => {
            Err(format!("this needs a newer Dray server than this one ({message})"))
        }
        Response::Error { message } => Err(message),
        other => Err(unexpected(other)),
    }
}

/// The plugins `trackers` lists, by id, with the fields each asks for.
fn plugins() -> Result<Vec<Value>, String> {
    Ok(list(&ask(TrackerRequest::Trackers)?["plugins"]).to_vec())
}

fn trackers(json: bool) -> Result<(), String> {
    let all = ask(TrackerRequest::Trackers)?;
    if json {
        return print_json(&all);
    }
    for (id, name) in [("linear", "Linear"), ("github", "GitHub"), ("gitlab", "GitLab")] {
        let off = if list(&all["off"]).iter().any(|t| text(t) == id) { ", off in Issues" } else { "" };
        println!("{id}  {name}  {}{off}", signed_in(&all[id]));
    }
    for p in list(&all["plugins"]) {
        println!("{}  {}  {}", text(&p["id"]), text(&p["name"]), signed_in(&p["account"]));
    }
    Ok(())
}

fn signed_in(account: &Value) -> String {
    if account.is_null() {
        return "not connected".into();
    }
    match [text(&account["userName"]), text(&account["orgName"])] {
        [user, org] if user.is_empty() => org,
        [user, _] => user,
    }
}

fn connect(c: Connect) -> Result<(), String> {
    let id = c.id.trim().to_ascii_lowercase();
    let all = plugins()?;
    let Some(plugin) = all.iter().find(|p| text(&p["id"]) == id) else {
        return Err(format!("no tracker plugin {id} is installed here; `dray plugin add` installs one"));
    };
    if c.fields.set.is_empty() && c.fields.file.is_empty() {
        eprintln!("{} needs:", text(&plugin["name"]));
        for f in list(&plugin["fields"]) {
            eprintln!("{}", field_line(f));
        }
        return Err("nothing was given".into());
    }
    let fields = read_fields(c.fields, list(&plugin["fields"]))?;
    ask(TrackerRequest::Connect { id: id.clone(), fields })?;
    let who = plugins()?.into_iter().find(|p| text(&p["id"]) == id).map(|p| signed_in(&p["account"])).unwrap_or_default();
    eprintln!("Connected {} as {who}.", text(&plugin["name"]));
    Ok(())
}

fn field_line(f: &Value) -> String {
    let id = text(&f["id"]);
    let how = if f["secret"] == true { format!("--file {id}=<path>") } else { format!("--set {id}=<value>") };
    let optional = if f["optional"] == true { ", optional" } else { "" };
    let mut line = format!("  {how}  {}{optional}", text(&f["label"]));
    let url = text(&f["url"]);
    if !url.is_empty() {
        line.push_str(&format!("\n      {url}"));
    }
    line
}

/// The fields as the server takes them. `known` is what the plugin asks for:
/// a secret given with --set is refused, since the shell keeps its history.
pub fn read_fields(given: Fields, known: &[Value]) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    let pair = |said: &str, flag: &str| match said.split_once('=') {
        Some((name, value)) if !name.trim().is_empty() => Ok((name.trim().to_string(), value.to_string())),
        _ => Err(format!("{flag} takes a name and a value, like {flag} token=…")),
    };
    let field = |name: &str| known.iter().find(|f| text(&f["id"]) == name);
    for said in &given.set {
        let (name, value) = pair(said, "--set")?;
        if field(&name).is_some_and(|f| f["secret"] == true) {
            return Err(format!("{name} is a secret. Give it in a file: --file {name}=<path>"));
        }
        out.insert(name, value);
    }
    for said in &given.file {
        let (name, path) = pair(said, "--file")?;
        let raw = std::fs::read_to_string(&path).map_err(|e| format!("could not read {path}: {e}"))?;
        out.insert(name, raw.trim().to_string());
    }
    if let Some(name) = out.keys().find(|n| !known.is_empty() && field(n).is_none()) {
        let ids: Vec<String> = known.iter().map(|f| text(&f["id"])).collect();
        return Err(format!("there is no field {name}; it takes {}", ids.join(", ")));
    }
    Ok(out)
}

fn body(given: Option<String>, file: Option<PathBuf>) -> Result<Option<String>, String> {
    match file {
        Some(path) => std::fs::read_to_string(&path).map(Some).map_err(|e| format!("could not read {}: {e}", path.display())),
        None => Ok(given),
    }
}

fn line(row: &Value) -> String {
    let mut line = format!("{}  [{}]  {}", text(&row["identifier"]), text(&row["state"]["name"]), text(&row["title"]));
    let who = text(&row["assignee"]["name"]);
    if !who.is_empty() {
        line.push_str(&format!("  ({who})"));
    }
    line
}

fn whole(issue: &Value) -> String {
    let mut out = format!("{}  {}\n", text(&issue["identifier"]), text(&issue["title"]));
    let labels: Vec<String> = list(&issue["labels"]).iter().map(|l| text(&l["name"])).collect();
    let states: Vec<String> = list(&issue["states"]).iter().map(|s| text(&s["name"])).collect();
    for (name, value) in [
        ("Status", text(&issue["state"]["name"])),
        ("Priority", text(&issue["priority"]).replace("none", "")),
        ("Type", text(&issue["issueType"]["name"])),
        ("Project", text(&issue["project"])),
        ("Assignee", text(&issue["assignee"]["name"])),
        ("Author", text(&issue["author"]["name"])),
        ("Labels", labels.join(", ")),
        ("Can move to", states.join(", ")),
        ("Link", text(&issue["url"])),
    ] {
        if !value.is_empty() {
            out.push_str(&format!("{name}: {value}\n"));
        }
    }
    let description = text(&issue["description"]);
    if !description.is_empty() {
        out.push_str(&format!("\n{description}\n"));
    }
    for c in list(&issue["comments"]) {
        out.push_str(&format!("\n--- {}, {}\n{}\n", text(&c["author"]["name"]), text(&c["createdAt"]), text(&c["body"])));
    }
    out
}

fn print_json(v: &Value) -> Result<(), String> {
    println!("{}", serde_json::to_string_pretty(v).map_err(|e| e.to_string())?);
    Ok(())
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_secret_is_never_taken_off_the_command_line() {
        let known = [json!({ "id": "site", "secret": false }), json!({ "id": "token", "secret": true })];
        let given = |set: &[&str]| Fields { set: set.iter().map(|s| s.to_string()).collect(), file: vec![] };
        assert!(read_fields(given(&["token=abc"]), &known).unwrap_err().contains("--file token="));
        assert_eq!(read_fields(given(&["site=https://a.b/?x=1"]), &known).unwrap()["site"], "https://a.b/?x=1");
        assert!(read_fields(given(&["nope=1"]), &known).unwrap_err().contains("site, token"));
        assert!(read_fields(given(&["site"]), &known).is_err());
    }

    #[test]
    fn an_issue_prints_what_it_has_and_skips_what_it_lacks() {
        let issue = json!({ "identifier": "jira:WEB-1", "title": "Fix it", "state": { "name": "Doing" }, "priority": "none",
            "labels": [], "states": [{ "name": "Doing" }, { "name": "Done" }], "url": "https://x", "description": "Body",
            "comments": [{ "author": { "name": "Ana" }, "createdAt": "2026-01-01", "body": "Hi" }] });
        let out = whole(&issue);
        assert!(out.starts_with("jira:WEB-1  Fix it\nStatus: Doing\nCan move to: Doing, Done\nLink: https://x\n\nBody\n"), "{out}");
        assert!(out.ends_with("--- Ana, 2026-01-01\nHi\n"));
        assert_eq!(line(&issue), "jira:WEB-1  [Doing]  Fix it");
    }
}
