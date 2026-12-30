//! Reports from a bot's task on another machine (#958).
//!
//! A task's report goes to its parent from the task's own server, and a task
//! started with `--machine` runs on a server that usually cannot reach the
//! bot's: reach follows tokens, and the bot's server holds the task's, not the
//! other way round. So the task's server keeps each report, and the bot's
//! server, which made the task over its own link, collects and delivers it.
//!
//! Two files, one per side. `parent-reports.json` on the task's server holds
//! which tasks owe reports and the reports not yet collected;
//! `remote-tasks.json` on the bot's server holds which tasks to collect from.

use crate::store;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// One report waiting for the bot's server to collect it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// What an ack names. Time-ordered, so delivery keeps turn order.
    pub id: String,
    pub child: String,
    pub parent: String,
    /// The task's title when it reported, for the sender line.
    pub title: String,
    pub text: String,
}

/// Something the reader did to a task here whose bot runs on another machine
/// (merged its PR, settled it): the bot's digest entry, kept for that
/// machine's server to collect, since only it can tell the bot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptAct {
    /// What an ack names, as a report's does.
    pub id: String,
    /// The owed task it is collected with: `task` or the one above it.
    pub child: String,
    pub task: String,
    pub title: String,
    /// A clause naming who did what, "the user settled it".
    pub text: String,
    /// The PR number, where the act is a merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<u64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Outbox {
    /// Tasks whose parent is a bot's chat on another machine.
    #[serde(default)]
    owed: Vec<String>,
    #[serde(default)]
    pending: Vec<Report>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    acts: Vec<KeptAct>,
}

/// What a collect answers: the reports for the tasks asked about, and which of
/// them will never report again.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    pub reports: Vec<Report>,
    pub gone: Vec<String>,
    /// What this server knows of the tasks asked about and what they started,
    /// for the bot's server to judge their stalls (`stalls::TaskFacts`). Kept
    /// as values, so a fact one side cannot read costs that task, never the
    /// reports. Absent from a server older than #1259.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Vec<serde_json::Value>>,
    /// The reader's acts on those tasks, a settle among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acts: Vec<KeptAct>,
    /// Those tasks settled here: still owed, since an unsettle brings them
    /// back, so the bot's server keeps asking. A server older than this
    /// answers them `gone`, and they stop for good.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paused: Vec<String>,
    /// Those tasks' open asks for a secret, which the bot's machine answers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<crate::secrets::BotAsk>,
}

/// Both files are rewritten whole by more than one task.
static OUTBOX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn outbox_path() -> anyhow::Result<PathBuf> {
    Ok(store::get_home_app_dir().await?.join("parent-reports.json"))
}

async fn save_outbox(outbox: &Outbox) -> anyhow::Result<()> {
    store::write_atomic(&outbox_path().await?, serde_json::to_string_pretty(outbox)?).await
}

/// Marks `child` as a bot's task whose bot runs on another machine. Before it
/// spawns, so its system prompt already says its replies are relayed.
pub async fn owe(child: &str) -> anyhow::Result<()> {
    let _guard = OUTBOX.lock().await;
    let mut outbox: Outbox = store::read_json(&outbox_path().await?).await?;
    if !outbox.owed.iter().any(|c| c == child) {
        outbox.owed.push(child.to_string());
        save_outbox(&outbox).await?;
    }
    Ok(())
}

/// Whether `child` reports to a bot on another machine.
pub async fn owed(child: &str) -> bool {
    owed_tasks().await.iter().any(|c| c == child)
}

/// Every task here that reports to a bot on another machine.
pub async fn owed_tasks() -> Vec<String> {
    let Ok(path) = outbox_path().await else { return Vec::new() };
    let outbox: Outbox = store::read_json(&path).await.unwrap_or_default();
    outbox.owed
}

/// Stops `child` reporting to its bot, for a detach: its waiting reports and
/// acts go, and the bot's server, finding it no longer owed, stops collecting.
pub async fn disown(child: &str) -> anyhow::Result<()> {
    let _guard = OUTBOX.lock().await;
    let mut outbox: Outbox = store::read_json(&outbox_path().await?).await?;
    if outbox.disown(child) {
        save_outbox(&outbox).await?;
    }
    Ok(())
}

/// Whether `real`, a canonical path, is a video or picture a report waiting
/// here names, so `/file` serves it to the bot's server collecting the report
/// (#2265): `read_file` is the older route and answers pictures to 5 MB alone.
/// Widens nothing a token holder lacks, since `read_file` reads any file here.
pub async fn names_proof(real: &std::path::Path) -> bool {
    let Ok(path) = outbox_path().await else { return false };
    let outbox: Outbox = store::read_json(&path).await.unwrap_or_default();
    for report in &outbox.pending {
        for proof in proof_paths(&report.text, &report.id) {
            if crate::platform::canonicalize(proof.path).await.is_ok_and(|p| p == real) {
                return true;
            }
        }
    }
    false
}

/// Whether a kept report is Dray's own stall nudge (`send_nudge`), not
/// something the task wrote.
pub fn is_stall_nudge(text: &str) -> bool {
    text.starts_with("Stall nudge:")
}

/// How long a report waits for collecting. A bot's server that removed this
/// machine, or never came back, says nothing, so nothing else clears its share.
const KEEP_FOR: u64 = 7 * 24 * 60 * 60;

/// Holds a report until the bot's server collects it.
pub async fn keep(child: &str, parent: &str, title: &str, text: String) -> anyhow::Result<()> {
    let _guard = OUTBOX.lock().await;
    let mut outbox: Outbox = store::read_json(&outbox_path().await?).await?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    outbox.expire(now);
    outbox.pending.push(Report {
        id: uuid::Uuid::now_v7().to_string(),
        child: child.to_string(),
        parent: parent.to_string(),
        title: title.to_string(),
        text,
    });
    save_outbox(&outbox).await
}

/// Keeps an act on `task` for the bot's server, collected with `child`.
/// Answers its id, for [`drop_act`].
pub async fn keep_act(child: &str, task: &str, title: &str, text: String, merged: Option<u64>) -> anyhow::Result<String> {
    let _guard = OUTBOX.lock().await;
    let mut outbox: Outbox = store::read_json(&outbox_path().await?).await?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    outbox.expire(now);
    let id = uuid::Uuid::now_v7().to_string();
    outbox.acts.push(KeptAct {
        id: id.clone(),
        child: child.to_string(),
        task: task.to_string(),
        title: title.to_string(),
        text,
        merged,
    });
    save_outbox(&outbox).await?;
    Ok(id)
}

/// Takes back a kept act whose act then failed, where it is not collected yet.
pub async fn drop_act(id: &str) -> anyhow::Result<()> {
    let _guard = OUTBOX.lock().await;
    let mut outbox: Outbox = store::read_json(&outbox_path().await?).await?;
    let before = outbox.acts.len();
    outbox.acts.retain(|a| a.id != id);
    if outbox.acts.len() == before {
        return Ok(());
    }
    save_outbox(&outbox).await
}

