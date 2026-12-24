//! `dray plugin check`: runs a tracker plugin against the rules in
//! docs/tracker-plugins.md and says what breaks one. Dray itself forgives most
//! of these, so without this a plugin's author sees rows missing and no reason.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use super::{create_args, filled, project_id, say, scope_name, scopes, secrets, which, Auth, Fault, Gate, NewIssue, Reader, COMMANDS, READ, WRITE};
use crate::byo_boat::plugin::{self as envelope, Plugin};
use crate::issues::IssueStateKind;

/// Slower than this and the page feels it.
const SLOW: Duration = Duration::from_secs(5);
const PAGE: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize)]
pub struct Line {
    pub verdict: Verdict,
    pub step: String,
    pub said: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub lines: Vec<Line>,
    /// Whether the tracker was asked at all, or the folder alone was read.
    pub asked: bool,
}

struct Check<'a> {
    a: &'static Plugin,
    auth: &'a Auth,
    gate: Gate,
    report: Report,
}

impl Report {
    fn say(&mut self, verdict: Verdict, step: &str, said: impl Into<String>) {
        self.lines.push(Line { verdict, step: step.into(), said: said.into() });
    }
}

/// Checks `source`, a folder or an installed tracker's id.
pub async fn check(source: &str, given: Auth, write_to: Option<&str>) -> Result<Report, String> {
    envelope::ensure_loaded().await;
    let mut report = Report::default();
    let installed = envelope::find_tracker(&source.trim().to_ascii_lowercase());
    let dir = installed.map_or_else(|| PathBuf::from(source), |a| a.dir.clone());
    if !dir.join(envelope::MANIFEST).is_file() {
        return Err(format!("{source} is neither a folder holding {} nor an installed tracker plugin.", envelope::MANIFEST));
    }
    let a = match envelope::load(&dir).await {
        Ok(a) => a,
        Err(e) => {
            report.say(Verdict::Fail, "manifest", format!("Dray won't install this: {e}."));
            return Ok(report);
        }
    };
    if !a.tracker() {
        return Err(format!("{} is a {} plugin. `dray plugin check` checks issue trackers.", a.label, a.manifest.kind));
    }
    folder(a, &mut report);
    let saved = match (given.is_empty(), installed) {
        (true, Some(a)) => super::auth(a.id).await.unwrap_or_default(),
        _ => given,
    };
    if saved.is_empty() {
        return Ok(report);
    }
    let auth = filled(a, &saved)?;
    report.asked = true;
    let cache = std::env::temp_dir().join(format!("dray-plugin-check-{}", uuid::Uuid::now_v7()));
    private_dir(&cache).map_err(|e| format!("could not make {}: {e}", cache.display()))?;
    let mut c = Check { a, auth: &auth, gate: Gate::new(cache.clone()), report };
    c.reads(write_to).await;
    let _ = tokio::fs::remove_dir_all(&cache).await;
    Ok(c.report)
}

/// The shared temp folder's, so nobody else may read what a plugin keeps.
fn private_dir(at: &Path) -> std::io::Result<()> {
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(at)
}

