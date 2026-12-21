//! Brings sessions the reader ran in Claude Code, Codex, pi, omp, Grok, fx,
//! OpenCode and Antigravity into Dray (#2294, #2319, #2320, #2322, #2321), so
//! they carry on here.
//!
//! An import is an ordinary session: its log is the native transcript mapped
//! onto Dray's events, and its index row points at the agent's own session, so
//! the next send resumes it — `claude --resume`, Codex `thread/resume`, pi's
//! `--session <file>`, omp's `--session-id`, grok's, fx's, OpenCode's and
//! Antigravity's `session/resume`. The Dray id *is* the native id where the native id is a
//! UUID; fx's and OpenCode's ride `threadId`. Either way a second import is a
//! no-op: an id already on the index, or already some session's
//! `claudeId`/`threadId`, is never offered.

mod antigravity;
mod carry;
mod claude;
mod codex;
mod fx;
mod grok;
mod opencode;
mod pi;

pub use carry::{import_pack, import_read, import_receive, import_unpack, ImportPack};

use crate::events::{now_rfc3339, AgentEvent, AgentEventPayload, ToolResult, TurnStatus};
use crate::harness::Harness;
use crate::models::{Effort, ModelId};
use crate::projects::Project;
use crate::store::SessionIndexItem;
use crate::Fail;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use ts_rs::TS;

/// The whole project list, after an import attached some.
pub const PROJECTS_CHANGED: &str = "projects_changed";

/// Only the newest this many per agent per project: an import is a way to
/// carry on, not an archive of everything ever run.
const PER_AGENT: usize = 20;

/// One native session, read as far as listing it needs.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    pub harness: Harness,
    pub id: String,
    pub path: PathBuf,
    pub cwd: String,
    pub modified: SystemTime,
}

/// One native transcript mapped onto Dray's vocabulary.
#[derive(Debug, Default)]
pub(crate) struct Converted {
    /// Each with the native timestamp where the line carried one.
    pub events: Vec<(Option<String>, AgentEventPayload)>,
    pub title: Option<String>,
    pub first_prompt: Option<String>,
    pub created: Option<String>,
    pub model: Option<String>,
    /// As the agent spelled it, where it records one.
    pub effort: Option<String>,
    pub fast: bool,
    pub branch: Option<String>,
}

/// Builds a transcript turn by turn: a prompt opens one and closes the last.
#[derive(Default)]
pub(crate) struct Transcript {
    out: Converted,
    open: bool,
    /// How the open turn ended, where the transcript said: an error's own
    /// sentence, or `None` for a turn that ran to its end.
    failed: Option<Option<String>>,
}

impl Transcript {
    pub fn prompt(&mut self, ts: Option<String>, text: String) {
        let text = without_device_tag(&text);
        self.close(ts.clone());
        if self.out.first_prompt.is_none() {
            self.out.first_prompt = Some(text.clone());
        }
        if self.out.created.is_none() {
            self.out.created = ts.clone();
        }
        self.out.events.push((ts, user_message(text)));
        self.open = true;
    }

    /// Anything the agent did. Dropped before the first prompt, where a
    /// transcript has nothing to hang it on.
    pub fn push(&mut self, ts: Option<String>, payload: AgentEventPayload) {
        if self.open {
            self.out.events.push((ts, payload));
        }
    }

    pub fn text(&mut self, ts: Option<String>, text: String) {
        if !text.trim().is_empty() {
            self.push(ts, AgentEventPayload::AssistantText { block: None, text });
        }
    }

    pub fn reasoning(&mut self, ts: Option<String>, text: String) {
        if !text.trim().is_empty() {
            self.push(ts, AgentEventPayload::Reasoning { block: None, text, encrypted: false });
        }
    }

    pub fn result(&mut self, ts: Option<String>, call_id: String, text: String, is_error: bool, structured: Option<serde_json::Value>) {
        let result = ToolResult { text, is_error, structured, exit_code: None, duration_ms: None, images: vec![] };
        self.push(ts, AgentEventPayload::ToolCallCompleted { call_id, result });
    }

