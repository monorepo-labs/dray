//! What the trackers are and who is signed in: `useIntegrations.ts` with the
//! parts of `issueTracker.ts`, `trackerPlugins.ts`, `refusedTrackers.ts` and
//! `issueServer.ts` this job draws from.
//!
//! A stand-in for `ui-issues`, whose job is not in yet and which the Issues
//! page and the composer read too. Goes when that lands.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use rune::Tx;
use serde::Deserialize;
use ui_base::{Action, App, Prefs, Reply, Value, error_text, json};

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Account {
    pub tracker: String,
    pub user_id: String,
    pub user_name: String,
    pub org_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub secret: bool,
    pub optional: bool,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Maker {
    pub author: String,
    pub source: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    /// The commit it was installed at, where the marketplace listed it.
    pub listed: Option<String>,
    pub maker: Option<Maker>,
    pub account: Option<Account>,
    pub fields: Vec<Field>,
}

/// `IntegrationsView`. The options after `github` are what an older server leaves out.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct View {
    pub linear: Option<Account>,
    pub github: Option<Account>,
    /// Absent, rather than null, from a server that knows no GitLab.
    #[serde(deserialize_with = "present")]
    pub gitlab: Option<Option<Account>>,
    pub gitlab_reading: bool,
    pub off: Option<Vec<String>>,
    pub on: Option<Vec<String>>,
    pub plugins: Vec<Plugin>,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<Account>>, D::Error> {
    Option::deserialize(d).map(Some)
}

impl View {
    pub fn plugin(&self, id: &str) -> Option<&Plugin> {
        self.plugins.iter().find(|p| p.id == id)
    }

    pub fn gitlab(&self) -> Option<&Account> {
        self.gitlab.as_ref()?.as_ref()
    }
}

/// A tracker on the Issues page. No account is one whose CLI is signed out,
/// which `reading` says is not known yet.
#[derive(Clone, Debug, PartialEq)]
pub struct OnIssues {
    pub id: String,
    pub account: Option<Account>,
    pub reading: bool,
}

fn has(list: &Option<Vec<String>>, id: &str) -> bool {
    list.as_ref().is_some_and(|l| l.iter().any(|t| t == id))
}

/// Everything connected, bar a GitHub or GitLab sign-in nobody put there. One
/// signed out since stays, to be mended.
pub fn on_issues(view: Option<&View>) -> Vec<OnIssues> {
    let Some(view) = view else { return Vec::new() };
    let row = |id: &str, account: Option<&Account>| OnIssues {
        id: id.into(),
        account: account.cloned(),
        reading: false,
    };
    let mut rows = Vec::new();
    if view.linear.is_some() {
        rows.push(row("linear", view.linear.as_ref()));
    }
    let github = match &view.on {
        Some(_) => has(&view.on, "github"),
        None => view.github.is_some() && !has(&view.off, "github"),
    };
    if github {
        rows.push(row("github", view.github.as_ref()));
    }
    if has(&view.on, "gitlab") {
        rows.push(OnIssues {
            reading: view.gitlab_reading,
            ..row("gitlab", view.gitlab())
        });
    }
    let connected = view.plugins.iter().filter(|p| p.account.is_some());
    rows.extend(connected.map(|p| row(&p.id, p.account.as_ref())));
    rows
}

/// The page's tracker: the pick while it is on Issues, else the first that is.
pub fn on_page<'a>(pick: &str, rows: &'a [OnIssues]) -> Option<&'a OnIssues> {
    rows.iter().find(|r| r.id == pick).or(rows.first())
}

/// Whose sign-in it is, as one line. GitHub and GitLab are a login on a host.
pub fn account_line(a: &Account) -> String {
    if open_or_closed(&a.tracker) {
        return a.user_id.clone();
    }
    match (a.org_name.as_str(), a.user_name.as_str()) {
        ("", name) => name.into(),
        (org, "") => org.into(),
        (org, name) => format!("{org}, as {name}"),
    }
}

/// GitHub and GitLab: read through a CLI Dray holds no sign-in of.
pub fn open_or_closed(id: &str) -> bool {
    matches!(id, "github" | "gitlab")
}

pub fn built_in_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "linear" => "Linear",
        "github" => "GitHub",
        "gitlab" => "GitLab",
        _ => return None,
    })
}