/// What the folder says of itself, no program run.
fn folder(a: &Plugin, report: &mut Report) {
    let m = &a.manifest;
    report.say(Verdict::Pass, "manifest", format!("{} ({}) reads.", a.label, a.id));
    for c in m.commands.iter().filter(|c| !COMMANDS.contains(&c.as_str())) {
        let why = if ["whoami", "list", "get"].contains(&c.as_str()) { "always needed, so it isn't listed" } else { "none Dray knows" };
        report.say(Verdict::Warn, "manifest", format!("commands names {c:?}, which is {why}."));
    }
    if a.has("priority") && !a.has("update") {
        report.say(Verdict::Fail, "manifest", "commands names priority without update, which is the command that sets one.");
    }
    if m.author.is_none() {
        report.say(Verdict::Warn, "manifest", "It has no author, so nobody sees who made it.");
    }
    for f in &m.fields {
        if f.url.is_none() && f.secret {
            report.say(Verdict::Warn, "manifest", format!("The field {} has no url, so nobody is told where to find it.", f.label));
        }
    }
    let icon = m.icon.as_deref().map(|name| std::fs::metadata(a.dir.join(name)));
    match icon {
        None => {}
        Some(Ok(meta)) if meta.len() <= super::ICON_MAX => {}
        Some(Ok(_)) => report.say(Verdict::Fail, "manifest", "The icon is over 100 KB."),
        Some(Err(_)) => report.say(Verdict::Fail, "manifest", "The icon isn't in the folder."),
    }
    let program = Path::new(&m.run[0]);
    if m.run[0].contains('/') && !a.dir.join(program).is_file() {
        report.say(Verdict::Fail, "manifest", format!("run names {}, which isn't in the folder.", m.run[0]));
    }
}

fn settled(kind: IssueStateKind) -> bool {
    matches!(kind, IssueStateKind::Completed | IssueStateKind::Canceled)
}

