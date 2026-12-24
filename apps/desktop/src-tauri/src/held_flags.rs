//! Set aside, or brought back, while the session's server is down (#1050).
//!
//! A task on a stopped sandbox is often the very one somebody wants out of the
//! way, and only its own server can write its row. So the flag is held here,
//! beside this server's sessions, in `held-flags.json`: the app draws it at once
//! off `held_flags_changed`, and [`run`] writes it to the task's server once
//! that answers. The app asks for that write at once when it sees the server
//! reconnect (`flush_held_flags`), so the row never waits out a backoff.
//!
//! Mostly `aside`, with the `pinned` that rides along with it. A settle is
//! held only behind a merge (#1178): a bot task's PR merged through GitHub from
//! here while its machine slept. The work has landed, so the settle — which
//! stops the child, and only that server can — waits for the machine, and its
//! worktree goes with it unless something unsaved is in it.

use crate::{events::now_rfc3339, store};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

/// One session's flag, waiting on its server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// The machine's id in `servers.json`, the app's server id too.
    pub machine: String,
    pub session_id: String,
    /// Absent on a held settle, which sets nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aside: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    /// Remove the session's worktree once the settle lands, as Merge does,
    /// where nothing unsaved is in it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_worktree: bool,
    /// The branch the merged PR came from, on a settle the server held for a
    /// card merge. The settle lands only while the task is still idle on it:
    /// one that moved on while its machine was down keeps its work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// When it was held. Bringing one back restarts the sidebar's three-day
    /// clock, so the app reads this as the row's `modified` until it lands.
    pub at: String,
    /// The machine the task's bot is on, where that is another server: the
    /// flag is mirrored there (`mirror_held_flags`), whose card, Tasks count
    /// and phones would otherwise still read the down machine's last word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    /// How to reach `machine` where it is one the app follows through another
    /// server (#1660), a bot's task machine on that bot's server: it is in no
    /// `servers.json` here, so the flag is written through that server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Via>,
}

/// A machine reached through another server's relay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Via {
    /// The relaying server's id in `servers.json`.
    pub parent: String,
    /// The machine's id in the parent's own `servers.json`, which the hello names.
    pub machine: String,
}

impl Held {
    /// Draws the flag over `item`, the app's `overlayHeld`. Bringing a task
    /// back restarts its clock, which its server does with `modified` once
    /// the flag lands, so the held time stands in until then.
    pub fn overlay(&self, item: &mut store::SessionIndexItem) {
        item.aside = self.aside.unwrap_or(item.aside);
        item.pinned = self.pinned.unwrap_or(item.pinned);
        item.archived = self.archived.unwrap_or(item.archived);
        let ms = |t: &str| chrono::DateTime::parse_from_rfc3339(t).ok().map(|t| t.timestamp_millis());
        if self.aside == Some(false) && ms(&self.at).is_some_and(|at| ms(&item.modified).is_none_or(|m| at > m)) {
            item.modified = self.at.clone();
        }
    }
}

/// The file is rewritten whole by the app's calls, the CLI's and the flush.
static FILE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn path() -> anyhow::Result<PathBuf> {
    Ok(store::get_home_app_dir().await?.join("held-flags.json"))
}

/// Every flag waiting on its server.
pub async fn list() -> Vec<Held> {
    let Ok(path) = path().await else { return Vec::new() };
    store::read_json(&path).await.unwrap_or_default()
}

/// Which machine holds `session_id`, as far as a flag held for it says.
pub async fn machine_of(session_id: &str) -> Option<String> {
    list().await.into_iter().find(|h| h.session_id == session_id).map(|h| h.machine)
}

/// Rewrites the list through `change`, answering whether it moved.
async fn edit(change: impl FnOnce(&mut Vec<Held>)) -> anyhow::Result<bool> {
    let _guard = FILE.lock().await;
    let path = path().await?;
    let mut list: Vec<Held> = store::read_json(&path).await?;
    let before = list.clone();
    change(&mut list);
    if list == before {
        return Ok(false);
    }
    store::write_atomic(&path, serde_json::to_string_pretty(&list)?).await?;
    Ok(true)
}