    /// A command's result, failed where its exit code says so.
    pub fn command_result(&mut self, ts: Option<String>, call_id: String, text: String, exit_code: Option<i32>) {
        let is_error = exit_code.is_some_and(|c| c != 0);
        let result = ToolResult { text, is_error, structured: None, exit_code, duration_ms: None, images: vec![] };
        self.push(ts, AgentEventPayload::ToolCallCompleted { call_id, result });
    }

    /// Marks the open turn failed, with the agent's own sentence where it gave one.
    pub fn failed(&mut self, error: Option<String>) {
        if self.open {
            self.failed = Some(error.filter(|e| !e.trim().is_empty()));
        }
    }

    fn close(&mut self, ts: Option<String>) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        if let Some(error) = self.failed.take() {
            self.out.events.push((
                ts,
                AgentEventPayload::TurnCompleted {
                    status: TurnStatus::Error,
                    stop_reason: Some("error".into()),
                    final_text: error,
                    usage: None,
                    duration_ms: None,
                    head: None,
                    auth_failed: false,
                },
            ));
            return;
        }
        let final_text = self.out.events.iter().rev().find_map(|(_, p)| match p {
            AgentEventPayload::AssistantText { text, .. } => Some(text.clone()),
            AgentEventPayload::UserMessage { .. } => Some(String::new()),
            _ => None,
        });
        self.out.events.push((
            ts,
            AgentEventPayload::TurnCompleted {
                status: TurnStatus::Success,
                stop_reason: None,
                final_text: final_text.filter(|t| !t.is_empty()),
                usage: None,
                duration_ms: None,
                head: None,
                auth_failed: false,
            },
        ));
    }

    pub fn finish(mut self) -> Converted {
        let last = self.out.events.last().and_then(|(ts, _)| ts.clone());
        self.close(last);
        self.out
    }

    pub fn meta(&mut self) -> &mut Converted {
        &mut self.out
    }
}

/// A prompt Dray once sent reaches the agent with its device tag after it
/// (`session::Origin::tag`), which Dray never logs, so it is dropped here too.
fn without_device_tag(text: &str) -> String {
    let text = text.trim_end();
    match text.rsplit_once('\n') {
        Some((before, last)) if last.starts_with("[sent from ") && last.ends_with(']') => before.trim_end().to_string(),
        None if text.starts_with("[sent from ") && text.ends_with(']') => String::new(),
        _ => text.to_string(),
    }
}

fn user_message(text: String) -> AgentEventPayload {
    AgentEventPayload::UserMessage {
        text,
        images: vec![],
        issues: vec![],
        baseline: None,
        queued: false,
        from: None,
        cwd: None,
        kickoff: false,
        reply_to: None,
    }
}

/// Where each agent keeps its sessions, honouring each CLI's own override.
#[derive(Debug, Clone)]
pub(crate) struct Roots {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub pi: PathBuf,
    pub omp: PathBuf,
    pub grok: PathBuf,
    pub fx: PathBuf,
    /// agy's home, holding `conversations/` and `brain/`.
    pub antigravity: PathBuf,
}

impl Roots {
    async fn here() -> Result<Self> {
        let home = std::env::home_dir().context("no home directory")?;
        let env = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let pi_agent = env("PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".pi").join("agent"));
        Ok(Self {
            claude: env("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")).join("projects"),
            codex: env("CODEX_HOME").unwrap_or_else(|| home.join(".codex")).join("sessions"),
            pi: env("PI_CODING_AGENT_SESSION_DIR").unwrap_or_else(|| pi_agent.join("sessions")),
            omp: home.join(".omp").join("agent").join("sessions"),
            grok: env("GROK_HOME").unwrap_or_else(|| home.join(".grok")).join("sessions"),
            fx: home.join(".fx").join("sessions").join("v2"),
            antigravity: home.join(".gemini").join("antigravity-cli"),
        })
    }
}

