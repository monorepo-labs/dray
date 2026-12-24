//! What this page works out, with nothing drawn: `lib/byoBoat.ts`,
//! `lib/cloudAccount.ts`, `lib/cloud.ts` and `lib/serverUpdate.ts`, as far as a
//! base needs them. `ui-cloud` owns those files; this goes when it lands.

use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Datelike, Days, TimeZone, Timelike, Utc};
use serde::{Deserialize, Deserializer};
use ui_base::dray_core::byo_boat::{AutoRebuild, BaseApp, BaseSetup, BoatBase, Every, SignIns};

/// The agents on a sandbox a newer version is out for, at its server's last daily check.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Agents {
    #[serde(default)]
    pub behind: Vec<String>,
}

/// `boat_home`: the sandbox new bases fork from.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Home {
    pub dray: Option<String>,
    /// `Some(None)` is never read; `None` an older server, which says nothing.
    #[serde(deserialize_with = "said")]
    pub agents: Option<Option<Agents>>,
    pub exists: bool,
    pub updating: bool,
    pub error: Option<String>,
}

fn said<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

/// `boat_sizes`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Sizes {
    pub sizes: Vec<Size>,
    pub picked: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Size {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub allowed: Option<bool>,
}

/// What `detect_cloud_setup` reads off a checkout.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Detected {
    pub runtime: Option<String>,
    pub install: Option<String>,
    pub workspace: Option<String>,
    pub apps: Vec<DetectedApp>,
    pub env: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DetectedApp {
    pub name: String,
    pub path: String,
    pub build: Option<String>,
    pub test: Option<String>,
}

/// One variable on the setup page. No value keeps what is saved.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvEdit {
    pub name: String,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    pub branch: String,
    pub runtime: String,
    pub install: String,
    pub workspace: Option<String>,
    pub apps: Vec<BaseApp>,
    pub env: Vec<EnvEdit>,
}

const PROVIDERS: [(&str, &str); 4] = [
    ("boat", "Boat"),
    ("instabox", "Instabox"),
    ("agent37", "Agent37"),
    ("e2b", "E2B"),
];

/// An account's id is its provider's, or `boat-1a2b3c4d` for a second one.
pub fn provider_of(account: &str) -> &str {
    account.split('-').next().unwrap_or(account)
}

/// A built-in provider's name. A plugin's is its own to say.
pub fn provider_label(provider: &str) -> Option<&'static str> {
    PROVIDERS.iter().find(|(id, _)| *id == provider).map(|(_, name)| *name)
}

/// The CLI release each call first shipped in (`SINCE`).
pub const BOAT_UPKEEP: &str = "0.27.0";
pub const AGENT_UPKEEP: &str = "0.35.4";

/// Whether a server says it runs a release older than `since`. One that has said none never is.
pub fn older_than(release: Option<&str>, since: &str) -> bool {
    release.is_some_and(|have| compare_versions(have, since).is_lt())
}

/// `lib/changelog.ts`'s order: by number, then a pre-release under its release.
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |v: &str| {
        let (core, pre) = v.split_once('-').unwrap_or((v, ""));
        let mut numbers = core.split('.').map(|n| n.parse::<u64>().unwrap_or(0));
        let core = [(); 3].map(|()| numbers.next().unwrap_or(0));
        let pre: Vec<(u64, String)> = pre
            .split('.')
            .map(|p| p.parse().map_or_else(|_| (0, p.to_string()), |n| (n, String::new())))
            .collect();
        (core, v.contains('-'), pre)
    };
    let ((core_a, pre_a, tail_a), (core_b, pre_b, tail_b)) = (split(a), split(b));
    core_a.cmp(&core_b).then(pre_b.cmp(&pre_a)).then(tail_a.cmp(&tail_b))
}

/// Whether a sandbox's Dray is older than `latest`. One that says none is behind anything out.
pub fn dray_behind(have: Option<&str>, latest: Option<&str>) -> bool {
    latest.is_some_and(|latest| have.is_none_or(|have| compare_versions(have, latest).is_lt()))
}

/// Whether to offer Update agents on the sign-ins sandbox: one behind, or one never read.
pub fn offers_home_agents(home: Option<&Home>) -> bool {
    home.is_some_and(|h| {
        h.exists
            && !h.updating
            && match &h.agents {
                None => false,
                Some(None) => true,
                Some(Some(agents)) => !agents.behind.is_empty(),
            }
    })
}

/// Whether a newer version of an agent on the base is out. An older server's says nothing.
pub fn agents_behind(base: &BoatBase) -> bool {
    base.agents.as_ref().is_some_and(|a| !a.behind.is_empty())
}

/// Whether tasks can start from it: a saved snapshot, or a stopped sandbox kept in its place.
pub fn has_base(base: &BoatBase) -> bool {
    let full = |s: &Option<String>| s.as_deref().is_some_and(|s| !s.is_empty());
    full(&base.snapshot) || full(&base.kept)
}