/// The serve command `parent_reports`: drops the reports `ack` names and the
/// tasks `forget` names, whose bot chat was settled, then answers the reports
/// waiting for `children`.
pub async fn take(children: Vec<String>, ack: Vec<String>, forget: Vec<String>) -> Result<Taken, String> {
    let _guard = OUTBOX.lock().await;
    let path = outbox_path().await.map_err(|e| format!("{e:#}"))?;
    let mut outbox: Outbox = store::read_json(&path).await.map_err(|e| format!("{e:#}"))?;
    let (mut live, mut settled) = (Vec::new(), Vec::new());
    for child in &children {
        // A failed read fails the ask: read as no task, it was gone for good.
        match store::get_session_index_item(child).await.map_err(|e| format!("{e:#}"))? {
            Some(c) if c.archived => settled.push(child.clone()),
            Some(_) => live.push(child.clone()),
            None => {}
        }
    }
    let before = (outbox.owed.len(), outbox.pending.len(), outbox.acts.len());
    let mut taken = outbox.take(&children, &ack, &forget, &live, &settled);
    if (outbox.owed.len(), outbox.pending.len(), outbox.acts.len()) != before {
        save_outbox(&outbox).await.map_err(|e| format!("{e:#}"))?;
    }
    drop(_guard);
    taken.secrets = crate::secrets::asks_for(&children).await;
    #[cfg(any(feature = "serve", feature = "desktop"))]
    if !children.is_empty() {
        let owed: Vec<String> = live.into_iter().filter(|c| !taken.gone.contains(c)).collect();
        let facts = crate::stalls::facts_for(&owed).await;
        taken.facts = Some(facts.iter().filter_map(|f| serde_json::to_value(f).ok()).collect());
    }
    Ok(taken)
}

impl Outbox {
    /// A task missing here or never owed is `gone`, and its reports with it,
    /// so the asking server stops asking. `live` and `settled` are which of
    /// `children` this index holds unsettled and settled. A settled task stays
    /// owed and is answered `paused`: read as gone, an unsettle brought back a
    /// task whose reports nobody collected.
    fn take(&mut self, children: &[String], ack: &[String], forget: &[String], live: &[String], settled: &[String]) -> Taken {
        self.pending.retain(|r| !ack.contains(&r.id));
        self.acts.retain(|a| !ack.contains(&a.id) && !forget.contains(&a.child));
        self.owed.retain(|c| !forget.contains(c));
        self.pending.retain(|r| !forget.contains(&r.child));
        // Ahead of `gone`: a delete is one, and the bot has to hear of it.
        let acts = self.acts.iter().filter(|a| children.contains(&a.child)).cloned().collect();
        let here = |c: &String| live.contains(c) || settled.contains(c);
        let gone: Vec<String> = children.iter().filter(|c| !here(c) || !self.owed.contains(c)).cloned().collect();
        self.owed.retain(|c| !gone.contains(c));
        self.pending.retain(|r| !gone.contains(&r.child));
        // A stall nudge kept before its task settled is about a stall that
        // ended with the settle: handed over now, it told the bot of a task it
        // had just closed (#2369). A report the task wrote still goes.
        self.pending.retain(|r| !(settled.contains(&r.child) && is_stall_nudge(&r.text)));
        let paused = children.iter().filter(|c| settled.contains(c) && !gone.contains(c)).cloned().collect();
        let reports = self.pending.iter().filter(|r| children.contains(&r.child)).cloned().collect();
        Taken { reports, gone, facts: None, acts, secrets: Vec::new(), paused }
    }

    /// Answers whether anything went.
    fn disown(&mut self, child: &str) -> bool {
        let before = (self.owed.len(), self.pending.len(), self.acts.len());
        self.owed.retain(|c| c != child);
        self.pending.retain(|r| r.child != child);
        self.acts.retain(|a| a.child != child);
        (self.owed.len(), self.pending.len(), self.acts.len()) != before
    }

    /// Drops reports older than [`KEEP_FOR`], read off their v7 ids.
    fn expire(&mut self, now: u64) {
        let fresh = |id: &str| {
            let made = uuid::Uuid::parse_str(id).ok().and_then(|id| id.get_timestamp()).map(|t| t.to_unix().0);
            made.is_none_or(|made| now.saturating_sub(made) < KEEP_FOR)
        };
        self.pending.retain(|r| fresh(&r.id));
        self.acts.retain(|a| fresh(&a.id));
    }
}

/// What a bot chat's log holds once report `id` is in it: the delivering
/// message's `MessageSender::report`, as serde writes it.
fn report_mark(id: &str) -> String {
    format!("\"report\":\"{id}\"")
}

/// A video or picture a report names, and what its copy here is called.
#[derive(Debug, PartialEq)]
struct Proof<'a> {
    /// As the report writes it, which the copy's path replaces.
    path: &'a str,
    /// A file name in the chat's recordings folder.
    name: String,
}

/// What a report can name that the chat draws: a video, and a picture either
/// as a bare path, an `@` mention or a markdown image.
const PROOF_EXTS: [&str; 9] = [".mp4", ".m4v", ".mov", ".webm", ".png", ".jpg", ".jpeg", ".gif", ".webp"];

/// The videos and pictures report `id` names by absolute path, anywhere on
/// the task's machine: a recording, or a screenshot the task saved in its home.
///
/// A copy is named `<stem>-<hash>.<ext>`, the hash over the report and the far
/// path: a task re-shooting `/home/user/shot.png` each turn gets a new copy per
/// report, and a report delivered twice finds the copy it made. The stem keeps
/// only safe characters and never starts with `.`, so a copy stays inside
/// the chat's folder and a `.part` file is never taken for proof. `.jpeg`
/// lands as `.jpg`, the one spelling every client draws.
fn proof_paths<'a>(text: &'a str, id: &str) -> Vec<Proof<'a>> {
    use sha2::{Digest, Sha256};
    let mut found: Vec<Proof> = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || "\"'`()<>".contains(c)) {
        let Some(start) = token.find('/') else { continue };
        // `docs/a.png`, `./a.png` and `~/a.png` lean on a folder only the task
        // knows; `https://…` and `file://…` name no file on its machine.
        if token[..start].chars().any(|c| !"[]=:*,;@".contains(c)) || token[start..].starts_with("//") {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        let ends = PROOF_EXTS.iter().filter_map(|ext| lower.rfind(ext).map(|i| (i + ext.len(), *ext)));
        let Some((end, ext)) = ends.max_by_key(|(end, _)| *end) else { continue };
        // `a.png.bak` is another file.
        if end <= start || token[end..].chars().any(|c| c.is_alphanumeric() || "/_-".contains(c)) {
            continue;
        }
        let path = &token[start..end];
        let file = path.rsplit('/').next().unwrap_or_default();
        let stem = &file[..file.len() - ext.len()];
        if stem.is_empty() || stem.starts_with('.') || found.iter().any(|p| p.path == path) {
            continue;
        }
        let stem: String = stem
            .chars()
            .take(60)
            .map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' })
            .collect();
        let hash = Sha256::digest(format!("{id}\0{path}"));
        let hash: String = hash.iter().take(4).map(|b| format!("{b:02x}")).collect();
        let ext = if ext == ".jpeg" { ".jpg" } else { ext };
        found.push(Proof { path, name: format!("{stem}-{hash}{ext}") });
    }
    found
}

/// Where a tracked task's reports go this round, read off `items`, this index.
#[derive(Debug, PartialEq)]
enum Route {
    /// The nearest live session from the tracked parent up.
    To(String),
    /// Settled with nothing live above it: left alone, since an unsettle undoes it.
    Paused,
    /// Deleted: nothing here will take its reports again.
    Closed,
}

fn route(items: &[store::SessionIndexItem], parent: &str) -> Route {
    let Some(parent) = items.iter().find(|i| i.session_id == parent) else { return Route::Closed };
    match store::live_from_in(items, parent, None) {
        Some(to) => Route::To(to.session_id.clone()),
        None => Route::Paused,
    }
}