/// Holds `aside` (and `pinned`) for `session_id` on `machine`, replacing what
/// was held for it: the newest press is the one the reader means.
pub async fn hold(
    machine: &str,
    session_id: &str,
    aside: bool,
    pinned: Option<bool>,
    bot: Option<String>,
    via: Option<Via>,
) -> anyhow::Result<Held> {
    put(Held {
        machine: machine.into(),
        session_id: session_id.into(),
        aside: Some(aside),
        pinned,
        archived: None,
        remove_worktree: false,
        head: None,
        at: now_rfc3339(),
        bot,
        via,
    })
    .await
}

/// Holds a settle for `session_id` on `machine`, whose PR was merged from here
/// while it was down.
pub async fn hold_settle(
    machine: &str,
    session_id: &str,
    remove_worktree: bool,
    bot: Option<String>,
    via: Option<Via>,
) -> anyhow::Result<Held> {
    hold_settle_on(machine, session_id, remove_worktree, None, bot, via).await
}

/// [`hold_settle`] checked against `head` when it lands.
pub async fn hold_settle_on(
    machine: &str,
    session_id: &str,
    remove_worktree: bool,
    head: Option<&str>,
    bot: Option<String>,
    via: Option<Via>,
) -> anyhow::Result<Held> {
    put(Held {
        machine: machine.into(),
        session_id: session_id.into(),
        aside: None,
        pinned: None,
        archived: Some(true),
        remove_worktree,
        head: head.map(str::to_string),
        at: now_rfc3339(),
        bot,
        via,
    })
    .await
}

async fn put(mut held: Held) -> anyhow::Result<Held> {
    let mut stored = None;
    edit(|list| {
        // A press that cannot say where the bot is (the CLI's) keeps the
        // mirror an earlier one set up.
        if held.bot.is_none() {
            held.bot = list.iter().find(|h| h.session_id == held.session_id).and_then(|h| h.bot.clone());
        }
        // Likewise the route to a relayed machine.
        if held.via.is_none() {
            held.via = list.iter().find(|h| h.session_id == held.session_id && h.machine == held.machine).and_then(|h| h.via.clone());
        }
        list.retain(|h| h.session_id != held.session_id);
        list.push(held.clone());
        stored = Some(held);
    })
    .await?;
    Ok(stored.expect("edit runs its change"))
}

async fn mirrors_path() -> anyhow::Result<PathBuf> {
    Ok(store::get_home_app_dir().await?.join("held-mirrors.json"))
}

/// Flags other servers hold for this one's bots' tasks, by the holding
/// server's id. Shown and judged, never flushed: their holder writes them.
async fn mirrors() -> HashMap<String, Vec<Held>> {
    let Ok(path) = mirrors_path().await else { return HashMap::new() };
    store::read_json(&path).await.unwrap_or_default()
}

/// Replaces what `source` mirrors here, answering whether it moved.
pub async fn take_mirror(source: &str, held: Vec<Held>) -> anyhow::Result<bool> {
    let _guard = FILE.lock().await;
    let path = mirrors_path().await?;
    let mut all: HashMap<String, Vec<Held>> = store::read_json(&path).await?;
    let before = all.get(source).cloned().unwrap_or_default();
    if before == held {
        return Ok(false);
    }
    if held.is_empty() {
        all.remove(source);
    } else {
        all.insert(source.to_string(), held);
    }
    store::write_atomic(&path, serde_json::to_string_pretty(&all)?).await?;
    Ok(true)
}

/// What every client and the stalls judge draw: this server's own flags,
/// then those mirrored here for its bots, its own winning on a clash.
pub async fn shown() -> Vec<Held> {
    let mut out = list().await;
    let own: std::collections::HashSet<String> = out.iter().map(|h| h.session_id.clone()).collect();
    let mut mirrored: Vec<Held> = mirrors().await.into_values().flatten().filter(|h| !own.contains(&h.session_id)).collect();
    mirrored.sort_by(|a, b| a.at.cmp(&b.at));
    out.extend(mirrored);
    out
}