/// What a base still waits on, or `None` once GitHub and an agent are signed in.
pub fn bases_need(signed: Option<&SignIns>) -> Option<&'static str> {
    let agent = signed.is_some_and(|s| {
        let own = [
            &s.claude,
            &s.codex,
            &s.grok,
            &s.fx,
            &s.pi,
            &s.omp,
            &s.opencode,
            &s.antigravity,
        ];
        own.iter().any(|a| a.is_some()) || !s.acp.is_empty()
    });
    match (signed.is_some_and(|s| s.github.is_some()), agent) {
        (true, true) => None,
        (false, false) => Some("Sign in to GitHub and an agent to set up a base."),
        (true, false) => Some("Sign in to an agent to set up a base."),
        (false, true) => Some("Sign in to GitHub to set up a base."),
    }
}

/// `owner/name`, of a remote on github.com.
pub fn github_slug(remote: Option<&str>) -> Option<&str> {
    let remote = remote?;
    let host = remote
        .strip_prefix("www.")
        .or_else(|| remote.strip_prefix("ssh."))
        .unwrap_or(remote);
    let slug = host.strip_prefix("github.com/")?;
    let (owner, name) = slug.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some(slug)
}

pub fn repo_name(repo: &str) -> &str {
    repo.rsplit('/').next().unwrap_or(repo)
}

pub fn same_repo(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Every repo a base could be of, by name. GitHub's own casing is kept: a base
/// clones to `~/dray/<name>`, where a task looks for it under that spelling.
pub fn repos<'a>(projects: impl Iterator<Item = Option<&'a str>>, bases: &'a [BoatBase]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for slug in projects
        .filter_map(github_slug)
        .chain(bases.iter().map(|b| b.repo.as_str()))
    {
        if !out.iter().any(|r| same_repo(r, slug)) {
            out.push(slug.into());
        }
    }
    out.sort_by_key(|r| repo_name(r).to_lowercase());
    out
}

pub const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// A new schedule starts at 03:00 on a Monday, the quiet end of the week.
pub const AUTO_START: AutoRebuild = AutoRebuild {
    every: Every::Daily,
    day: 0,
    minute: 3 * 60,
};

/// `auto`'s day and time in one zone as another's, measured on `now`'s week, so
/// a time crossing midnight moves the day with it.
fn moved<A: TimeZone, B: TimeZone>(auto: AutoRebuild, now: DateTime<A>, to: &B) -> AutoRebuild {
    let today = now.date_naive();
    let monday = today - Days::new(u64::from(today.weekday().num_days_from_monday()));
    let day = monday + Days::new(u64::from(auto.day));
    let minute = u32::from(auto.minute);
    let at = day.and_hms_opt(minute / 60, minute % 60, 0).unwrap_or_default();
    // An hour a clock change skips is read an hour on, as a browser reads it.
    let at = now
        .timezone()
        .from_local_datetime(&at)
        .earliest()
        .or_else(|| {
            now.timezone()
                .from_local_datetime(&(at + chrono::Duration::hours(1)))
                .earliest()
        })
        .unwrap_or(now);
    let there = at.with_timezone(to);
    AutoRebuild {
        every: auto.every,
        day: there.weekday().num_days_from_monday() as u8,
        minute: (there.hour() * 60 + there.minute()) as u16,
    }
}

/// The reader's local schedule as the server keeps it.
pub fn auto_to_utc<Z: TimeZone>(local: AutoRebuild, now: DateTime<Z>) -> AutoRebuild {
    moved(local, now, &Utc)
}

/// The server's schedule in the reader's own day and time.
pub fn auto_to_local<Z: TimeZone>(utc: AutoRebuild, now: DateTime<Utc>, zone: &Z) -> AutoRebuild {
    moved(utc, now, zone)
}

pub fn clock_time(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// A local schedule as a base's row says it: "Daily 03:00", "Mon 03:00".
pub fn auto_label(local: AutoRebuild) -> String {
    let day = match local.every {
        Every::Daily => "Daily",
        Every::Weekly => &DAYS[usize::from(local.day).min(6)][..3],
    };
    format!("{day} {}", clock_time(local.minute))
}

/// `KEY=value` lines out of a pasted `.env`: comments, `export ` and one pair
/// of matching quotes dropped. Later lines win, in the first one's place.
pub fn parse_dotenv(text: &str) -> Vec<EnvEdit> {
    let mut out: Vec<EnvEdit> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        let line = line
            .strip_prefix("export")
            .filter(|rest| rest.starts_with(char::is_whitespace))
            .map_or(line, str::trim_start);
        if line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) || !name.chars().all(word) {
            continue;
        }
        let value = value.trim();
        let quoted = ['"', '\'']
            .iter()
            .find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q));
        let value = quoted.unwrap_or_else(|| uncommented(value)).to_string();
        match out.iter_mut().find(|v| v.name == name) {
            Some(had) => had.value = Some(value),
            None => out.push(EnvEdit {
                name: name.into(),
                value: Some(value),
            }),
        }
    }
    out
}