/// The bot's server's side: collecting from the machines its bots' tasks run on.
#[cfg(any(feature = "serve", feature = "desktop"))]
mod collect {
    use super::*;
    use crate::{events::MessageSender, machines, sink::Sink};
    use anyhow::Context;
    use serde_json::json;
    use std::{
        collections::HashMap,
        path::Path,
        sync::{
            atomic::{AtomicU64, Ordering},
            LazyLock, Mutex,
        },
        time::{Duration, Instant},
    };

    /// How often each machine with a task here is asked. A report is the bot's
    /// next move, so this is the wait the reader sees on top of the turn.
    const POLL: Duration = Duration::from_secs(10);
    /// The longest a machine that fails to answer — a stopped sandbox, a tunnel
    /// down — waits between asks. Also the longest a report finished during
    /// the outage waits once the link is back: at five minutes, a four-minute
    /// outage left the bot a further three behind.
    const BACKOFF_CAP: Duration = Duration::from_secs(30);
    /// How often a machine holding only settled tasks is asked, to notice one
    /// unsettled there. An unsettle sent from here wakes it at once.
    const PAUSED_POLL: Duration = Duration::from_secs(60);
    /// A proof video is short; a copy taking longer is holding up the report.
    const VIDEO_FETCH: Duration = Duration::from_secs(120);
    const MAX_FILES: usize = 3;
    const CHAT_BUDGET: u64 = 1 << 30;