const TRACKER: &str = "ade.issueTracker";
const REPO: &str = "ade.issueRepo";
const CARRIED: &str = "ade.issueTrackerCarried";

/// The stored pick, or Linear. A plugin's is kept until the installed ones have
/// been read, or a launch would flip to Linear and back.
pub fn read_pick(prefs: &Prefs, view: Option<&View>) -> String {
    let stored = prefs.str(TRACKER).unwrap_or("linear");
    let kept = built_in_name(stored).is_some()
        || match view {
            Some(view) => view.plugin(stored).is_some(),
            None => {
                stored.len() > 1
                    && stored.starts_with(|c: char| c.is_ascii_lowercase())
                    && stored.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            }
        };
    if kept { stored } else { "linear" }.into()
}

/// Moves the Issues page and the composer's `#` menu onto `id`.
pub fn pick(app: &mut App, id: &str, tx: &mut Tx) {
    app.prefs.set(TRACKER, id);
    app.act(Action::TrackerPicked(id.into()), tx);
}

/// Whether this app read GitHub issues before the page asked which trackers go
/// on it, so the update leaves them there. Asked once: what is stored after it
/// is a pick made on the new page.
pub fn carry_github(prefs: &mut Prefs, view: &View) -> bool {
    if view.on.is_none() || prefs.bool(CARRIED).unwrap_or(false) {
        return false;
    }
    let used = prefs.str(TRACKER) == Some("github") || prefs.str(REPO).is_some_and(|r| !r.is_empty());
    let undecided = !has(&view.on, "github") && !has(&view.off, "github");
    // Signed out for now: asked again once it is known whether that was all.
    if used && undecided && view.github.is_none() {
        return false;
    }
    prefs.set(CARRIED, true);
    used && undecided
}

/// A field's page, with another field's answer put in where it names one.
/// `None` while that one is empty. The server's `field_url`.
pub fn field_url(field: &Field, given: &BTreeMap<String, String>) -> Option<String> {
    let mut url = field.url.clone()?;
    while let Some(at) = url.find('{') {
        let end = at + url[at..].find('}')?;
        let value = given.get(&url[at + 1..end])?.trim().trim_end_matches('/');
        if value.is_empty() {
            return None;
        }
        // At the front it is an address; anywhere else it goes in a query.
        let put = match at {
            0 if value.contains("://") => value.into(),
            0 => format!("https://{value}"),
            _ => encode(value),
        };
        url.replace_range(at..=end, &put);
    }
    (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
}

/// `encodeURIComponent`.
fn encode(value: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b);
    value
        .bytes()
        .map(|b| match plain(b) {
            true => (b as char).to_string(),
            false => format!("%{b:02X}"),
        })
        .collect()
}

/// Right after an update the last version's server runs on until no agent is
/// working, and has none of the commands trackers came with.
pub const FINISHING_UPDATE: &str = "Dray is still finishing its update. Try again once no agent is working.";

fn lacks(e: &Value) -> bool {
    error_text(e).starts_with("unknown command")
}

const GITLAB_AGAIN: Duration = Duration::from_secs(5);
const RECHECK_AGAIN: Duration = Duration::from_secs(3);

/// The one copy of who is signed in to what, and the order its reads and
/// writes left in.
#[derive(Default)]
pub struct Trackers {
    pub view: Option<View>,
    /// Why nothing could be read at all, until something is.
    pub failed: Option<String>,
    pub busy: bool,
    /// Trackers whose saved sign-in the last read of their issues was refused.
    pub refused: HashSet<String>,
    /// Moved by every write that lands, so a read asked before one can't put
    /// back what it changed.
    writes: u32,
    /// The newest read asked, and the newest drawn, so of two out at once the
    /// older landing last changes nothing.
    reads: u32,
    drawn: u32,
    /// Moved by every view held, which starts GitLab's wait over.
    views: u32,
}

/// A read on its way out: which it is, and how many writes it has seen.
#[derive(Clone, Copy)]
pub struct Asked {
    read: u32,
    writes: u32,
}

impl Trackers {
    pub fn ask(&mut self) -> Asked {
        self.reads += 1;
        Asked {
            read: self.reads,
            writes: self.writes,
        }
    }