/// Every native session on this machine, newest first, bar the ones Dray
/// itself started: those sit in the same stores and are no one's to import.
/// Only agents the machine they land on reads ([`Known::lands`]).
async fn scan_all(roots: Roots, known: Known) -> Result<(Vec<Found>, Known)> {
    let opencode = async {
        if known.lands(Harness::OpenCode) && opencode::available().await { opencode::scan().await } else { Vec::new() }
    };
    // Dray's own Antigravity conversations are listed too, and dropped below
    // by their `threadId`.
    let agy = async {
        if known.lands(Harness::Antigravity) && antigravity::available().await { antigravity::listed().await } else { Vec::new() }
    };
    let (opencode, agy) = tokio::join!(opencode, agy);
    tokio::task::spawn_blocking(move || {
        let mut found = scan_files(&roots);
        found.extend(opencode);
        found.extend(antigravity::scan(&roots.antigravity, &agy));
        found.retain(|f| !known.dray.contains(&f.id) && known.lands(f.harness));
        found.sort_by(|a, b| b.modified.cmp(&a.modified));
        (found, known)
    })
    .await
    .context("the scan stopped")
}

/// Every session the agents keep in files of their own.
fn scan_files(roots: &Roots) -> Vec<Found> {
    let mut found = Vec::new();
    found.extend(claude::scan(&roots.claude));
    found.extend(codex::scan(&roots.codex));
    found.extend(pi::scan(&roots.pi, Harness::Pi));
    // Dray's own omp sessions live in its own folder, never here.
    found.extend(pi::scan(&roots.omp, Harness::Omp));
    // Dray's own grok sessions sit here too, under their Dray ids.
    found.extend(grok::scan(&roots.grok));
    found.extend(fx::scan(&roots.fx));
    found
}

/// `export` is OpenCode's, which it answers through its server, not a file.
fn convert(found: &Found, export: Option<serde_json::Value>) -> Result<Converted> {
    match found.harness {
        Harness::ClaudeCode => claude::convert(&found.path),
        Harness::Codex => codex::convert(&found.path),
        Harness::Antigravity => antigravity::convert(&found.path),
        Harness::Grok => grok::convert(&found.path),
        Harness::Fx => fx::convert(&found.path),
        Harness::OpenCode => opencode::convert(&export.context("no OpenCode export")?),
        harness => pi::convert(&found.path, harness),
    }
}

/// Every id a session already in Dray answers to, settled ones included,
/// split by whether an import brought it. Also the wire shape another
/// machine's ids cross in, for an import landing there.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Known {
    dray: HashSet<String>,
    imported: HashSet<String>,
    /// The agents the machine's import reads, by [`carry`]'s wire names, so
    /// another machine packs nothing it would refuse: a pack is read whole,
    /// and one name it cannot spell loses every session in it. A machine that
    /// sends none reads [`carry::UNLISTED`].
    #[serde(default)]
    agents: Option<HashSet<String>>,
}

impl Known {
    /// Whether the machine the import lands on reads `harness`'s sessions.
    fn lands(&self, harness: Harness) -> bool {
        match &self.agents {
            None => true,
            Some(agents) => carry::wire_name(harness).is_some_and(|name| agents.contains(name)),
        }
    }
}

async fn known_ids() -> Result<Known> {
    // OpenCode's sessions land only through an OpenCode here to take them in.
    let opencode = opencode::available().await;
    let agents = carry::AGENTS.iter().filter(|a| opencode || **a != "opencode").map(|a| a.to_string()).collect();
    let mut known = Known { agents: Some(agents), ..Known::default() };
    for item in crate::store::read_index().await? {
        let set = if item.imported { &mut known.imported } else { &mut known.dray };
        set.extend(item.claude_id);
        set.extend(item.thread_id);
        set.insert(item.session_id);
    }
    Ok(known)
}

/// What to leave out when importing onto `onto`, another machine: this one's
/// own sessions still, but only what `onto` already imported, since this
/// machine's imports are not there.
async fn known_for(onto: Option<Known>) -> Result<Known> {
    Ok(landing_on(known_ids().await?, onto))
}

/// `here`'s ids joined with `onto`'s, offering only what `onto` lands.
fn landing_on(mut here: Known, onto: Option<Known>) -> Known {
    match onto {
        Some(onto) => {
            here.dray.extend(onto.dray);
            here.imported = onto.imported;
            here.agents = Some(onto.agents.unwrap_or_else(|| carry::UNLISTED.iter().map(|a| a.to_string()).collect()));
        }
        None => here.agents = None,
    }
    here
}