/// Held for as long as a flush is writing to that machine, so a change made
/// meanwhile waits and lands after the flag it supersedes, never before it.
static MACHINES: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);

fn machine_lock(machine: &str) -> Arc<tokio::sync::Mutex<()>> {
    MACHINES.lock().unwrap_or_else(|e| e.into_inner()).entry(machine.to_string()).or_default().clone()
}

/// Drops what is held for `session_id`, once any flush writing it has
/// finished, so the caller's own write to that server lands last. Answers
/// what was held, landed meanwhile or not: a flag that did land may need
/// undoing by the caller.
pub async fn unhold(session_id: &str) -> anyhow::Result<Option<Held>> {
    let Some(held) = list().await.into_iter().find(|h| h.session_id == session_id) else { return Ok(None) };
    let lock = machine_lock(&held.machine);
    let _writing = lock.lock().await;
    edit(|list| list.retain(|h| h.session_id != session_id)).await?;
    Ok(Some(held))
}

/// Flags a flush wrote lately, by session and the time they were held. What
/// [`release`] reads to tell a flag that landed during a send from one that
/// was dropped or replaced. Kept by age, never by count, so a burst of other
/// flags cannot push out one a send still in flight will ask about.
static LANDED: Mutex<Vec<(String, String, std::time::Instant)>> = Mutex::new(Vec::new());

/// Outlasts any send, a sandbox's 6-minute resume included.
const LANDED_FOR: std::time::Duration = std::time::Duration::from_secs(30 * 60);

fn note_landed(held: &Held) {
    let mut landed = LANDED.lock().unwrap_or_else(|e| e.into_inner());
    landed.retain(|(_, _, when)| when.elapsed() < LANDED_FOR);
    landed.push((held.session_id.clone(), held.at.clone(), std::time::Instant::now()));
}

/// What became of a flag held when a send went out.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Released {
    /// Still held, and dropped now: it never reached the server.
    Held,
    /// A flush wrote it to the server, possibly after the send landed.
    Landed,
    /// The reader chose again since; that newer flag stays held.
    Newer,
    /// Dropped some other way.
    Gone,
}

/// Settles the flag held at `at` once a message has reached its session,
/// behind any flush writing it.
pub async fn release(session_id: &str, at: &str) -> anyhow::Result<Released> {
    let Some(machine) = machine_of(session_id).await else { return Ok(took_landed(session_id, at)) };
    let lock = machine_lock(&machine);
    let _writing = lock.lock().await;
    match list().await.into_iter().find(|h| h.session_id == session_id) {
        Some(held) if held.at == at => {
            edit(|list| list.retain(|h| h.session_id != session_id)).await?;
            Ok(Released::Held)
        }
        Some(_) => Ok(Released::Newer),
        None => Ok(took_landed(session_id, at)),
    }
}

fn took_landed(session_id: &str, at: &str) -> Released {
    let mut landed = LANDED.lock().unwrap_or_else(|e| e.into_inner());
    match landed.iter().position(|(s, a, _)| s == session_id && a == at) {
        Some(i) => {
            landed.remove(i);
            Released::Landed
        }
        None => Released::Gone,
    }
}

#[cfg(any(feature = "serve", feature = "desktop"))]
mod flush {
    use super::*;
    use crate::{machines, sink::Sink};
    use serde_json::{json, Value};
    use std::time::{Duration, Instant};

    /// How often a held flag is tried while nothing says its server is back.
    const POLL: Duration = Duration::from_secs(30);
    /// A stopped sandbox costs a login per try, so a dead one is tried every
    /// few minutes at most. The app's reconnect skips the wait.
    const BACKOFF_CAP: Duration = Duration::from_secs(300);

    static BACKOFF: LazyLock<Mutex<HashMap<String, (Instant, Duration)>>> = LazyLock::new(Default::default);