    /// Whether the read's answer is still worth holding, and holds it if so.
    pub fn land(&mut self, asked: Asked, view: View) -> bool {
        if self.writes != asked.writes || asked.read < self.drawn {
            return false;
        }
        self.drawn = asked.read;
        self.hold(view);
        true
    }

    fn miss(&mut self, asked: Asked, why: String) {
        if asked.read > self.drawn {
            self.failed = Some(why);
        }
    }

    /// Holds a write's answer. True where a read went out meanwhile, a plugin
    /// added say, and this can be from before what it saw.
    pub fn wrote(&mut self, reads: u32, view: View) -> bool {
        self.writes += 1;
        self.hold(view);
        self.reads != reads
    }

    fn hold(&mut self, view: View) {
        self.views += 1;
        self.view = Some(view);
        self.failed = None;
    }

    pub fn plugin(&self, id: &str) -> Option<&Plugin> {
        self.view.as_ref()?.plugin(id)
    }

    pub fn name(&self, id: &str) -> String {
        built_in_name(id)
            .or_else(|| self.plugin(id).map(|p| p.name.as_str()))
            .unwrap_or(id)
            .into()
    }

    pub fn on_issues(&self) -> Vec<OnIssues> {
        on_issues(self.view.as_ref())
    }
}

/// What runs once a write has answered: why it was refused, or `None`.
pub type Done = Box<dyn FnOnce(&mut App, Option<String>, &mut Tx) + Send>;

fn held(app: &mut App) -> &mut Trackers {
    app.part_mut::<Trackers>()
}

fn parse(value: Value) -> Result<View, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

fn answer(reply: Reply) -> Result<View, String> {
    parse(reply.map_err(|e| error_text(&e))?)
}

/// Runs `then` after `wait`. Never in a snapshot, which has no clock of its own.
pub fn after(app: &App, wait: Duration, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(then);
    });
}

/// Drops what the Issues page and the composer read before, `off` one just taken off.
fn forget_issues(app: &mut App, off: Option<String>, tx: &mut Tx) {
    app.act(Action::TrackersMoved { off }, tx);
}

pub fn read(app: &mut App) {
    read_then(app, |_, _| {});
}

/// Reads who is signed in, then runs `then` whether or not that worked.
pub fn read_then(app: &mut App, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let asked = held(app).ask();
    app.call("get_integrations", json!({}), move |app, reply, tx| {
        match answer(reply) {
            // Before it is drawn, or a reader of GitHub issues met the first screen.
            Ok(view) if carry_github(&mut app.prefs, &view) => {
                put_on(app, "github", move |app, reply, tx| {
                    land(app, asked, answer(reply).unwrap_or(view));
                    then(app, tx);
                });
            }
            Ok(view) => {
                land(app, asked, view);
                then(app, tx);
            }
            Err(e) => {
                log::warn!("integrations: {e}");
                held(app).miss(asked, e);
                then(app, tx);
            }
        }
    });
}

fn land(app: &mut App, asked: Asked, view: View) {
    if held(app).land(asked, view) {
        settled(app);
    }
}

/// After every view held. glab's sign-ins take up to ten seconds to read where
/// a host is out of reach, and the server answers without them rather than hold
/// the others, so those are asked for again.
fn settled(app: &mut App) {
    crate::mark::load(app);
    crate::offers::tidy_first(app);
    let state = held(app);
    let at = state.views;
    if !state.view.as_ref().is_some_and(|v| v.gitlab_reading) {
        return;
    }
    after(app, GITLAB_AGAIN, move |app, _| {
        if held(app).views == at {
            read(app);
        }
    });
}

fn put_on(app: &mut App, id: &str, land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static) {
    app.call("set_issue_tracker", json!({ "tracker": id, "on": true }), land);
}

/// A plugin came or went: what is installed is read again.
pub fn moved(app: &mut App, tx: &mut Tx) {
    forget_issues(app, None, tx);
    read(app);
}

/// Asks again whether a tracker's CLI is there and signed in, after the reader
/// has gone and done something about it. Signed in, it goes on Issues, which is
/// what was asked for.
pub fn recheck(app: &mut App, id: &str, done: Done) {
    held(app).busy = true;
    let id = id.to_string();
    // It clears the server's memory of a missing CLI. An older one lacks it.
    app.call("recheck_gh", json!({}), move |app, _, _| recheck_read(app, id, 0, done));
}