/// This machine's ids, for a scan on another machine importing onto this one.
pub async fn import_known() -> Result<Known, Fail> {
    Ok(known_ids().await?)
}

/// [`group`], less what an earlier import brought: those still count toward
/// the newest 20, so an import never reaches past them to older sessions.
fn offered(found: Vec<Found>, known: &Known) -> BTreeMap<String, Vec<Found>> {
    let mut groups = group(found);
    for sessions in groups.values_mut() {
        sessions.retain(|f| !known.imported.contains(&f.id));
    }
    groups.retain(|_, sessions| !sessions.is_empty());
    groups
}

/// The project a session's cwd belongs to, a worktree's being its repo. None
/// for a folder gone from disk, which no resume could run in.
fn place(cwd: &str) -> Option<String> {
    let cwd = dunce::canonicalize(cwd).ok()?;
    if !cwd.is_dir() {
        return None;
    }
    let cwd = cwd.to_string_lossy().into_owned();
    Some(crate::store::worktree_root_of(&cwd).map(str::to_string).unwrap_or(cwd))
}

/// The newest [`PER_AGENT`] per agent per project, keyed by project.
fn group(found: Vec<Found>) -> BTreeMap<String, Vec<Found>> {
    let mut groups: BTreeMap<String, Vec<Found>> = BTreeMap::new();
    let mut counts: std::collections::HashMap<(String, Harness), usize> = Default::default();
    for f in found {
        let Some(project) = place(&f.cwd) else { continue };
        let count = counts.entry((project.clone(), f.harness)).or_default();
        if *count >= PER_AGENT {
            continue;
        }
        *count += 1;
        groups.entry(project).or_default().push(f);
    }
    groups
}

/// One project the reader can bring sessions in from.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct ImportProject {
    pub path: String,
    pub name: String,
    /// Already a project in Dray.
    pub attached: bool,
    pub agents: Vec<ImportCount>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct ImportCount {
    pub harness: Harness,
    pub count: u32,
}

/// What [`import_sessions`] answers.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub imported: u32,
    /// The project list after any were added.
    pub projects: Vec<Project>,
    /// Projects from another machine with no folder here to land in.
    pub missing: Vec<String>,
}

/// The projects holding sessions not yet in Dray, the most recently active
/// first, each with how many sessions per agent an import would bring.
/// `onto` is another machine's [`import_known`], where the import lands there.
pub async fn import_scan(onto: Option<Known>) -> Result<Vec<ImportProject>, Fail> {
    let roots = Roots::here().await?;
    let known = known_for(onto).await?;
    let attached: HashSet<String> =
        crate::projects::read_projects().await.unwrap_or_default().into_iter().map(|p| p.path).collect();
    let (found, known) = scan_all(roots, known).await?;
    let groups = offered(found, &known);

    let mut projects: Vec<(SystemTime, ImportProject)> = groups
        .into_iter()
        .map(|(path, sessions)| {
            let newest = sessions.iter().map(|f| f.modified).max().unwrap_or(SystemTime::UNIX_EPOCH);
            let mut counts: Vec<ImportCount> = Vec::new();
            for f in &sessions {
                match counts.iter_mut().find(|c| c.harness == f.harness) {
                    Some(c) => c.count += 1,
                    None => counts.push(ImportCount { harness: f.harness, count: 1 }),
                }
            }
            let project = ImportProject {
                name: crate::projects::basename(&path),
                attached: attached.contains(&path),
                path,
                agents: counts,
            };
            (newest, project)
        })
        .collect();
    projects.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(projects.into_iter().map(|(_, p)| p).collect())
}

/// Imports the sessions [`import_scan`] lists for `projects`, attaching each
/// project not yet in Dray. Sessions already imported are skipped, so running
/// it twice brings nothing the second time.
pub async fn import_sessions(projects: Vec<String>, sink: crate::sink::Sink) -> Result<ImportResult, Fail> {
    let _importing = IMPORTING.lock().await;
    let picked = pick(projects, Roots::here().await?, known_ids().await?).await?;
    Ok(import_found(picked, Vec::new(), false, &sink).await?)
}

/// One import at a time, so two cannot both pass the check for an id.
static IMPORTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A session to import and the project it lands in.
type Picked = (String, Found);