    /// A task on another machine whose reports belong to a bot chat here.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Remote {
        /// The machine's id in `servers.json`, which a rename leaves alone.
        pub machine: String,
        pub child: String,
        pub parent: String,
        /// Settled on its machine: still asked about, slower, and left out of
        /// what counts the machine as holding a task.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub paused: bool,
        /// The `identity` of the server that last answered holding it: only
        /// that server may call it gone. Absent until the first such answer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub server: Option<String>,
    }

    static TRACKED: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Reports this process handed to a bot chat that its log does not hold
    /// yet, with the chat and how long its log was before: queued behind the
    /// bot's turn, a prompt lives in memory alone, so it is never handed twice
    /// here and acked only once logged. A restart empties this and that queue
    /// alike, so a report in neither is handed again.
    static HANDED: LazyLock<Mutex<HashMap<String, (String, u64)>>> = LazyLock::new(Default::default);

    async fn tracked_path() -> anyhow::Result<PathBuf> {
        Ok(store::get_home_app_dir().await?.join("remote-tasks.json"))
    }

    async fn try_load() -> anyhow::Result<Vec<Remote>> {
        store::read_json(&tracked_path().await?).await
    }

    /// For reading alone: a writer takes [`try_load`], or a failed read is
    /// saved over every task's row.
    async fn load() -> Vec<Remote> {
        try_load().await.unwrap_or_else(|e| {
            eprintln!("[remote reports err] {e:#}");
            Vec::new()
        })
    }

    /// Starts collecting `child`'s reports from `machine` for `parent`.
    pub async fn track(machine: &str, child: &str, parent: &str) -> anyhow::Result<()> {
        let _guard = TRACKED.lock().await;
        let mut list = try_load().await?;
        let before = sharing(&list);
        list.retain(|r| r.child != child);
        list.push(Remote { machine: machine.into(), child: child.into(), parent: parent.into(), paused: false, server: None });
        store::write_atomic(&tracked_path().await?, serde_json::to_string_pretty(&list)?).await?;
        // A machine holding a bot's task is relayed to clients (#1660).
        if sharing(&list) != before {
            tokio::spawn(machines::announce_sharing());
        }
        Ok(())
    }

    /// The machines `list` shares with clients: those holding an unsettled
    /// task. Paused rows alone keep no machine shared.
    fn sharing(list: &[Remote]) -> std::collections::HashSet<String> {
        list.iter().filter(|r| !r.paused).map(|r| r.machine.clone()).collect()
    }

    /// Moves the tasks tracked under `from`, a bot's task about to be deleted,
    /// to `to`, the nearest live session above it: once `from` is gone the
    /// collector would read their parent as closed and drop their reports.
    /// Answers the tasks moved, for [`reparent`] to put back if the delete fails.
    pub async fn retarget(from: &str, to: &str) -> anyhow::Result<Vec<String>> {
        let _guard = TRACKED.lock().await;
        let mut list = try_load().await?;
        let moved: Vec<String> = list.iter().filter(|r| r.parent == from).map(|r| r.child.clone()).collect();
        if moved.is_empty() {
            return Ok(moved);
        }
        for r in list.iter_mut().filter(|r| r.parent == from) {
            r.parent = to.to_string();
        }
        store::write_atomic(&tracked_path().await?, serde_json::to_string_pretty(&list)?).await?;
        Ok(moved)
    }

    /// Tracks `children` under `parent` again.
    pub async fn reparent(children: &[String], parent: &str) -> anyhow::Result<()> {
        let _guard = TRACKED.lock().await;
        let mut list = try_load().await?;
        for r in list.iter_mut().filter(|r| children.contains(&r.child)) {
            r.parent = parent.to_string();
        }
        store::write_atomic(&tracked_path().await?, serde_json::to_string_pretty(&list)?).await
    }

    /// Every machine an unsettled task here is tracked on, by id.
    pub async fn tracked_machines() -> std::collections::HashSet<String> {
        sharing(&load().await)
    }

    /// Every settled task still tracked on another machine.
    pub async fn settled_tasks() -> Vec<crate::stalls::SettledTask> {
        load()
            .await
            .into_iter()
            .filter(|r| r.paused)
            .map(|r| crate::stalls::SettledTask { machine: r.machine, task: r.child, parent: r.parent })
            .collect()
    }

    /// The machine a bot's task here was started on, for a verb that must
    /// reach it while that machine does not answer.
    pub async fn machine_of(child: &str) -> Option<String> {
        load().await.into_iter().find(|r| r.child == child).map(|r| r.machine)
    }

    /// The unsettled tasks on other machines tracked under any of `parents`.
    pub async fn tracked_under(parents: &[String]) -> Vec<String> {
        load().await.into_iter().filter(|r| !r.paused && parents.contains(&r.parent)).map(|r| r.child).collect()
    }

    /// Counts every [`unpause`]; a poll notes it before asking.
    static WAKES: AtomicU64 = AtomicU64::new(0);
    /// The count at each task's latest [`unpause`].
    static WOKEN: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);

    /// Asks after `child` on the next round again, for an unsettle sent from
    /// here, rather than at the slower pace of a settled task.
    pub async fn unpause(child: &str) {
        if machine_of(child).await.is_none() {
            return;
        }
        let wake = WAKES.fetch_add(1, Ordering::SeqCst) + 1;
        WOKEN.lock().unwrap().insert(child.to_string(), wake);
        mark_paused(&[child.to_string()], &[]).await;
    }

    /// The tasks an answer to a poll begun at wake count `asked` may pause:
    /// a task woken since was unsettled after the answer was read, and
    /// pausing it again would leave it on the slow pace while it works.
    /// Forgets wakes the answer is newer than.
    fn pausable(paused: Vec<String>, children: &[String], asked: u64) -> Vec<String> {
        let mut woken = WOKEN.lock().unwrap();
        woken.retain(|c, at| !children.contains(c) || *at > asked);
        paused.into_iter().filter(|c| !woken.contains_key(c)).collect()
    }

    /// Sets `paused` on each of `children` by whether `paused` names it.
    async fn mark_paused(children: &[String], paused: &[String]) {
        let _guard = TRACKED.lock().await;
        let Ok(mut list) = try_load().await.inspect_err(|e| eprintln!("[remote reports err] {e:#}")) else { return };
        let before = sharing(&list);
        let mut changed = false;
        for r in list.iter_mut().filter(|r| children.contains(&r.child)) {
            let now = paused.contains(&r.child);
            changed |= r.paused != now;
            r.paused = now;
        }
        if !changed {
            return;
        }
        let Ok(path) = tracked_path().await else { return };
        if let Err(e) = store::write_atomic(&path, serde_json::to_string_pretty(&list).unwrap_or_default()).await {
            eprintln!("[remote reports err] {e:#}");
        }
        if sharing(&list) != before {
            tokio::spawn(machines::announce_sharing());
        }
    }

    /// The session here a bot's task on another machine is tracked under.
    pub async fn parent_of(child: &str) -> Option<String> {
        load().await.into_iter().find(|r| r.child == child).map(|r| r.parent)
    }

    async fn untrack(children: &[String]) {
        if children.is_empty() {
            return;
        }
        let _guard = TRACKED.lock().await;
        let Ok(mut list) = try_load().await.inspect_err(|e| eprintln!("[remote reports err] {e:#}")) else { return };
        let before = sharing(&list).len();
        list.retain(|r| !children.contains(&r.child));
        let Ok(path) = tracked_path().await else { return };
        if let Err(e) = store::write_atomic(&path, serde_json::to_string_pretty(&list).unwrap_or_default()).await {
            eprintln!("[remote reports err] {e:#}");
        }
        if sharing(&list).len() != before {
            tokio::spawn(machines::announce_sharing());
        }
    }

    /// Runs for the life of the server. Each tick costs a file read while no
    /// task is out on another machine.
    pub async fn run(app: Sink) {
        let mut tick = tokio::time::interval(POLL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut backoff: HashMap<String, (Instant, Duration)> = HashMap::new();
        let mut paused_at: HashMap<String, Instant> = HashMap::new();
        loop {
            tick.tick().await;
            collect(&app, &mut backoff, &mut paused_at).await;
        }
    }

    async fn collect(
        app: &Sink,
        backoff: &mut HashMap<String, (Instant, Duration)>,
        paused_at: &mut HashMap<String, Instant>,
    ) {
        let list = load().await;
        crate::secrets::forget_held(&list.iter().map(|r| r.machine.clone()).collect()).await;
        if list.is_empty() {
            return;
        }
        // Read as no machines, every task here reads as on one removed.
        let machines = match machines::try_load().await {
            Ok(machines) => machines,
            Err(e) => {
                eprintln!("[remote reports err] {e:#}");
                return;
            }
        };
        let mut by_machine: HashMap<&str, Vec<&Remote>> = HashMap::new();
        for remote in &list {
            by_machine.entry(&remote.machine).or_default().push(remote);
        }
        let now = Instant::now();
        let mut rounds = Vec::new();
        for (id, mine) in by_machine {
            let Some(saved) = machines.iter().find(|m| m.id == id) else {
                // Removed, token and all: nothing will ever reach it again.
                untrack(&mine.iter().map(|r| r.child.clone()).collect::<Vec<_>>()).await;
                continue;
            };
            if saved.off {
                crate::stalls::remote_down(id).await;
                continue;
            }
            if backoff.get(id).is_some_and(|(at, _)| now < *at) {
                continue;
            }
            if mine.iter().all(|r| r.paused) {
                if paused_at.get(id).is_some_and(|at| now < *at + PAUSED_POLL) {
                    continue;
                }
                paused_at.insert(id.to_string(), now);
            } else {
                paused_at.remove(id);
            }
            rounds.push(async move { (saved, collect_from(saved, mine, app).await) });
        }
        // Side by side, so a machine slow to answer or to hand over a video
        // holds up no other machine's reports.
        for (saved, outcome) in futures_util::future::join_all(rounds).await {
            match outcome {
                Ok(()) => {
                    backoff.remove(&saved.id);
                }
                Err(e) => {
                    crate::stalls::remote_down(&saved.id).await;
                    let wait = backoff.get(&saved.id).map_or(POLL, |(_, w)| (*w * 2).min(BACKOFF_CAP));
                    backoff.insert(saved.id.clone(), (now + wait, wait));
                    eprintln!("[remote reports err] {}: {e}", saved.name);
                }
            }
        }
    }

    /// One machine's round. Err where it failed to answer, so it backs off.
    async fn collect_from(saved: &machines::Saved, mine: Vec<&Remote>, app: &Sink) -> Result<(), String> {
        // The rule a local task's report follows: a settled parent hands its
        // reports to the nearest live session above it. With none left the
        // task waits, unasked, for an unsettle (#1890); only a deleted parent
        // is told to the task's server, or it keeps reports for nobody.
        let items = match store::read_index().await {
            Ok(items) => items,
            // Read as no parent, every task here would be forgotten for good.
            Err(e) => {
                eprintln!("[remote reports err] {}: {e:#}", saved.name);
                return Ok(());
            }
        };
        let (mut open, mut closed) = (Vec::new(), Vec::new());
        for remote in &mine {
            match route(&items, &remote.parent) {
                Route::To(to) => open.push((*remote, to)),
                Route::Paused => {}
                Route::Closed => closed.push(remote.child.clone()),
            }
        }
        let children: Vec<String> = open.iter().map(|(r, _)| r.child.clone()).collect();
        let asked = WAKES.load(Ordering::SeqCst);
        let read_at = Instant::now();
        let (answer, identity) = ask(saved, &children, &[], &closed).await?;
        let taken = match answer {
            Ok(taken) => taken,
            Err(e) if e.starts_with("unknown command") && !believed(&mine, identity.as_deref()) => {
                return Err(machines::answered_elsewhere(saved));
            }
            // A server from before #958 keeps no reports to collect. Matched
            // from the start: a login's own output may say it anywhere.
            Err(e) if e.starts_with("unknown command") => {
                crate::stalls::remote_answered(&saved.id, &saved.name, None).await;
                untrack(&closed).await;
                untrack(&children).await;
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let held = children.iter().any(|c| !taken.gone.contains(c));
        if !children.is_empty() && !held && !believed(&mine, identity.as_deref()) {
            return Err(machines::answered_elsewhere(saved));
        }
        if let Some(identity) = identity.filter(|_| held) {
            vouch(&saved.id, &mine, &identity).await;
        }
        // Ahead of the facts: a merge noted here is one the stalls judge,
        // reading those facts, must not tell the bot of again.
        let mut acked_acts = Vec::new();
        for act in &taken.acts {
            if let Some((remote, _)) = open.iter().find(|(r, _)| r.child == act.child) {
                if crate::bots::note_collected(act, &remote.parent, app).await {
                    acked_acts.push(act.id.clone());
                }
            }
        }
        crate::stalls::remote_answered(&saved.id, &saved.name, taken.facts.clone()).await;
        let said = taken.reports.iter().map(|r| (r.child.clone(), r.text.clone()));
        crate::stalls::note_said(&saved.id, said).await;
        // Declines held while it was down go first; their asks are still in
        // this answer, and their cards are already closed.
        let declined = crate::secrets::flush_held(saved).await;
        for ask in taken.secrets.iter().filter(|a| !declined.contains(&a.request_id)) {
            if let Some((_, to)) = open.iter().find(|(r, _)| r.child == ask.child) {
                crate::secrets::relay(saved, ask.clone(), read_at, to, app).await;
            }
        }
        crate::secrets::withdraw_relayed(saved, &taken.secrets, read_at, app).await;
        untrack(&closed).await;
        // Only this machine's own tasks: an answer naming another
        // machine's is not its to close.
        let gone: Vec<String> = taken.gone.into_iter().filter(|c| children.contains(c)).collect();
        untrack(&gone).await;
        // What `Outbox::take` drops on a server from before #2369: acked
        // unread, since the stall it names ended with the settle.
        let (stale, reports): (Vec<Report>, Vec<Report>) =
            taken.reports.into_iter().partition(|r| taken.paused.contains(&r.child) && is_stall_nudge(&r.text));
        mark_paused(&children, &pausable(taken.paused, &children, asked)).await;
        let mut by_child: HashMap<String, Vec<Report>> = HashMap::new();
        for report in reports {
            by_child.entry(report.child.clone()).or_default().push(report);
        }
        // Each task's reports in turn order, the tasks side by side, so one
        // copying a video holds up no other.
        let runs = open.iter().filter_map(|(remote, to)| {
            let reports = by_child.remove(&remote.child)?;
            Some(async move {
                let mut acked = Vec::new();
                for report in reports {
                    let handed = HANDED.lock().unwrap().get(&report.id).cloned();
                    let found = match &handed {
                        Some((chat, from)) => logged(chat, &report.id, *from).await,
                        // Delivered before a restart, or before an ack lost on
                        // the way: the log says so, whichever chat took it.
                        None => logged(to, &report.id, 0).await || logged(&chat_of(to).await, &report.id, 0).await,
                    };
                    if found {
                        HANDED.lock().unwrap().remove(&report.id);
                        acked.push(report.id);
                        continue;
                    }
                    if handed.is_some() {
                        continue;
                    }
                    // Into the chat this server tracked the task under, never
                    // one the answer names: that machine holds no token here,
                    // so it must not pick which chat runs a turn.
                    let text = fetch_proof(saved, &report.id, to, &report.text).await;
                    let chat = chat_of(to).await;
                    let from = log_len(&chat).await;
                    if deliver(&report, text, to, &saved.name, app).await {
                        if logged(&chat, &report.id, from).await {
                            acked.push(report.id);
                        } else {
                            HANDED.lock().unwrap().insert(report.id, (chat, from));
                        }
                    }
                }
                acked
            })
        });
        let mut acked: Vec<String> = futures_util::future::join_all(runs).await.into_iter().flatten().collect();
        acked.extend(acked_acts);
        acked.extend(stale.into_iter().map(|r| r.id));
        if !acked.is_empty() {
            // Lost, the reports come again next poll, and are found logged.
            if let Err(e) = ask(saved, &[], &acked, &[]).await.and_then(|(answer, _)| answer) {
                eprintln!("[remote reports ack err] {}: {e}", saved.name);
            }
        }
        Ok(())
    }

    /// Whether the server answering as `rows`' machine may say they are gone.
    /// Believed from another sandbox's server, it untracked every task for good.
    fn believed(rows: &[&Remote], identity: Option<&str>) -> bool {
        machines::same_server(rows.iter().map(|r| r.server.as_deref()), identity)
    }

    /// Notes `identity` as the server holding every task tracked on `machine`,
    /// once it answered holding one: a server whose token changed is still it.
    async fn vouch(machine: &str, rows: &[&Remote], identity: &str) {
        if rows.iter().all(|r| r.server.as_deref() == Some(identity)) {
            return;
        }
        let _guard = TRACKED.lock().await;
        let Ok(mut list) = try_load().await.inspect_err(|e| eprintln!("[remote reports err] {e:#}")) else { return };
        for r in list.iter_mut().filter(|r| r.machine == machine) {
            r.server = Some(identity.to_string());
        }
        let Ok(path) = tracked_path().await else { return };
        if let Err(e) = store::write_atomic(&path, serde_json::to_string_pretty(&list).unwrap_or_default()).await {
            eprintln!("[remote reports err] {e:#}");
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn row(machine: &str, child: &str, paused: bool) -> Remote {
            Remote { machine: machine.into(), child: child.into(), parent: "chat".into(), paused, server: None }
        }

        /// A sandbox's old address reaching another sandbox, whose server holds
        /// none of its tasks: that server must not untrack them. Only one that
        /// held them, or any before one has, or one too old to say who it is.
        #[test]
        fn only_the_server_that_held_a_task_may_call_it_gone() {
            let held = Remote { server: Some("box-b".into()), ..row("vps", "a", false) };
            let fresh = row("vps", "b", false);
            assert!(believed(&[&held, &fresh], Some("box-b")));
            assert!(!believed(&[&held, &fresh], Some("box-c")));
            assert!(believed(&[&fresh], Some("box-c")));
            assert!(believed(&[&held], None));
            // Written by an older build, the row reads back with no server.
            let old: Remote = serde_json::from_str(r#"{"machine":"vps","child":"a","parent":"chat"}"#).unwrap();
            assert_eq!(old, row("vps", "a", false));
            assert!(!serde_json::to_string(&old).unwrap().contains("server"));
        }

        /// A machine whose tasks are all settled is shared no more, so a new
        /// task there must announce it again.
        #[test]
        fn only_unsettled_tasks_share_their_machine() {
            let mut list = vec![row("mac", "a", true), row("vps", "b", false)];
            assert_eq!(sharing(&list), ["vps".to_string()].into());
            let before = sharing(&list);
            list.push(row("mac", "c", false));
            assert!(!before.contains("mac") && sharing(&list).contains("mac"));
        }

        /// An answer read before a task was unsettled from here must not
        /// pause it again; one read after that wake may.
        #[test]
        fn an_answer_older_than_a_wake_does_not_pause_it() {
            let (a, b) = ("wake-test-a".to_string(), "wake-test-b".to_string());
            let asked = WAKES.load(Ordering::SeqCst);
            let wake = WAKES.fetch_add(1, Ordering::SeqCst) + 1;
            WOKEN.lock().unwrap().insert(a.clone(), wake);
            let children = [a.clone(), b.clone()];
            assert_eq!(pausable(vec![a.clone(), b.clone()], &children, asked), [b.clone()]);
            // The next poll begins after the wake, so its answer stands.
            let asked = WAKES.load(Ordering::SeqCst);
            assert_eq!(pausable(vec![a.clone()], &children, asked), [a.clone()]);
            assert!(!WOKEN.lock().unwrap().contains_key(&a));
        }
    }

    /// Asks `saved` for its reports. Err where nothing admitted the call;
    /// else its answer, and the `identity` of the server that gave it.
    async fn ask(
        saved: &machines::Saved,
        children: &[String],
        ack: &[String],
        forget: &[String],
    ) -> Result<(Result<Taken, String>, Option<String>), String> {
        let args = json!({ "children": children, "ack": ack, "forget": forget });
        let (answer, met) = tokio::time::timeout(machines::SWEEP, machines::call_answered(saved, "parent_reports", args))
            .await
            .unwrap_or_else(|_| Err(format!("{} did not answer in time", saved.name)))?;
        let taken = answer.and_then(|answer| serde_json::from_value(answer).map_err(|e| e.to_string()));
        Ok((taken, met.identity))
    }

    /// The chat a send to `parent` lands in, which a bot's Start fresh moves on.
    async fn chat_of(parent: &str) -> String {
        match store::get_session_index_item(parent).await.ok().flatten() {
            Some(item) => crate::bots::current_chat(item).await.session_id,
            None => parent.to_string(),
        }
    }

    async fn log_path(session: &str) -> Option<PathBuf> {
        Some(store::get_sessions_dir().await.ok()?.join(format!("{session}.jsonl")))
    }

    async fn log_len(session: &str) -> u64 {
        let Some(path) = log_path(session).await else { return 0 };
        tokio::fs::metadata(path).await.map_or(0, |m| m.len())
    }

    /// Whether `session`'s log, from byte `from` on, holds the message that
    /// delivered report `id` (`MessageSender::report`).
    async fn logged(session: &str, id: &str, from: u64) -> bool {
        let Some(path) = log_path(session).await else { return false };
        let needle = report_mark(id);
        let read = tokio::task::spawn_blocking(move || -> std::io::Result<bool> {
            use std::io::{Read, Seek, SeekFrom};
            let mut file = match std::fs::File::open(path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                file => file?,
            };
            file.seek(SeekFrom::Start(from))?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Ok(memchr::memmem::find(&bytes, needle.as_bytes()).is_some())
        });
        match read.await {
            Ok(Ok(found)) => found,
            Ok(Err(e)) => {
                eprintln!("[remote reports log err] {session}: {e}");
                false
            }
            Err(_) => false,
        }
    }

    /// Into the bot's chat `parent`, the way a local task's report goes, named
    /// as the task on `machine` so the bot can message it back with
    /// `dray session send`. False where the send failed, so the report comes
    /// again next poll.
    async fn deliver(report: &Report, text: String, parent: &str, machine: &str, app: &Sink) -> bool {
        let from = MessageSender {
            session_id: report.child.clone(),
            title: report.title.clone(),
            machine: Some(machine.to_string()),
            bot_id: None,
            routine: None,
            report: Some(report.id.clone()),
            ..Default::default()
        };
        let sent = crate::orchestration::deliver_report(parent.to_string(), text, from, app.clone());
        match sent.await {
            Ok(()) => true,
            Err(e) => {
                eprintln!("[remote reports deliver err] {e:#}");
                false
            }
        }
    }

    /// Tells the bot of `task`, on `machine`, something its machine cannot say
    /// itself. False where the bot is gone or the send failed.
    pub async fn tell(task: &store::SessionIndexItem, machine: &str, text: String, app: &Sink) -> bool {
        let Some(parent) = parent_of(&task.session_id).await else { return false };
        let Ok(items) = store::read_index().await else { return false };
        let Route::To(to) = route(&items, &parent) else { return false };
        let report = Report {
            id: uuid::Uuid::now_v7().to_string(),
            child: task.session_id.clone(),
            parent,
            title: task.title.clone(),
            text: text.clone(),
        };
        deliver(&report, text, &to, machine, app).await
    }

    /// A report's videos and screenshots sit on the task's machine, where the
    /// bot's chat cannot draw them and where a deleted sandbox takes them, so
    /// each is copied here and the report names the copy. One that fails to
    /// copy keeps its far path: the bot can still say where it is.
    ///
    /// The copies go under the bot chat's own recordings, deleted with it, and
    /// the far machine's text picks what is fetched, so a report copies at
    /// most [`MAX_FILES`] and a chat holds at most [`CHAT_BUDGET`] bytes of them.
    async fn fetch_proof(saved: &machines::Saved, report: &str, parent: &str, text: &str) -> String {
        let files = proof_paths(text, report);
        if files.is_empty() {
            return text.to_string();
        }
        let (base, token) = match machines::http_reach(saved).await {
            Ok(reach) => reach,
            Err(e) => {
                eprintln!("[remote reports proof err] {}: {e}", saved.name);
                return text.to_string();
            }
        };
        let dir = match store::get_home_app_dir().await {
            Ok(home) => home.join("browser/recordings").join(parent),
            Err(e) => {
                eprintln!("[remote reports proof err] {e:#}");
                return text.to_string();
            }
        };
        let mut left = CHAT_BUDGET.saturating_sub(dir_size(&dir).await);
        let mut out = text.to_string();
        for proof in files.into_iter().take(MAX_FILES) {
            let local = dir.join(&proof.name);
            match fetch_any(saved, &base, &token, proof.path, &local, &mut left).await {
                Ok(()) => out = out.replace(proof.path, &local.to_string_lossy()),
                Err(e) => eprintln!("[remote reports proof err] {}: {}: {e:#}", saved.name, proof.path),
            }
        }
        out
    }

    /// Bytes in the files directly under `dir`, which is all a chat's
    /// recordings folder holds.
    async fn dir_size(dir: &Path) -> u64 {
        let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return 0 };
        let mut size = 0;
        while let Ok(Some(entry)) = entries.next_entry().await {
            size += entry.metadata().await.map_or(0, |m| m.len());
        }
        size
    }

    /// Copies `path` on `saved` to `local`, through `/file`, which serves what
    /// a waiting report names ([`names_proof`]). A server from before that
    /// serves recordings, attachments and shots alone, so a file anywhere else
    /// goes through `read_file`, the Files view's route since #416: a picture's
    /// bytes inline, to 5 MB, and a video admitted to `/file` by that read.
    async fn fetch_any(
        saved: &machines::Saved,
        base: &str,
        token: &str,
        path: &str,
        local: &Path,
        left: &mut u64,
    ) -> anyhow::Result<()> {
        if tokio::fs::try_exists(local).await.unwrap_or(false) {
            return Ok(());
        }
        // Only a far refusal tries the older route: a local write or the
        // budget would fail the same way again, after a second download.
        let served = match fetch_file(base, token, path, local, left).await {
            Ok(()) => return Ok(()),
            Err(e) if refused(&e) => e,
            Err(e) => return Err(e),
        };
        let read = tokio::time::timeout(VIDEO_FETCH, machines::call(saved, "read_file", json!({ "path": path })))
            .await
            .map_err(|_| anyhow::anyhow!("read_file did not answer in time"))?
            .map_err(|e| anyhow::anyhow!("{e}, and /file: {served:#}"))?;
        match read["kind"].as_str() {
            Some("video") => fetch_file(base, token, read["path"].as_str().context("no path")?, local, left).await,
            Some("image") => {
                use base64::{engine::general_purpose::STANDARD, Engine};
                let encoded = read["dataUrl"].as_str().and_then(|u| u.split_once(";base64,")).context("no picture")?.1;
                let bytes = STANDARD.decode(encoded)?;
                land(local, left, futures_util::stream::iter([Ok::<_, std::convert::Infallible>(bytes)])).await
            }
            other => anyhow::bail!("not a picture or video there: {other:?}"),
        }
    }

    /// The far `/file` answered 4xx: a server from before `names_proof`, or a
    /// file it does not hold.
    fn refused(e: &anyhow::Error) -> bool {
        e.downcast_ref::<reqwest::Error>().and_then(|e| e.status()).is_some_and(|s| s.is_client_error())
    }

    /// Copies `path` on the far machine to `local` through its `/file`,
    /// spending from `left`. A copy already there costs nothing.
    async fn fetch_file(base: &str, token: &str, path: &str, local: &Path, left: &mut u64) -> anyhow::Result<()> {
        if tokio::fs::try_exists(local).await.unwrap_or(false) {
            return Ok(());
        }
        let response = crate::http()
            .get(format!("{base}/file"))
            .query(&[("path", path)])
            .bearer_auth(token)
            .timeout(VIDEO_FETCH)
            .send()
            .await?
            .error_for_status()?;
        land(local, left, response.bytes_stream()).await
    }

    /// Writes `body` to `local`, spending from `left`.
    async fn land<B: AsRef<[u8]>, E: std::error::Error + Send + Sync + 'static>(
        local: &Path,
        left: &mut u64,
        mut body: impl futures_util::Stream<Item = Result<B, E>> + Unpin,
    ) -> anyhow::Result<()> {
        use futures_util::StreamExt;
        let dir = local.parent().context("no folder")?;
        let file = local.file_name().context("no name")?.to_string_lossy();
        tokio::fs::create_dir_all(dir).await?;
        // Built under a hidden name, which the player never matches, so a cut
        // download leaves no player on half a video. Its own per download: two
        // tasks reporting one clip copy it at once, and the rename is atomic.
        let part = dir.join(format!(".{file}.{}.part", uuid::Uuid::new_v4().simple()));
        let budget = *left;
        let written: anyhow::Result<u64> = async {
            let mut out = tokio::fs::File::create(&part).await?;
            let mut size = 0u64;
            while let Some(chunk) = body.next().await {
                let chunk = chunk?;
                let chunk = chunk.as_ref();
                size += chunk.len() as u64;
                anyhow::ensure!(size <= budget, "over the chat's {} MB of copied proof", CHAT_BUDGET >> 20);
                tokio::io::AsyncWriteExt::write_all(&mut out, chunk).await?;
            }
            tokio::io::AsyncWriteExt::flush(&mut out).await?;
            tokio::fs::rename(&part, local).await?;
            Ok(size)
        }
        .await;
        match written {
            Ok(size) => {
                *left -= size;
                Ok(())
            }
            Err(e) => {
                tokio::fs::remove_file(&part).await.ok();
                Err(e)
            }
        }
    }
}

#[cfg(any(feature = "serve", feature = "desktop"))]
pub use collect::{machine_of, parent_of, reparent, retarget, run, settled_tasks, tell, track, tracked_machines, tracked_under, unpause};

#[cfg(test)]
mod tests {
    use super::*;

    fn report(id: &str, child: &str) -> Report {
        Report { id: id.into(), child: child.into(), parent: "chat".into(), title: "Task".into(), text: id.into() }
    }

    fn ids(taken: &Taken) -> Vec<&str> {
        taken.reports.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn a_report_stays_until_acked_and_goes_only_to_who_asks() {
        let mut outbox = Outbox {
            owed: vec!["a".into(), "b".into()],
            pending: vec![report("1", "a"), report("2", "b"), report("3", "a")],
            ..Default::default()
        };
        let live = ["a".to_string(), "b".to_string()];

        let taken = outbox.take(&["a".into()], &[], &[], &live, &[]);
        assert_eq!(ids(&taken), ["1", "3"]);
        assert!(taken.gone.is_empty());
        // Asked again unacked, the same reports come back.
        assert_eq!(ids(&outbox.take(&["a".into()], &[], &[], &live, &[])), ["1", "3"]);

        let taken = outbox.take(&[], &["1".into(), "3".into()], &[], &live, &[]);
        assert!(taken.reports.is_empty());
        assert_eq!(outbox.pending, [report("2", "b")]);
    }

    #[test]
    fn a_missing_or_unowed_task_is_gone_with_its_reports() {
        let mut outbox = Outbox { owed: vec!["a".into(), "b".into()], pending: vec![report("1", "a"), report("2", "b")], ..Default::default() };
        // `a` deleted here; `c` never owed a report.
        let taken = outbox.take(&["a".into(), "b".into(), "c".into()], &[], &[], &["b".into(), "c".into()], &[]);
        assert_eq!(taken.gone, ["a", "c"]);
        assert!(taken.paused.is_empty());
        assert_eq!(ids(&taken), ["2"]);
        assert_eq!(outbox.owed, ["b"]);
        assert_eq!(outbox.pending, [report("2", "b")]);
    }

    /// A bot settles its task, then unsettles it and sends it more work: the
    /// task must report again. Read as gone, the settle took it off `owed`
    /// here and off the bot's server's list, and every later report fell
    /// into nothing.
    #[test]
    fn a_settled_task_stays_owed_and_reports_again_once_unsettled() {
        let mut outbox = Outbox { owed: vec!["a".into()], acts: vec![act("1", "a")], ..Default::default() };
        let taken = outbox.take(&["a".into()], &[], &[], &[], &["a".into()]);
        assert!(taken.gone.is_empty());
        assert_eq!(taken.paused, ["a"]);
        // The settle itself still reaches the bot.
        assert_eq!(taken.acts, [act("1", "a")]);
        assert_eq!(outbox.owed, ["a"]);
        // Unsettled, its next turn's report is kept and collected.
        outbox.pending.push(report("2", "a"));
        let taken = outbox.take(&["a".into()], &["1".into()], &[], &["a".into()], &[]);
        assert!(taken.gone.is_empty() && taken.paused.is_empty());
        assert_eq!(ids(&taken), ["2"]);
    }

    /// A stall nudge kept before the settle is not handed over after it, and
    /// never comes back on an unsettle; what the task wrote still goes (#2369).
    #[test]
    fn a_settled_tasks_kept_stall_nudge_is_dropped() {
        let nudge = Report { text: "Stall nudge: this task has sat idle for 3m".into(), ..report("1", "a") };
        let mut outbox = Outbox { owed: vec!["a".into(), "b".into()], ..Default::default() };
        outbox.pending = vec![report("0", "a"), nudge.clone(), Report { id: "2".into(), ..nudge.clone() }, report("3", "b")];
        outbox.pending[3].text = nudge.text.clone();
        let taken = outbox.take(&["a".into(), "b".into()], &[], &[], &["b".into()], &["a".into()]);
        assert_eq!(ids(&taken), ["0", "3"]);
        let taken = outbox.take(&["a".into(), "b".into()], &[], &[], &["a".into(), "b".into()], &[]);
        assert_eq!(ids(&taken), ["0", "3"]);
    }

    /// A settled task the reader then detaches, or one never owed, is gone.
    #[test]
    fn a_settled_task_no_longer_owed_is_gone() {
        let mut outbox = Outbox { owed: vec!["a".into()], ..Default::default() };
        assert!(outbox.disown("a"));
        let taken = outbox.take(&["a".into(), "b".into()], &[], &[], &[], &["a".into(), "b".into()]);
        assert_eq!(taken.gone, ["a", "b"]);
        assert!(taken.paused.is_empty());
    }

    /// A detached task is the reader's: what it had waiting goes, and the next
    /// collect calls it gone so the bot's server stops asking.
    #[test]
    fn a_detached_task_is_gone_with_its_reports_and_acts() {
        let act = KeptAct { id: "3".into(), child: "a".into(), task: "a".into(), title: "Task".into(), text: "settled".into(), merged: None };
        let mut outbox = Outbox { owed: vec!["a".into(), "b".into()], pending: vec![report("1", "a"), report("2", "b")], acts: vec![act] };
        assert!(outbox.disown("a"));
        assert!(!outbox.disown("a"));
        let taken = outbox.take(&["a".into(), "b".into()], &[], &[], &["a".into(), "b".into()], &[]);
        assert_eq!(taken.gone, ["a"]);
        assert_eq!(ids(&taken), ["2"]);
        assert!(taken.acts.is_empty());
    }

    /// The bot's chat was settled: the task owes nothing more and its waiting
    /// reports go, or they would sit here for a server that stopped asking.
    #[test]
    fn a_forgotten_task_owes_nothing_more() {
        let mut outbox = Outbox { owed: vec!["a".into(), "b".into()], pending: vec![report("1", "a"), report("2", "b")], ..Default::default() };
        let taken = outbox.take(&[], &[], &["a".into()], &["a".into(), "b".into()], &[]);
        assert!(taken.reports.is_empty() && taken.gone.is_empty());
        assert_eq!(outbox.owed, ["b"]);
        assert_eq!(outbox.pending, [report("2", "b")]);
    }

    #[test]
    fn a_report_nobody_collects_expires() {
        let id = uuid::Uuid::now_v7().to_string();
        let mut outbox = Outbox { owed: vec!["a".into()], pending: vec![report(&id, "a")], ..Default::default() };
        let made = uuid::Uuid::parse_str(&id).unwrap().get_timestamp().unwrap().to_unix().0;
        outbox.expire(made + KEEP_FOR - 1);
        assert_eq!(outbox.pending.len(), 1);
        outbox.expire(made + KEEP_FOR);
        assert!(outbox.pending.is_empty());
    }

    fn act(id: &str, child: &str) -> KeptAct {
        KeptAct { id: id.into(), child: child.into(), task: child.into(), title: "Task".into(), text: "the user settled it".into(), merged: None }
    }

    /// The delete that makes a task gone is itself an act the bot must hear,
    /// so the answer that says gone carries it, and it stays until acked.
    #[test]
    fn an_act_rides_the_answer_that_says_its_task_is_gone() {
        let mut outbox = Outbox { owed: vec!["a".into(), "b".into()], acts: vec![act("1", "a"), act("2", "b")], ..Default::default() };
        let taken = outbox.take(&["a".into()], &[], &[], &[], &[]);
        assert_eq!(taken.gone, ["a"]);
        assert_eq!(taken.acts, [act("1", "a")]);
        assert_eq!(outbox.take(&[], &["1".into()], &[], &[], &[]).acts, []);
        assert_eq!(outbox.acts, [act("2", "b")]);
        // A settled bot chat takes no more.
        outbox.take(&[], &[], &["b".into()], &[], &[]);
        assert!(outbox.acts.is_empty());
    }

    /// The collector finds a delivered report by this mark in the log line, so
    /// a rename or a change of casing would deliver every report again.
    #[test]
    fn a_delivered_report_is_marked_in_its_log_line() {
        let from = crate::events::MessageSender { session_id: "a".into(), report: Some("r1".into()), ..Default::default() };
        let line = serde_json::to_string(&from).unwrap();
        assert!(line.contains(&report_mark("r1")), "{line}");
        let plain = serde_json::to_string(&crate::events::MessageSender::default()).unwrap();
        assert!(!plain.contains("report"), "{plain}");
    }

    fn session(id: &str, parent: Option<&str>, archived: bool) -> store::SessionIndexItem {
        serde_json::from_value(serde_json::json!({
            "sessionId": id, "harness": "claude_code", "cwd": "/h/bots/b", "projectPath": "/h/bots/b",
            "title": id, "status": "idle", "parentSessionId": parent,
            "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z",
            "archived": archived, "pinned": false,
        }))
        .unwrap()
    }

    /// A bot chat settled for a moment, by the reader or by #1881's settle of a
    /// routine run, is unsettled again: its task on another machine must still
    /// report to it then. Read as closed, the task's server was told to forget
    /// it and the tracking went, so every later report fell into nothing.
    #[test]
    fn a_settled_parent_pauses_its_far_tasks_and_only_a_deleted_one_closes_them() {
        let chat = session("chat", None, false);
        let task = session("task", Some("chat"), true);
        assert_eq!(route(&[chat.clone(), task.clone()], "chat"), Route::To("chat".into()));
        // A settled sub-task hands its far tasks' reports to the chat above it.
        assert_eq!(route(&[chat.clone(), task], "task"), Route::To("chat".into()));
        let settled = session("chat", None, true);
        assert_eq!(route(std::slice::from_ref(&settled), "chat"), Route::Paused);
        assert_eq!(route(&[], "chat"), Route::Closed);
    }

    #[test]
    fn an_answer_reads_back_as_sent() {
        let taken = Taken { reports: vec![report("1", "a")], gone: vec!["b".into()], paused: vec!["c".into()], ..Default::default() };
        let wire = serde_json::to_value(&taken).unwrap();
        assert_eq!(wire["reports"][0]["child"], "a");
        assert_eq!(serde_json::from_value::<Taken>(wire).unwrap(), taken);
    }

    fn proof_of<'a>(text: &'a str) -> Vec<&'a str> {
        proof_paths(text, "r1").into_iter().map(|p| p.path).collect()
    }

    #[test]
    fn a_report_names_the_proof_the_chat_draws() {
        let text = "Done. Video: `/home/u/.dray/browser/recordings/s1/demo.mp4`.\n\
            Again (/home/u/.dray/browser/recordings/s1/demo.mp4) and \
            [dev](/x/.dray-dev/browser-dev/recordings/s2/b.mp4). \
            Before /h/browser/recordings/s1/before.png, after /h/browser/recordings/s1/after.jpg.";
        assert_eq!(
            proof_of(text),
            [
                "/home/u/.dray/browser/recordings/s1/demo.mp4",
                "/x/.dray-dev/browser-dev/recordings/s2/b.mp4",
                "/h/browser/recordings/s1/before.png",
                "/h/browser/recordings/s1/after.jpg",
            ]
        );
    }

    #[test]
    fn a_report_names_proof_anywhere_on_its_machine() {
        let text = "Recorded /home/user/demo.mp4 and saved ![shot](/home/user/out/Shot.PNG).\n\
            Also **/tmp/a b.jpeg**? no: /tmp/c.jpeg, [x](/srv/d.webp) and /srv/e.gif;\n\
            Mentioned @/srv/f.png and @/srv/g.webm.";
        assert_eq!(
            proof_of(text),
            [
                "/home/user/demo.mp4",
                "/home/user/out/Shot.PNG",
                "/tmp/c.jpeg",
                "/srv/d.webp",
                "/srv/e.gif",
                "/srv/f.png",
                "/srv/g.webm",
            ]
        );
    }

    #[test]
    fn what_names_no_file_on_its_machine_is_no_proof() {
        for text in [
            "https://example.com/a.png",
            "file:///home/u/a.png",
            "docs/a.png",
            "./a.png",
            "~/a.png",
            "/h/browser/recordings/s/.part.mp4",
            "/h/a.png.bak",
            "/h/a.png/",
            "/h/a.avi",
            "/h/.png",
            "@a.png",
        ] {
            assert!(proof_of(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_copy_name_stays_in_the_chat_folder_and_is_one_per_report() {
        let named = |text: &str, id: &str| proof_paths(text, id).remove(0).name;
        let shot = named("/home/user/shot.png", "r1");
        assert!(shot.starts_with("shot-") && shot.ends_with(".png"), "{shot}");
        assert_eq!(shot, named("/home/user/shot.png", "r1"));
        assert_ne!(shot, named("/home/user/shot.png", "r2"));
        assert_ne!(shot, named("/tmp/shot.png", "r1"));
        let odd = named("/h/../we?ird#na+me%.jpeg", "r1");
        assert!(odd.starts_with("we_ird_na_me_-") && odd.ends_with(".jpg"), "{odd}");
        assert!(!named("/h/x..y.mp4", "r1").contains('/'));
    }
}