    /// What `held_flags_changed` carries: everything still held, and the rows
    /// a flush just wrote, as their servers answered them.
    #[derive(Debug, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Changed {
        pub held: Vec<Held>,
        pub landed: Vec<Landed>,
    }

    #[derive(Debug, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Landed {
        pub server: String,
        pub item: Value,
        /// Why a held settle's worktree removal failed, for the app's notice;
        /// the settle itself landed and is not tried again.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub worktree_error: Option<String>,
    }

    /// Tells every client what is held now.
    pub async fn announce(sink: &Sink, landed: Vec<Landed>) {
        let changed = Changed { held: shown().await, landed };
        if let Err(e) = sink.emit("held_flags_changed", &changed) {
            eprintln!("[held flags emit err] {e}");
        }
        // Off the caller: a bot's server can be slow to answer, or down.
        tokio::spawn(mirror());
    }

    /// What each bot's server last took from here, kept across restarts so a
    /// flag dropped while this server was down is still taken back there.
    async fn sent_path() -> anyhow::Result<std::path::PathBuf> {
        Ok(store::get_home_app_dir().await?.join("held-mirrored.json"))
    }

    /// One mirror round at a time, so an older list never lands after a newer.
    static MIRRORING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Sends each bot's server the flags held here for its tasks, where they
    /// moved since it last took them; an empty list takes them back. Retried
    /// on every poll until it answers.
    async fn mirror() {
        let _round = MIRRORING.lock().await;
        let Ok(path) = sent_path().await else { return };
        let mut sent: HashMap<String, Vec<Held>> = store::read_json(&path).await.unwrap_or_default();
        let mut want: HashMap<String, Vec<Held>> = HashMap::new();
        for h in list().await {
            if let Some(bot) = h.bot.clone() {
                want.entry(bot).or_default().push(h);
            }
        }
        let mut bots: Vec<String> = want.keys().chain(sent.keys()).cloned().collect();
        bots.sort();
        bots.dedup();
        if bots.is_empty() {
            return;
        }
        let Ok((token, _)) = crate::serve::mint_token().await else { return };
        let source = crate::serve::server_id(&token);
        let machines = machines::load().await;
        let mut moved = false;
        for bot in bots {
            let held = want.remove(&bot).unwrap_or_default();
            if sent.get(&bot).cloned().unwrap_or_default() == held {
                continue;
            }
            let Some(saved) = machines.iter().find(|m| m.id == bot) else {
                // Removed: nothing will reach it again, so nothing is owed it.
                sent.remove(&bot);
                moved = true;
                continue;
            };
            if saved.off {
                continue;
            }
            let args = json!({ "source": source, "held": held });
            match tokio::time::timeout(machines::SWEEP, machines::call(saved, "mirror_held_flags", args)).await {
                Ok(Ok(_)) => {}
                // A server from before #1932 cannot take them; asking again changes nothing.
                Ok(Err(e)) if e.contains("unknown command") => {}
                Ok(Err(e)) => {
                    eprintln!("[held mirror err] {}: {e}", saved.name);
                    continue;
                }
                Err(_) => continue,
            }
            if held.is_empty() {
                sent.remove(&bot);
            } else {
                sent.insert(bot, held);
            }
            moved = true;
        }
        if moved {
            if let Err(e) = async { store::write_atomic(&path, serde_json::to_string_pretty(&sent)?).await }.await {
                eprintln!("[held mirror err] {e:#}");
            }
        }
    }

    /// The serve command `mirror_held_flags`: another server's flags for this
    /// one's bots' tasks.
    pub async fn take_mirror_and_announce(source: String, held: Vec<Held>, sink: Sink) -> Result<(), String> {
        if take_mirror(&source, held).await.map_err(|e| format!("{e:#}"))? {
            announce(&sink, Vec::new()).await;
        }
        Ok(())
    }

    /// The serve command `hold_session_flags`: the app's Set aside on a row
    /// whose server is not connected.
    pub async fn hold_and_announce(
        machine: String,
        session_id: String,
        aside: bool,
        pinned: Option<bool>,
        bot: Option<String>,
        via: Option<Via>,
        sink: Sink,
    ) -> Result<Held, String> {
        let held = hold(&machine, &session_id, aside, pinned, bot, via).await.map_err(|e| format!("{e:#}"))?;
        announce(&sink, Vec::new()).await;
        Ok(held)
    }

    /// The serve command `hold_session_settle`: a bot task's PR merged from here
    /// while its server is down.
    pub async fn hold_settle_and_announce(
        machine: String,
        session_id: String,
        remove_worktree: bool,
        bot: Option<String>,
        via: Option<Via>,
        sink: Sink,
    ) -> Result<Held, String> {
        let held = hold_settle(&machine, &session_id, remove_worktree, bot, via).await.map_err(|e| format!("{e:#}"))?;
        announce(&sink, Vec::new()).await;
        Ok(held)
    }

    /// The serve command `unhold_session_flags`.
    pub async fn unhold_and_announce(session_id: String, sink: Sink) -> Result<Option<Held>, String> {
        let dropped = unhold(&session_id).await.map_err(|e| format!("{e:#}"))?;
        if dropped.is_some() {
            announce(&sink, Vec::new()).await;
        }
        Ok(dropped)
    }

    /// The serve command `release_held_flag`.
    pub async fn release_and_announce(session_id: String, at: String, sink: Sink) -> Result<Released, String> {
        let released = release(&session_id, &at).await.map_err(|e| format!("{e:#}"))?;
        if released == Released::Held {
            announce(&sink, Vec::new()).await;
        }
        Ok(released)
    }

    /// Runs for the life of the server. A file read per tick while nothing is
    /// held.
    pub async fn run(sink: Sink) {
        let mut tick = tokio::time::interval(POLL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            flush(&sink, None).await;
            mirror().await;
        }
    }

    /// The serve command `flush_held_flags`: `machine` just connected to the
    /// app, so its flags go now, whatever the backoff said.
    pub async fn flush_now(machine: String, sink: Sink) {
        BACKOFF.lock().unwrap_or_else(|e| e.into_inner()).remove(&machine);
        flush(&sink, Some(&machine)).await;
    }

    /// How this server writes to a held flag's machine.
    #[derive(Clone, Copy)]
    enum Reach<'a> {
        /// One in `servers.json` here.
        Direct(&'a machines::Saved),
        /// Machine `.1` of that server, which this one holds no token for.
        Relayed(&'a machines::Saved, &'a str),
    }

    impl<'a> Reach<'a> {
        /// The server this connects to.
        fn server(self) -> &'a machines::Saved {
            match self {
                Reach::Direct(saved) | Reach::Relayed(saved, _) => saved,
            }
        }

        async fn call(self, cmd: &str, args: Value) -> Result<Value, String> {
            let answer = async {
                match self {
                    Reach::Direct(saved) => machines::call(saved, cmd, args).await,
                    Reach::Relayed(parent, machine) => machines::call_via(parent, machine, cmd, args).await,
                }
            };
            tokio::time::timeout(machines::SWEEP, answer)
                .await
                .unwrap_or_else(|_| Err(format!("{} did not answer in time", self.server().name)))
        }
    }

    /// How to write to machine `id`: itself where `servers.json` lists it,
    /// else through the server the app follows it by. A machine the app
    /// follows is in no list here, and was once taken for one removed, so
    /// a bot's task held on a stopped sandbox reverted at the next poll.
    fn reach_of<'a>(machines: &'a [machines::Saved], id: &str, via: Option<&'a Via>) -> Option<Reach<'a>> {
        if let Some(saved) = machines.iter().find(|m| m.id == id) {
            return Some(Reach::Direct(saved));
        }
        let via = via?;
        machines.iter().find(|m| m.id == via.parent).map(|parent| Reach::Relayed(parent, &via.machine))
    }

    /// Whether `session_id` on `reach` is still idle and unsettled on `head`,
    /// the branch its PR merged from. `None` where the machine does not answer.
    async fn still_on(reach: Reach<'_>, session_id: &str, head: &str) -> Option<bool> {
        let ask = |cmd: &'static str, args: Value| async move { reach.call(cmd, args).await.ok() };
        let row = ask("session_index_item", json!({ "sessionId": session_id })).await?;
        let Ok(Some(item)) = serde_json::from_value::<Option<crate::store::SessionIndexItem>>(row) else {
            return Some(false);
        };
        if item.archived || item.status == crate::store::SessionStatus::InProgress {
            return Some(false);
        }
        let observed = if item.worktree_removed {
            None
        } else {
            let status = ask("work_status", json!({ "cwd": item.cwd })).await?;
            status.get("branch").and_then(Value::as_str).map(str::to_string)
        };
        Some(crate::store::session_branch(&item, observed.as_deref()).as_deref() == Some(head))
    }

    /// Whether the session's worktree holds nothing unsaved. One that does, or
    /// that its server cannot say of, stays: the merge was a while ago, so the
    /// app offers the delete once the row lands.
    async fn spare(reach: Reach<'_>, session_id: &str) -> bool {
        let Ok(cost) = reach.call("worktree_disposition", json!({ "sessionId": session_id })).await else { return false };
        serde_json::from_value::<crate::git::WorktreeDisposition>(cost).is_ok_and(|cost| !cost.holds_work())
    }

    /// Writes each held flag to its server, `only` that machine's where given.
    /// A reconnect's flush and the timer's can overlap; each machine's lock
    /// and the re-read under it keep one flag from being written twice.
    async fn flush(sink: &Sink, only: Option<&str>) {
        let mut ids: Vec<String> = list().await.into_iter().map(|h| h.machine).collect();
        ids.sort();
        ids.dedup();
        ids.retain(|id| only.is_none_or(|m| m == id));
        if ids.is_empty() {
            return;
        }
        let machines = machines::load().await;
        let mut landed = Vec::new();
        let mut moved = false;
        for id in ids {
            let lock = machine_lock(&id);
            let _writing = lock.lock().await;
            let mine: Vec<Held> = list().await.into_iter().filter(|h| h.machine == id).collect();
            let mut done: Vec<Held> = Vec::new();
            let via = mine.iter().find_map(|h| h.via.clone());
            match reach_of(&machines, &id, via.as_ref()) {
                // Removed, token and all, or the server it was reached through
                // is: nothing will ever reach it again.
                None => done = mine,
                Some(reach) => {
                    let now = Instant::now();
                    let waiting = BACKOFF.lock().unwrap_or_else(|e| e.into_inner()).get(&id).is_some_and(|(at, _)| now < *at);
                    if reach.server().off || waiting {
                        continue;
                    }
                    for held in mine {
                        // A card merge's settle lands only on the task as it was merged.
                        if let Some(head) = &held.head {
                            match still_on(reach, &held.session_id, head).await {
                                Some(true) => {}
                                Some(false) => {
                                    done.push(held);
                                    continue;
                                }
                                // Not answering: waits like any failed write, so a
                                // sleeping machine is not asked every poll.
                                None => {
                                    let mut backoff = BACKOFF.lock().unwrap_or_else(|e| e.into_inner());
                                    let wait = backoff.get(&id).map_or(POLL, |(_, w)| (*w * 2).min(BACKOFF_CAP));
                                    backoff.insert(id.clone(), (now + wait, wait));
                                    break;
                                }
                            }
                        }
                        let args = json!({
                            "sessionId": held.session_id,
                            "aside": held.aside,
                            "pinned": held.pinned,
                            "archived": held.archived,
                        });
                        let call = |cmd: &'static str, args: Value| reach.call(cmd, args);
                        match call("set_session_flags", args).await {
                            Ok(mut item) => {
                                // Tried once: the settle landed, and a refused
                                // removal is no reason to settle again. The
                                // app says it failed, as it does for its own.
                                let mut worktree_error = None;
                                if held.remove_worktree && !item.is_null() && spare(reach, &held.session_id).await {
                                    match call("remove_session_worktree", json!({ "sessionId": held.session_id })).await {
                                        Ok(moved) => item = moved,
                                        Err(e) => worktree_error = Some(e),
                                    }
                                }
                                BACKOFF.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                                // Null is a session that server no longer has:
                                // nothing left to write it to.
                                if !item.is_null() {
                                    landed.push(Landed { server: id.clone(), item, worktree_error });
                                }
                                note_landed(&held);
                                done.push(held);
                            }
                            Err(e) => {
                                let mut backoff = BACKOFF.lock().unwrap_or_else(|e| e.into_inner());
                                let wait = backoff.get(&id).map_or(POLL, |(_, w)| (*w * 2).min(BACKOFF_CAP));
                                backoff.insert(id.clone(), (now + wait, wait));
                                eprintln!("[held flags err] {}: {e}", reach.server().name);
                                break;
                            }
                        }
                    }
                }
            }
            if done.is_empty() {
                continue;
            }
            // Only the flag as it was sent: one pressed again meanwhile is
            // newer than what landed, and goes on the next flush.
            match edit(|list| list.retain(|h| !done.contains(h))).await {
                Ok(_) => moved = true,
                Err(e) => eprintln!("[held flags err] {e:#}"),
            }
        }
        if moved {
            announce(sink, landed).await;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn saved(id: &str) -> machines::Saved {
            serde_json::from_value(json!({ "id": id, "name": id, "url": "ws://127.0.0.1:1" })).unwrap()
        }

        /// A bot's task machine the app follows through the bot's server is
        /// written through that server, and dropped only once it is gone.
        #[test]
        fn a_relayed_machine_is_reached_through_its_server() {
            let list = [saved("vps")];
            let via = Via { parent: "vps".into(), machine: "box".into() };
            assert!(matches!(reach_of(&list, "vps", None), Some(Reach::Direct(s)) if s.id == "vps"));
            assert!(matches!(reach_of(&list, "via-1", Some(&via)), Some(Reach::Relayed(s, "box")) if s.id == "vps"));
            assert!(reach_of(&list, "via-1", None).is_none());
            assert!(reach_of(&[], "via-1", Some(&via)).is_none());
        }
    }
}