/// What [`import_scan`] offers in `projects`, newest first.
async fn pick(projects: Vec<String>, roots: Roots, known: Known) -> Result<Vec<Picked>> {
    let wanted: HashSet<String> = projects.into_iter().collect();
    let (found, known) = scan_all(roots, known).await?;
    let mut picked: Vec<Picked> = offered(found, &known)
        .into_iter()
        .filter(|(path, _)| wanted.contains(path))
        .flat_map(|(path, sessions)| sessions.into_iter().map(move |f| (path.clone(), f)))
        .collect();
    picked.sort_by(|a, b| b.1.modified.cmp(&a.1.modified));
    Ok(picked)
}

/// Converts and writes each of `picked`, attaches their projects and tells
/// every client. A session that fails to convert is skipped, not fatal.
/// `carried` sessions came from another machine, where Dray may hold the same
/// session under its native id, so here each takes an id of its own: the app
/// routes a session by its id, and two machines answering to one sent every
/// message to whichever it noted first. An fx session always does, since fx's
/// ids are no UUIDs and parts of the app read a UUID as a session's id.
async fn import_found(picked: Vec<Picked>, missing: Vec<String>, carried: bool, sink: &crate::sink::Sink) -> Result<ImportResult> {
    // Newest first on screen: each is stamped a second older than the one
    // before, all of it now, so none reads as set aside for its age.
    let now = chrono::Utc::now();
    let mut items = Vec::new();
    let mut projects_seen = Vec::new();
    for (rank, (project, found)) in picked.into_iter().enumerate() {
        let path = found.path.clone();
        let export = match found.harness {
            Harness::OpenCode => match opencode::export(&found).await {
                Ok(export) => Some(export),
                Err(e) => {
                    eprintln!("[import] skipped OpenCode session {}: {e:#}", found.id);
                    continue;
                }
            },
            _ => None,
        };
        let converted = match tokio::task::spawn_blocking(move || convert(&found, export).map(|c| (found, c))).await {
            Ok(Ok(pair)) => pair,
            Ok(Err(e)) => {
                eprintln!("[import] skipped {}: {e:#}", path.display());
                continue;
            }
            Err(e) => {
                eprintln!("[import] skipped {}: {e}", path.display());
                continue;
            }
        };
        let (found, converted) = converted;
        if converted.first_prompt.is_none() {
            continue;
        }
        let modified = (now - chrono::Duration::seconds(rank as i64)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        // Dray ids are UUIDs, which fx's and OpenCode's are not.
        let dray_id = if carried || matches!(found.harness, Harness::Fx | Harness::OpenCode) {
            uuid::Uuid::now_v7().to_string()
        } else {
            found.id.clone()
        };
        match write_one(&found, &dray_id, &converted, &project, modified).await {
            Ok(item) => {
                if !projects_seen.contains(&project) {
                    projects_seen.push(project);
                }
                items.push(item);
            }
            Err(e) => eprintln!("[import] could not import {}: {e:#}", found.path.display()),
        }
    }

    let items = crate::store::append_session_index_items(items).await?;
    // Only the new ones: attaching one already here marks it last picked,
    // which moves the project the app opens on.
    let attached: HashSet<String> =
        crate::projects::read_projects().await.unwrap_or_default().into_iter().map(|p| p.path).collect();
    for project in projects_seen.iter().filter(|p| !attached.contains(*p)) {
        if let Err(e) = crate::projects::add_project(project).await {
            eprintln!("[import] could not attach {project}: {e:?}");
        }
    }
    if !items.is_empty() {
        crate::analytics::feature_used("import_sessions");
    }
    let projects = crate::projects::list_projects().await?;
    // Every client's picker, onboarding's included, which holds no answer.
    sink.emit(PROJECTS_CHANGED, &projects).ok();
    for item in &items {
        sink.emit(crate::orchestration::SESSION_CREATED, item).ok();
    }
    Ok(ImportResult { imported: items.len() as u32, projects, missing })
}

/// Writes one session's log and resume handle, answering its index row.
async fn write_one(
    found: &Found,
    dray_id: &str,
    converted: &Converted,
    project: &str,
    modified: String,
) -> Result<SessionIndexItem> {
    let id = &dray_id.to_string();
    let cwd = crate::platform::canonicalize(&found.cwd).await?.to_string_lossy().into_owned();
    // Codex names a model by the argument its CLI takes, which only Codex's
    // own list, newer than any table here, can turn into Dray's id.
    let recorded = converted.effort.as_deref().and_then(Effort::from_arg);
    let (model, effort, fast) = match (found.harness, converted.model.as_deref()) {
        (Harness::Codex, Some(native)) => {
            let id = match crate::harness::codex::models::id_for_arg(native).await {
                Some(id) => id,
                None => model_for(found.harness, Some(native)),
            };
            // A turn at Codex's own default records none, and Dray's default
            // for Codex is its own, so that one is resolved here.
            let recorded = match recorded {
                Some(effort) => Some(effort),
                None => crate::harness::codex::models::cli_default_effort(native).await,
            };
            let effort = on_ladder(&id, recorded);
            (id, effort, false)
        }
        (Harness::Grok, native) => grok::model_of(native, converted.effort.as_deref()).await,
        (Harness::Fx, native) => (model_for(Harness::Fx, native), recorded, converted.fast),
        // OpenCode's variant is Dray's level where the names agree, and pi's
        // and omp's thinking level where it is one (`off` and `minimal` are not).
        (Harness::OpenCode | Harness::Pi | Harness::Omp, native) => (model_for(found.harness, native), recorded, false),
        // agy's level is any its model offers; the resume sends it only where
        // the conversation's options list it.
        (Harness::Antigravity, native) => (model_for(Harness::Antigravity, native), recorded, false),
        (harness, native) => {
            let id = model_for(harness, native);
            let effort = on_ladder(&id, recorded);
            (id, effort, false)
        }
    };
    // No worktree, even for a session that ran in one: a session's worktree is
    // one Dray made and removes with it, and this one is the reader's, which
    // another agent may still be working in.
    let mut item = SessionIndexItem::new(
        id,
        found.harness,
        &cwd,
        project,
        None,
        converted.branch.as_deref(),
        converted.first_prompt.as_deref().unwrap_or_default(),
        model,
        effort,
        Default::default(),
        fast,
        None,
    );
    if let Some(title) = converted.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        item.title = crate::store::title_from_prompt(title);
    }
    item.created = converted.created.clone().unwrap_or_else(now_rfc3339);
    item.modified = modified;
    item.imported = true;
    match found.harness {
        // The native id is the resume handle where the two differ, and what
        // keeps the next import from offering it again.
        Harness::ClaudeCode => item.claude_id = (found.id != *id).then(|| found.id.clone()),
        Harness::Pi | Harness::Omp => item.thread_id = (found.id != *id).then(|| found.id.clone()),
        // grok resumes by the Dray id. One carried from another machine is
        // filed under its native id, so its first send has grok fork that
        // into the Dray id, the way a Dray fork's first send does.
        Harness::Grok if found.id != *id => {
            item.thread_id = Some(found.id.clone());
            item.fork_from = Some(found.id.clone());
        }
        Harness::Grok => {}
        _ => item.thread_id = Some(found.id.clone()),
    }
    match found.harness {
        Harness::Pi => link_pi_session(&found.path, id).await?,
        Harness::Omp => link_omp_session(&found.path, &found.id, id).await?,
        _ => {}
    }

    let mut body = String::new();
    for (seq, (ts, payload)) in converted.events.iter().enumerate() {
        let mut event = AgentEvent::mint(id.clone(), found.harness, seq as u64, None, None, payload.clone());
        if let Some(ts) = ts {
            event.ts = ts.clone();
        }
        crate::secrets::mask(&mut event);
        body.push_str(&serde_json::to_string(&event)?);
        body.push('\n');
    }
    tokio::fs::write(crate::store::get_session_path(id).await?, body).await?;
    Ok(item)
}