impl Check<'_> {
    fn say(&mut self, verdict: Verdict, step: &str, said: impl Into<String>) {
        self.report.say(verdict, step, said);
    }

    fn notes(&mut self, step: &str, notes: Vec<String>) -> bool {
        let clean = notes.is_empty();
        let more = notes.len().saturating_sub(8);
        for n in notes.into_iter().take(8) {
            self.say(Verdict::Fail, step, format!("{n}."));
        }
        if more > 0 {
            self.say(Verdict::Fail, step, format!("And {more} more like these."));
        }
        clean
    }

    /// One command, its time and any secret it printed noted.
    async fn ask(&mut self, step: &str, auth: &Auth, command: &str, args: Value) -> Result<Value, Fault> {
        let wait = if ["create", "comment", "update"].contains(&command) { WRITE } else { READ };
        let started = Instant::now();
        let out = say(self.a, auth, &self.gate, command, args, wait).await;
        let took = started.elapsed();
        // The raw print, since what Dray shows has the secret taken out.
        if secrets(self.a, auth).any(|s| s.len() >= 6 && out.printed.contains(s)) {
            self.say(Verdict::Fail, step, "It printed a secret field's value. Never print one, in an error either.");
        }
        if took > SLOW && out.answer.is_ok() {
            self.say(Verdict::Warn, step, format!("It took {:.1}s. The page waits on this; ask the tracker for less, or keep what rarely changes in the cache folder.", took.as_secs_f32()));
        }
        out.answer
    }

    async fn good(&mut self, step: &str, command: &str, args: Value) -> Option<Value> {
        match self.ask(step, &self.auth.clone(), command, args).await {
            Ok(v) => Some(v),
            Err(f) => {
                self.say(Verdict::Fail, step, format!("{command} answered an error, {}: {}", if f.code.is_empty() { "with no code" } else { &f.code }, f.message));
                None
            }
        }
    }

    async fn reads(&mut self, write_to: Option<&str>) {
        let Some(who) = self.good("whoami", "whoami", json!({})).await else { return };
        match who.get("login").and_then(Value::as_str) {
            Some(login) => self.say(Verdict::Pass, "whoami", format!("Signed in as {login}.")),
            None => self.say(Verdict::Warn, "whoami", "It names no login, so Settings can't say who is signed in."),
        }
        self.wrong_key().await;
        self.unknown_command().await;

        let filters = if self.a.has("filters") { self.good("filters", "filters", json!({})).await } else { None };
        let mut project = None;
        if let Some(v) = &filters {
            let mut read = Reader::new(self.a);
            let (found, _) = read.filters(v);
            if self.notes("filters", read.notes) {
                self.say(Verdict::Pass, "filters", format!("{} projects, {} labels, {} types.", found.projects.len(), found.labels.len(), found.issue_types.len()));
            }
            project = found.projects.first().map(|p| p.id.clone());
        }

        let mut first: Option<(String, String, String)> = None;
        // Dray only ever asks for a scope the manifest names.
        let names: Vec<_> = scopes(self.a).into_iter().map(scope_name).collect();
        let widest = names.iter().copied().find(|n| *n == "all");
        let mut found_in = names[0];
        for name in names.iter().copied() {
            for state in ["open", "closed"] {
                let found = self.list(&format!("list {name} {state}"), "list", json!({ "scope": name, "state": state, "limit": PAGE })).await;
                if first.is_none() && found.is_some() {
                    (first, found_in) = (found, name);
                }
            }
        }
        if let Some(p) = &project {
            let args = json!({ "scope": widest.unwrap_or(names[0]), "state": "open", "project": p, "limit": PAGE });
            first = first.or(self.list("list one project", "list", args).await);
        }
        let Some((id, key, title)) = first else {
            self.say(Verdict::Warn, "list", "No issue came back in any list, so get and search weren't checked. Make one in the tracker and run this again.");
            return self.writes(write_to, filters).await;
        };
        if self.a.has("search") {
            self.search(widest.unwrap_or(found_in), &title, &key).await;
        }
        self.get(&id, &key).await;
        self.writes(write_to, filters).await;
    }

    /// A key the tracker never gave has to be told from a tracker that is down.
    async fn wrong_key(&mut self) {
        let mut wrong = self.auth.clone();
        for f in self.a.manifest.fields.iter().filter(|f| f.secret) {
            wrong.insert(f.id.clone(), "dray-check-not-a-real-secret".into());
        }
        if wrong == *self.auth {
            return;
        }
        match self.ask("wrong key", &wrong, "whoami", json!({})).await {
            Err(f) if f.code == "bad_key" => self.say(Verdict::Pass, "wrong key", format!("A wrong key answers bad_key: {}", f.message)),
            Err(f) => self.say(Verdict::Fail, "wrong key", format!("A wrong key must answer bad_key, and answered {}: {}", if f.code.is_empty() { "no code" } else { &f.code }, f.message)),
            Ok(_) => self.say(Verdict::Fail, "wrong key", "whoami accepted a made-up key. It must ask the tracker who the key belongs to."),
        }
    }

    async fn unknown_command(&mut self) {
        match self.ask("unknown command", &self.auth.clone(), "dray_check_unknown", json!({})).await {
            Err(f) if f.code == "unsupported" => self.say(Verdict::Pass, "unknown command", "It answers unsupported."),
            _ => self.say(Verdict::Warn, "unknown command", "A command it doesn't know should answer the error unsupported, so a newer Dray can ask."),
        }
    }

    /// Lists two pages of `args`, answering the first row found.
    async fn list(&mut self, step: &str, command: &str, mut args: Value) -> Option<(String, String, String)> {
        let closed = args["state"] == "closed";
        let (mut first, mut ids, mut total) = (None, HashSet::new(), 0);
        for page in 0..2 {
            let v = self.good(step, command, args.clone()).await?;
            let mut read = Reader::new(self.a);
            let (rows, next) = read.page(&v);
            if !self.notes(step, read.notes) {
                return first;
            }
            let answered = v["issues"].as_array().map_or(0, Vec::len);
            if answered > PAGE {
                self.say(Verdict::Fail, step, format!("limit was {PAGE} and it answered {answered}."));
            }
            if let Some(r) = rows.iter().find(|r| settled(r.state.kind) != closed) {
                let kind = serde_json::to_value(r.state.kind).unwrap_or_default();
                self.say(Verdict::Fail, step, format!("{} is {} and state was {}. Dray hides it.", r.identifier, kind.as_str().unwrap_or_default(), args["state"].as_str().unwrap_or_default()));
            }
            if let Some(r) = rows.iter().find(|r| !ids.insert(r.id.clone())) {
                self.say(Verdict::Fail, step, format!("{} came back twice. The cursor must begin where the page before ended.", r.identifier));
            }
            total += rows.len();
            first = first.or_else(|| rows.first().map(|r| (r.id.clone(), key_of(&r.identifier).to_string(), r.title.clone())));
            match next {
                Some(next) if args["cursor"] == next.as_str() => {
                    self.say(Verdict::Fail, step, "next is the cursor it was given, so paging never ends.");
                    break;
                }
                Some(next) if page == 0 => args["cursor"] = next.into(),
                _ => break,
            }
        }
        self.say(Verdict::Pass, step, format!("{total} read."));
        first
    }

    async fn search(&mut self, scope: &str, title: &str, key: &str) {
        // The longest word: a tracker's index drops the short ones.
        let Some(word) = title.split(|c: char| !c.is_alphanumeric()).max_by_key(|w| w.chars().count()).filter(|w| !w.is_empty()) else { return };
        let (mut found, mut asked) = (0, 0);
        for state in ["open", "closed"] {
            let Some(v) = self.good("search", "search", json!({ "scope": scope, "state": state, "text": word, "limit": 50 })).await else { continue };
            let mut read = Reader::new(self.a);
            let (rows, _) = read.page(&v);
            self.notes("search", read.notes);
            asked += 1;
            found += rows.iter().filter(|r| key_of(&r.identifier) == key).count();
        }
        match (asked, found) {
            (2, 0) => self.say(Verdict::Warn, "search", format!("Searching {word:?} didn't find {key}, whose title holds it. A tracker's index can lag; if it doesn't, the search is wrong.")),
            (2, _) => self.say(Verdict::Pass, "search", format!("{word:?} finds {key}.")),
            _ => {}
        }
    }

    async fn get(&mut self, id: &str, key: &str) {
        for (step, args) in [("get by key", json!({ "key": key })), ("get by id", json!({ "key": key, "id": id }))] {
            let Some(v) = self.good(step, "get", args).await else { continue };
            let mut read = Reader::new(self.a);
            let detail = read.detail(&v, "ok");
            if !self.notes(step, read.notes) {
                continue;
            }
            let Some(d) = detail else { continue };
            if d.issue.id != id {
                self.say(Verdict::Fail, step, format!("{key} is {id:?} in the list and {:?} here. An issue has one id.", d.issue.id));
            }
            if self.a.has("update") && !d.states.iter().any(|s| s.id == d.issue.state.id) {
                self.say(Verdict::Fail, step, "states doesn't hold the issue's own state, so its status menu has nothing picked.");
            }
            if self.a.has("update") && !d.states.iter().any(|s| s.kind == IssueStateKind::Completed) {
                self.say(Verdict::Warn, step, "states holds no completed one, so this issue can't be closed from Dray.");
            }
            self.say(Verdict::Pass, step, format!("{key}, {} comments, {} statuses.", d.comments.len(), d.states.len()));
        }
        let missing = match key.rsplit_once(|c: char| !c.is_ascii_digit()) {
            Some((project, number)) if !number.is_empty() => format!("{project}{}99999999", &key[project.len()..key.len() - number.len()]),
            _ => "zzzzzzzz99999999".to_string(),
        };
        match self.ask("get unknown", &self.auth.clone(), "get", json!({ "key": missing })).await {
            Err(f) if f.code == "not_found" => self.say(Verdict::Pass, "get unknown", "An issue that isn't there answers not_found."),
            Err(f) => self.say(Verdict::Fail, "get unknown", format!("{missing} must answer not_found, and answered {}: {}", if f.code.is_empty() { "no code" } else { &f.code }, f.message)),
            Ok(_) => self.say(Verdict::Fail, "get unknown", format!("{missing} must answer not_found, and answered an issue.")),
        }
    }

    /// Makes one issue in the project named, comments on it and closes it.
    async fn writes(&mut self, write_to: Option<&str>, filters: Option<Value>) {
        let Some(project) = write_to else {
            if ["create", "comment", "update"].iter().any(|c| self.a.has(c)) {
                self.say(Verdict::Warn, "writes", "Not checked. --write-to <project> makes one test issue there, comments on it and closes it.");
            }
            return;
        };
        if !self.a.has("create") {
            return self.say(Verdict::Warn, "writes", "It can't create, so there is no test issue to write to.");
        }
        let project = match &filters {
            Some(v) => match project_id(v, project) {
                Some(id) => id,
                None => return self.say(Verdict::Fail, "create", format!("filters names no project {project:?}, so nothing was written.")),
            },
            None => project.to_string(),
        };
        let title = format!("Dray plugin check {}", chrono::Utc::now().format("%Y-%m-%d %H:%M:%S"));
        let body = "Made by `dray plugin check`.\n\n- **bold** and [a link](https://drayhq.com)\n- 1 < 2 & 3";
        let new = NewIssue { title: title.clone(), body: Some(body.into()), project: Some(project), ..Default::default() };
        let Some(v) = self.good("create", "create", create_args(&new)).await else { return };
        let mut read = Reader::new(self.a);
        let made = read.issue(&v, "ok");
        self.notes("create", read.notes);
        let Some(made) = made else { return };
        let (id, key) = (made.id.clone(), key_of(&made.identifier).to_string());
        self.say(if made.title == title { Verdict::Pass } else { Verdict::Fail }, "create", format!("Made {key}, titled {:?}: {}", made.title, made.url));
        if self.a.has("comment") {
            let said = "A comment from `dray plugin check`.";
            let mut args = which(self.a, &key, Some(&id));
            args["body"] = said.into();
            args["html"] = crate::issues::markup::to_html(said).into();
            self.good("comment", "comment", args).await;
        }
        let Some(v) = self.good("read back", "get", which(self.a, &key, Some(&id))).await else { return };
        let mut read = Reader::new(self.a);
        let detail = read.detail(&v, "ok");
        self.notes("read back", read.notes);
        let Some(detail) = detail else { return };
        let holds = |text: Option<&str>, needle: &str| text.is_some_and(|t| t.contains(needle));
        let kept = holds(detail.description.as_deref(), "bold") && holds(detail.description.as_deref(), "1 < 2 & 3");
        self.say(if kept { Verdict::Pass } else { Verdict::Fail }, "read back", if kept { "The description came back whole.".into() } else { format!("The description came back as {:?}.", detail.description.unwrap_or_default()) });
        if self.a.has("comment") {
            let kept = detail.comments.iter().any(|c| c.body.contains("dray plugin check"));
            self.say(if kept { Verdict::Pass } else { Verdict::Fail }, "comment", if kept { "The comment came back." } else { "The comment isn't on the issue when read again." });
        }
        if !self.a.has("update") {
            return self.say(Verdict::Warn, "update", format!("It can't update, so {key} is left open."));
        }
        let Some(done) = detail.states.iter().find(|s| s.kind == IssueStateKind::Completed) else {
            return self.say(Verdict::Fail, "update", format!("{key} offers no completed status, so it can't be closed and is left open."));
        };
        let mut args = which(self.a, &key, Some(&id));
        args["state"] = done.id.as_str().into();
        if self.good("update", "update", args).await.is_none() {
            return;
        }
        let Some(v) = self.good("update", "get", which(self.a, &key, Some(&id))).await else { return };
        let now = Reader::new(self.a).detail(&v, "ok").map(|d| d.issue.state);
        let moved = now.as_ref().is_some_and(|s| s.kind == IssueStateKind::Completed);
        self.say(if moved { Verdict::Pass } else { Verdict::Fail }, "update", format!("{key} is now {:?}. It is still in the tracker: delete it there.", now.map(|s| s.name).unwrap_or_default()));
    }
}

fn key_of(identifier: &str) -> &str {
    super::split_address(identifier).map_or(identifier, |(_, key)| key)
}