#[cfg(any(feature = "serve", feature = "desktop"))]
pub use flush::{
    announce, flush_now, hold_and_announce, hold_settle_and_announce, release_and_announce, run, take_mirror_and_announce,
    unhold_and_announce,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn aside(session_id: &str) -> Held {
        Held {
            machine: "m".into(),
            session_id: session_id.into(),
            aside: Some(true),
            pinned: None,
            archived: None,
            remove_worktree: false,
            head: None,
            at: "2026-11-14T00:00:00Z".into(),
            bot: None,
            via: None,
        }
    }

    #[test]
    fn a_held_flag_reads_back_as_written() {
        let held = Held { pinned: Some(false), ..aside("s") };
        let wire = serde_json::to_value(&held).unwrap();
        assert_eq!(wire["sessionId"], "s");
        assert_eq!(wire["pinned"], false);
        assert!(wire.get("archived").is_none() && wire.get("removeWorktree").is_none());
        assert_eq!(serde_json::from_value::<Held>(wire).unwrap(), held);
        // Bringing back takes no pin, and says none.
        let back = Held { pinned: None, aside: Some(false), ..held };
        assert!(serde_json::to_value(&back).unwrap().get("pinned").is_none());
    }

    /// A file from before held settles still reads, and a settle says nothing
    /// about set aside.
    #[test]
    fn a_held_settle_reads_back_and_older_files_still_parse() {
        let old: Held = serde_json::from_str(r#"{"machine":"m","sessionId":"s","aside":true,"at":"t"}"#).unwrap();
        assert_eq!((old.aside, old.archived, old.remove_worktree), (Some(true), None, false));
        let settle = Held { aside: None, archived: Some(true), remove_worktree: true, ..aside("s") };
        let wire = serde_json::to_value(&settle).unwrap();
        assert!(wire.get("aside").is_none());
        assert_eq!(wire["archived"], true);
        assert_eq!(wire["removeWorktree"], true);
        assert_eq!(serde_json::from_value::<Held>(wire).unwrap(), settle);
    }

    /// A send's undo goes only where the flush wrote that very flag, and once.
    #[test]
    fn only_the_flag_a_flush_wrote_reads_as_landed() {
        let held = aside("landed-test");
        note_landed(&held);
        assert_eq!(took_landed("landed-test", "2026-11-14T00:00:01Z"), Released::Gone);
        assert_eq!(took_landed("landed-test", &held.at), Released::Landed);
        assert_eq!(took_landed("landed-test", &held.at), Released::Gone);
    }
}