/// pi resumes from the file Dray names for the session, so that name points
/// at pi's own file: the conversation goes on in it, where `pi --resume`
/// finds it too. A copy where a link can't be made.
async fn link_pi_session(source: &Path, id: &str) -> Result<()> {
    let target = crate::store::pi_session_file(id).await?;
    if let Some(dir) = target.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let _ = tokio::fs::remove_file(&target).await;
    #[cfg(unix)]
    if tokio::fs::symlink(source, &target).await.is_ok() {
        return Ok(());
    }
    tokio::fs::copy(source, &target).await.with_context(|| format!("could not copy {}", source.display()))?;
    Ok(())
}

/// omp opens a session by the id in its file, in the folder Dray names for the
/// session. Under its own id that is a link to omp's own file, so the
/// conversation goes on there; under a new one, a copy whose header says it.
async fn link_omp_session(source: &Path, native: &str, id: &str) -> Result<()> {
    let dir = crate::store::omp_session_dir(id).await?;
    let name = source.file_name().context("an omp session file has a name")?.to_string_lossy().replace(native, id);
    let target = dir.join(name);
    let _ = tokio::fs::remove_file(&target).await;
    if native == id {
        #[cfg(unix)]
        if tokio::fs::symlink(source, &target).await.is_ok() {
            return Ok(());
        }
        tokio::fs::copy(source, &target).await.with_context(|| format!("could not copy {}", source.display()))?;
        return Ok(());
    }
    let text = tokio::fs::read_to_string(source).await?;
    tokio::fs::write(&target, crate::store::rename_omp_session(&text, native, id)).await?;
    Ok(())
}