fn recheck_read(app: &mut App, id: String, tries: u32, done: Done) {
    app.call("get_integrations", json!({}), move |app, reply, tx| {
        let view = match answer(reply) {
            Ok(view) => view,
            Err(e) => return finish(app, Some(e), done, tx),
        };
        if id == "gitlab" && view.gitlab_reading && tries < 4 {
            return after(app, RECHECK_AGAIN, move |app, _| recheck_read(app, id, tries + 1, done));
        }
        held(app).writes += 1;
        let (account, known) = match id.as_str() {
            "github" => (view.github.is_some(), true),
            _ => (view.gitlab().is_some(), view.gitlab.is_some()),
        };
        if !account {
            let why = match known {
                true => format!("Not signed in to {} yet.", held(app).name(&id)),
                // An older server doesn't say, rather than saying nobody is.
                false => FINISHING_UPDATE.into(),
            };
            return rechecked(app, view, Some(why), done, tx);
        }
        put_on(app, &id, move |app, reply, tx| {
            let view = match reply {
                Ok(next) => parse(next),
                // An older server keeps no such list and shows GitHub by itself.
                Err(e) if lacks(&e) => Ok(view),
                Err(e) => Err(error_text(&e)),
            };
            match view {
                Ok(view) => rechecked(app, view, None, done, tx),
                Err(e) => finish(app, Some(e), done, tx),
            }
        });
    });
}

fn rechecked(app: &mut App, view: View, why: Option<String>, done: Done, tx: &mut Tx) {
    held(app).hold(view);
    settled(app);
    forget_issues(app, None, tx);
    finish(app, why, done, tx);
}

fn finish(app: &mut App, why: Option<String>, done: Done, tx: &mut Tx) {
    held(app).busy = false;
    done(app, why, tx);
}

/// Connects a tracker, or lets go of one.
fn change(app: &mut App, cmd: &'static str, args: Value, done: Done) {
    let state = held(app);
    state.busy = true;
    let reads = state.reads;
    app.call(cmd, args, move |app, reply, tx| {
        let view = match reply {
            Ok(view) => parse(view),
            Err(e) if lacks(&e) => Err(FINISHING_UPDATE.into()),
            Err(e) => Err(error_text(&e)),
        };
        let why = match view {
            Ok(view) => {
                let raced = held(app).wrote(reads, view);
                settled(app);
                forget_issues(app, None, tx);
                if raced {
                    read(app);
                }
                None
            }
            Err(e) => Some(e),
        };
        finish(app, why, done, tx);
    });
}

/// Signs in with what the tracker's fields ask for, checked by the tracker
/// before any of it is kept.
pub fn connect(app: &mut App, id: &str, given: BTreeMap<String, String>, done: Done) {
    let (cmd, args) = match id {
        "linear" => (
            "connect_linear",
            json!({ "key": given.get("key").cloned().unwrap_or_default() }),
        ),
        _ => ("connect_tracker", json!({ "id": id, "fields": given })),
    };
    let id = id.to_string();
    let landed = move |app: &mut App, why: Option<String>, tx: &mut Tx| {
        if why.is_none() {
            held(app).refused.remove(&id);
        }
        done(app, why, tx);
    };
    change(app, cmd, args, Box::new(landed));
}

/// Puts GitHub or GitLab on Issues or takes it off, signed in either way.
pub fn set_tracker(app: &mut App, id: &str, on: bool, done: Done) {
    change(app, "set_issue_tracker", json!({ "tracker": id, "on": on }), done);
}

/// Takes a tracker off Issues. GitHub and GitLab keep their sign-in, which the
/// rest of Dray uses; the others' is forgotten.
pub fn disconnect(app: &mut App, id: &str, done: Done) {
    let off = id.to_string();
    let landed: Done = Box::new(move |app, why, tx| {
        if why.is_none() {
            forget_issues(app, Some(off), tx);
        }
        done(app, why, tx);
    });
    match id {
        "linear" => change(app, "disconnect_linear", json!({}), landed),
        id if open_or_closed(id) => set_tracker(app, id, false, landed),
        id => change(app, "disconnect_tracker", json!({ "id": id }), landed),
    }
}