/// `value` up to a ` #` comment.
fn uncommented(value: &str) -> &str {
    let at = value
        .char_indices()
        .find(|(i, c)| *c == '#' && value[..*i].ends_with(char::is_whitespace));
    at.map_or(value, |(i, _)| value[..i].trim_end())
}

/// The setup page's starting point: what is saved, with what the checkout says
/// in whatever nothing saved yet. Beside it, which fields the checkout filled.
pub fn with_detected(saved: Option<&BaseSetup>, found: Option<&Detected>) -> (Setup, HashSet<String>) {
    let mut marks = HashSet::new();
    let mut pick = |key: String, mine: &str, theirs: Option<&String>| {
        if !mine.is_empty() {
            return mine.to_string();
        }
        let theirs = theirs.cloned().unwrap_or_default();
        if !theirs.is_empty() {
            marks.insert(key);
        }
        theirs
    };
    let mut apps = saved.map(|s| s.apps.clone()).unwrap_or_default();
    for app in found.iter().flat_map(|f| &f.apps) {
        let full = |s: &Option<String>| s.as_deref().is_some_and(|s| !s.is_empty());
        let at = apps.iter().position(|a| a.path == app.path).unwrap_or_else(|| {
            apps.push(BaseApp {
                name: app.name.clone(),
                path: app.path.clone(),
                enabled: full(&app.build) || full(&app.test),
                ..BaseApp::default()
            });
            apps.len() - 1
        });
        let have = &mut apps[at];
        have.build = pick(format!("{}:build", app.path), &have.build, app.build.as_ref());
        have.test = pick(format!("{}:test", app.path), &have.test, app.test.as_ref());
    }
    let mut env: Vec<EnvEdit> = saved
        .iter()
        .flat_map(|s| &s.env)
        .map(|name| EnvEdit {
            name: name.clone(),
            value: None,
        })
        .collect();
    // A name the repo's env example lists and nothing saved, its value left to fill.
    for name in found.iter().flat_map(|f| &f.env) {
        if !env.iter().any(|e| e.name == *name) {
            env.push(EnvEdit {
                name: name.clone(),
                value: Some(String::new()),
            });
        }
    }
    let text = |f: fn(&BaseSetup) -> &String| saved.map(|s| f(s).as_str()).unwrap_or_default();
    let setup = Setup {
        branch: text(|s| &s.branch).into(),
        runtime: pick(
            "runtime".into(),
            text(|s| &s.runtime),
            found.and_then(|f| f.runtime.as_ref()),
        ),
        install: pick(
            "install".into(),
            text(|s| &s.install),
            found.and_then(|f| f.install.as_ref()),
        ),
        workspace: saved
            .and_then(|s| s.workspace.clone())
            .or_else(|| found.and_then(|f| f.workspace.clone())),
        apps,
        env,
    };
    (setup, marks)
}

/// Fix on a base's failed app (`lib/baseFix.ts`): what the task it starts is told.
pub struct BaseFix<'a> {
    pub repo: &'a str,
    pub app: (&'a str, &'a str, &'a str),
    pub error: &'a str,
    /// The server kept the build's whole output, which `dray sandbox base log` prints.
    pub log: bool,
    /// The machine holding the base, `None` for the one the task runs on.
    pub machine: Option<&'a str>,
}

/// The task's brief: the app, its build and the error, and how to mend the base
/// with `dray sandbox` rather than leave a note for the reader.
pub fn base_fix_prompt(fix: &BaseFix) -> String {
    let sandbox = match fix.machine {
        Some(machine) => format!("dray sandbox --machine {}", serde_json::Value::from(machine)),
        None => "dray sandbox".into(),
    };
    let (name, path, build) = fix.app;
    let repo = fix.repo;
    let place = if path == "." { "the repo's root" } else { path };
    let error = fix.error.trim();
    let log = if fix.log {
        format!(
            "Those are the lines naming the error. The build's whole output: `{sandbox} base log {repo} --app {path}`\n\n"
        )
    } else {
        String::new()
    };
    format!(
        "{name} ({place}) failed to build in the Boat sandbox base for {repo}.\n\n\
         Its build command: `{build}`\n\n\
         The error from the base build:\n```\n{error}\n```\n\n{log}\
         Work out what the base is missing, a system package, a setup step or a wrong command, and fix the base's setup with `{sandbox} base set {repo} …`; `{sandbox} base show {repo}` shows it. A system package goes in --install, before the project's own install. Then rebuild with `{sandbox} base build {repo} --no-wait` and follow it with `{sandbox} base wait {repo} --max-minutes 1` until it ends, again until {name} builds. Change the project's own code only where the build itself is broken, and say so."
    )
}

/// `boat_base_reveal`'s reply.
pub type Values = BTreeMap<String, String>;

#[cfg(test)]
mod tests;