/// A recorded level the model's table row offers, or any level where the
/// table does not know the model, Codex's live list running ahead of it.
fn on_ladder(model: &ModelId, effort: Option<Effort>) -> Option<Effort> {
    effort.filter(|e| crate::models::find_model(model).is_none_or(|m| m.efforts.contains(e)))
}

/// The model to record: the one the session ran on where Dray spells it the
/// same, else the harness's default, which a resume moves it onto.

fn model_for(harness: Harness, native: Option<&str>) -> ModelId {
    let fallback = || crate::models::default_model_for(harness).unwrap_or_default();
    let Some(native) = native.filter(|m| !m.is_empty() && !m.starts_with('<')) else { return fallback() };
    match harness {
        Harness::ClaudeCode => ["fable", "opus", "sonnet", "haiku"]
            .into_iter()
            .find(|family| native.contains(family))
            .map(ModelId::new)
            .unwrap_or_else(fallback),
        Harness::Codex => crate::models::id_for_arg(native, harness)
            .or_else(|| crate::models::find_model(&ModelId::new(native)).map(|_| ModelId::new(native)))
            .unwrap_or_else(fallback),
        // pi, omp and OpenCode record `provider/model`, the spelling their
        // `--model` takes, and fx records the id its own model list carries.
        Harness::Pi | Harness::Omp | Harness::Fx | Harness::OpenCode => ModelId::new(native),
        // agy's model slug with its level taken off, the id its own list folds to.
        Harness::Antigravity => ModelId::new(native),
        _ => fallback(),
    }
}

/// Text of a content value that is either a string or an array of blocks
/// carrying `text`.
pub(crate) fn content_text(content: &serde_json::Value) -> String {
    match content {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(serde_json::Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Reads the head of a file line by line until `stop` says so, bounded so a
/// huge transcript costs a scan no more than its first lines.
pub(crate) fn read_head(path: &Path, mut stop: impl FnMut(&serde_json::Value) -> bool) -> Option<()> {
    use std::io::BufRead;
    const MAX_LINES: usize = 400;
    let file = std::fs::File::open(path).ok()?;
    for line in std::io::BufReader::new(file).lines().take(MAX_LINES) {
        let Ok(line) = line else { break };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if stop(&value) {
            break;
        }
    }
    Some(())
}

/// Every parseable line of a JSONL file.
pub(crate) fn read_lines(path: &Path) -> Result<Vec<serde_json::Value>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("could not read {}", path.display()))?;
    Ok(text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
}

pub(crate) fn modified(path: &Path) -> SystemTime {
    std::fs::metadata(path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Every `*.jsonl` under `dir`, `depth` folders down at most.
pub(crate) fn jsonl_files(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() && depth > 0 {
            out.extend(jsonl_files(&path, depth - 1));
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "jsonl") {
            out.push(path);
        }
    }
    out
}

#[cfg(test)]
mod tests;
