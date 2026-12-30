//! Reading other bots' memory, for a bot whose own came up empty (#1967).
//! Bots on this machine are always looked in. A bot on another machine is
//! looked in only where that machine and this one are linked to the same org
//! at drayhq.com: bots belong to no org, the machines they run on do, and a
//! reader in two orgs must never have one org's memory read into the other.
//!
//! Read-only on every side: nothing here opens a file for writing.
//!
//! The org check is the reader's scoping, not a lock. A machine reached here is
//! one this machine holds a token for, which already lets it start a session
//! there and read any file, so the far side trusts the org it is told as it
//! trusts the token. Both sides check it, so neither alone leaks across orgs.

use std::path::{Component, Path};

use anyhow::{bail, Result};
use dray_proto::{BotMemory, BotMemoryBot, BotMemoryFile, Response};
use serde_json::{json, Value};

use super::{bots_here, role, same_name, Bot, MEMORY};
use crate::{sink::Sink, store};

/// The serve command a machine asks another's bots through.
const COMMAND: &str = "bot_memory";
/// Past these a folder or file is not read: memory is capped at 4k a file,
/// so a folder this large is something else kept there.
const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 64 * 1024;
/// A search shows this many files per bot, and this many lines per file.
const FILES_SHOWN: usize = 10;
const LINES_SHOWN: usize = 3;
const LINE_CAP: usize = 240;

/// `dray bot memory`: this machine's bots, then every machine of this org's.
pub async fn answer(ask: BotMemory, sink: &Sink) -> Result<Response> {
    if ask.file.is_some() && ask.bots.len() != 1 {
        bail!("name the one bot whose file to read: `dray bot memory read <bot> <file>`");
    }
    let exclude = match ask.from_session_id.as_deref() {
        Some(id) => match store::get_session_index_item(id).await? {
            Some(item) => super::bot_at(&item.cwd).await.map(|b| b.id),
            None => None,
        },
        None => None,
    };
    let mut found = look_here(&ask, exclude.as_deref()).await;
    let (theirs, skipped) = look_elsewhere(&ask, exclude.as_deref(), sink).await;
    for bot in theirs {
        // A machine listed twice, or this one listed as a machine, answers
        // bots already found.
        if !found.iter().any(|b| b.id == bot.id) {
            found.push(bot);
        }
    }
    if let Some(file) = &ask.file {
        found = vec![the_one(found, &ask.bots[0], file)?];
    }
    Ok(Response::BotMemory { bots: found, skipped })
}

/// [`answer`] for this machine's bots alone, for the MCP service, which asks
/// each server the person may use on its own.
pub async fn here(ask: BotMemory) -> Result<Response> {
    let mut found = look_here(&ask, None).await;
    if let (Some(file), [bot]) = (&ask.file, ask.bots.as_slice()) {
        found = vec![the_one(found, bot, file)?];
    } else if ask.file.is_some() {
        bail!("name the one bot whose file to read");
    }
    Ok(Response::BotMemory { bots: found, skipped: vec![] })
}

/// A read's bot: exactly one matched, and it holds the file.
fn the_one(found: Vec<BotMemoryBot>, key: &str, file: &str) -> Result<BotMemoryBot> {
    match found.as_slice() {
        [] => bail!("no other bot named {key:?} in this org — `dray bot memory ls` lists them"),
        [one] if one.files.is_empty() => {
            bail!("{} has no memory file {file:?} — `dray bot memory ls --bot {}` lists its files", one.name, one.id)
        }
        [_] => Ok(found.into_iter().next().expect("one")),
        several => bail!(
            "{} bots are named {key:?} — name one by id: {}",
            several.len(),
            several
                .iter()
                .map(|b| match &b.machine {
                    Some(m) => format!("{} (on {m})", b.id),
                    None => format!("{} (here)", b.id),
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// The serve command [`COMMAND`]: this machine's bots, for a machine linked to
/// `org`. Refused where this one is linked to no org or another.
pub async fn answer_far(
    org: String,
    query: String,
    bots: Vec<String>,
    file: Option<String>,
    exclude: Option<String>,
    sink: &Sink,
) -> Result<Value, String> {
    match org_id(sink).await {
        None => return Err("not linked to an org".into()),
        Some(ours) if ours != org => return Err("linked to another org".into()),
        Some(_) => {}
    }
    let ask = BotMemory { from_session_id: None, query, bots, file };
    let found = look_here(&ask, exclude.as_deref()).await;
    Ok(json!({ "org": org, "bots": found }))
}

/// The org this machine is linked to, checked with the site at most once a
/// minute, so an unlink there stops answers within one.
async fn org_id(sink: &Sink) -> Option<String> {
    crate::org_link::state(sink).await.linked.map(|l| l.org.id)
}

/// This machine's bots that `ask` names, bar `exclude`.
async fn look_here(ask: &BotMemory, exclude: Option<&str>) -> Vec<BotMemoryBot> {
    let words = words(&ask.query);
    let mut out = Vec::new();
    for bot in bots_here().await {
        if Some(bot.id.as_str()) == exclude || !named(&bot, &ask.bots) {
            continue;
        }
        let files = match &ask.file {
            Some(file) => read_one(&bot, file).await.into_iter().collect(),
            None => search(&bot, &words).await,
        };
        // A search lists only bots it found something in; a listing every bot.
        if files.is_empty() && !words.is_empty() && ask.file.is_none() {
            continue;
        }
        out.push(BotMemoryBot { role: role(&bot).await, id: bot.id, name: bot.name, machine: None, files });
    }
    out
}

fn named(bot: &Bot, keys: &[String]) -> bool {
    keys.is_empty() || keys.iter().any(|k| k.trim() == bot.id || same_name(&bot.name, k))
}

/// Every machine this one reaches, asked at once, where both are in one org.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn look_elsewhere(ask: &BotMemory, exclude: Option<&str>, sink: &Sink) -> (Vec<BotMemoryBot>, Vec<String>) {
    use crate::machines;
    let list: Vec<_> = machines::load().await.into_iter().filter(|m| !m.off).collect();
    if list.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let Some(org) = org_id(sink).await else {
        let names: Vec<_> = list.iter().map(|m| m.name.as_str()).collect();
        let why = "this machine is not linked to an org, so no other machine counts as in it (`dray login` links it)";
        return (Vec::new(), vec![format!("{}: {why}", names.join(", "))]);
    };
    let args = json!({
        "org": org, "query": ask.query, "bots": ask.bots, "file": ask.file, "exclude": exclude,
    });
    let asks = list.iter().map(|m| machines::swept(m, COMMAND, args.clone()));
    let mut found = Vec::new();
    let mut skipped = Vec::new();
    for (machine, answer) in list.iter().zip(futures_util::future::join_all(asks).await) {
        match answer {
            Ok(answer) => match their_bots(answer, &org) {
                Some(bots) => found.extend(bots.into_iter().map(|mut b| {
                    b.machine = Some(machine.name.clone());
                    b
                })),
                None => skipped.push(format!("{}: answered for another org", machine.name)),
            },
            Err(e) if e.contains(&format!("unknown command {COMMAND}")) => {
                skipped.push(format!("{}: its Dray is too old to search", machine.name))
            }
            Err(e) => skipped.push(format!("{}: {}", machine.name, e.trim_start_matches(&format!("{}: ", machine.name)))),
        }
    }
    (found, skipped)
}

#[cfg(not(any(feature = "serve", feature = "desktop")))]
async fn look_elsewhere(_: &BotMemory, _: Option<&str>, _: &Sink) -> (Vec<BotMemoryBot>, Vec<String>) {
    (Vec::new(), Vec::new())
}

/// A far machine's bots, only where it says it answered for `org`.
fn their_bots(answer: Value, org: &str) -> Option<Vec<BotMemoryBot>> {
    if answer["org"].as_str() != Some(org) {
        return None;
    }
    serde_json::from_value(answer["bots"].clone()).ok()
}

fn words(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in query.split_whitespace().map(str::to_lowercase) {
        if !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

/// `bot`'s memory files: all of them, newest first, with no words; else those
/// holding any word, most words first.
async fn search(bot: &Bot, words: &[String]) -> Vec<BotMemoryFile> {
    let dir = Path::new(&bot.path).join(MEMORY);
    let mut scored = Vec::new();
    for (name, text) in files_in(&dir).await {
        let hay = format!("{name}\n{text}").to_lowercase();
        let score = words.iter().filter(|w| hay.contains(w.as_str())).count();
        if !words.is_empty() && score == 0 {
            continue;
        }
        let lines = text
            .lines()
            .filter(|line| !words.is_empty() && words.iter().any(|w| line.to_lowercase().contains(w.as_str())))
            .filter(|line| !line.trim_start().starts_with("description:"))
            .take(LINES_SHOWN)
            .map(|line| clip(line.trim()))
            .collect();
        scored.push((score, BotMemoryFile { description: description(&text), name, lines, text: None }));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.name.cmp(&a.1.name)));
    let shown = if words.is_empty() { MAX_FILES } else { FILES_SHOWN };
    scored.into_iter().take(shown).map(|(_, f)| f).collect()
}

fn clip(line: &str) -> String {
    match line.char_indices().nth(LINE_CAP) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_string(),
    }
}

/// Every readable text file under `dir`, by its path there. Links are never
/// followed, so a bot's memory can only ever be its own folder.
async fn files_in(dir: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(at) = stack.pop() {
        let Ok(mut entries) = tokio::fs::read_dir(&at).await else { continue };
        while let Ok(Some(entry)) = entries.next_entry().await {
            if out.len() >= MAX_FILES {
                return out;
            }
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(meta) = tokio::fs::symlink_metadata(&path).await else { continue };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() && meta.len() <= MAX_BYTES {
                let Ok(text) = tokio::fs::read_to_string(&path).await else { continue };
                let name = path.strip_prefix(dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                out.push((name, text));
            }
        }
    }
    out
}

/// One file of `bot`'s memory, whole. `None` for a name reaching outside the
/// folder, a link, or no such file.
async fn read_one(bot: &Bot, file: &str) -> Option<BotMemoryFile> {
    let relative = Path::new(file);
    if file.is_empty() || !relative.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let dir = Path::new(&bot.path).join(MEMORY);
    let path = dir.join(relative);
    let meta = tokio::fs::symlink_metadata(&path).await.ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    // A linked folder on the way in would lead out too.
    let (real_dir, real) = (tokio::fs::canonicalize(&dir).await.ok()?, tokio::fs::canonicalize(&path).await.ok()?);
    if !real.starts_with(&real_dir) {
        return None;
    }
    let text = tokio::fs::read_to_string(&real).await.ok()?;
    Some(BotMemoryFile { name: file.replace('\\', "/"), description: description(&text), lines: Vec::new(), text: Some(text) })
}

/// The frontmatter's `description`, as every memory starts.
fn description(text: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    lines
        .take_while(|l| l.trim() != "---")
        .find_map(|l| l.trim().strip_prefix("description:"))
        .map(|d| d.trim().trim_matches(['"', '\'']).to_string())
        .filter(|d| !d.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(dir: &Path) -> Bot {
        Bot {
            id: "b1".into(),
            name: "Ops".into(),
            path: dir.to_string_lossy().into(),
            created: String::new(),
            avatar: None,
            welcome: None,
            greeting: Vec::new(),
            order: None,
            space: None,
            takes_space: false,
            auto_merge: None,
            first_pick: None,
            unknown: Default::default(),
        }
    }

    /// A bot folder with two memories, removed when dropped.
    struct Folder(std::path::PathBuf);
    impl Folder {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn folder() -> Folder {
        let dir = Folder(std::env::temp_dir().join(format!("dray-recall-{}", uuid::Uuid::now_v7())));
        let memory = dir.path().join(MEMORY);
        std::fs::create_dir_all(&memory).unwrap();
        std::fs::write(
            memory.join("2026-01-02-billing.md"),
            "---\ndescription: Billing code lives in the payments repo\n---\n\nPricing changes land in payments.\nNothing else.\n",
        )
        .unwrap();
        std::fs::write(memory.join("2026-03-04-deploys.md"), "---\ndescription: \"Deploys go out on Tuesdays\"\n---\n").unwrap();
        dir
    }

    #[tokio::test]
    async fn search_finds_any_word_and_shows_its_lines() {
        let dir = folder();
        let found = search(&bot(dir.path()), &words("PRICING tuesdays")).await;
        assert_eq!(found.len(), 2);
        let billing = found.iter().find(|f| f.name == "2026-01-02-billing.md").unwrap();
        assert_eq!(billing.description.as_deref(), Some("Billing code lives in the payments repo"));
        assert_eq!(billing.lines, vec!["Pricing changes land in payments."]);
        assert!(search(&bot(dir.path()), &words("kubernetes")).await.is_empty());
    }

    #[tokio::test]
    async fn a_listing_is_every_file_newest_first() {
        let dir = folder();
        let names: Vec<_> = search(&bot(dir.path()), &[]).await.into_iter().map(|f| f.name).collect();
        assert_eq!(names, vec!["2026-03-04-deploys.md", "2026-01-02-billing.md"]);
    }

    #[tokio::test]
    async fn a_read_stays_inside_the_memory_folder() {
        let dir = folder();
        std::fs::write(dir.path().join("AGENTS.md"), "secret rules").unwrap();
        let bot = bot(dir.path());
        let read = read_one(&bot, "2026-03-04-deploys.md").await.unwrap();
        assert_eq!(read.description.as_deref(), Some("Deploys go out on Tuesdays"));
        assert!(read.text.unwrap().contains("Tuesdays"));
        assert!(read_one(&bot, "../AGENTS.md").await.is_none());
        assert!(read_one(&bot, &dir.path().join("AGENTS.md").to_string_lossy()).await.is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("AGENTS.md"), dir.path().join(MEMORY).join("link.md")).unwrap();
            assert!(read_one(&bot, "link.md").await.is_none());
            let names: Vec<_> = search(&bot, &[]).await.into_iter().map(|f| f.name).collect();
            assert!(!names.contains(&"link.md".to_string()));
        }
    }

    #[test]
    fn a_far_answer_counts_only_for_our_org() {
        let answer = json!({ "org": "org-a", "bots": [{ "id": "x", "name": "Ops", "files": [] }] });
        assert_eq!(their_bots(answer.clone(), "org-a").unwrap()[0].name, "Ops");
        assert!(their_bots(answer, "org-b").is_none());
        assert!(their_bots(json!({ "bots": [] }), "org-a").is_none());
    }

    #[test]
    fn a_read_names_one_bot() {
        let ops = |machine: Option<&str>| BotMemoryBot {
            id: format!("id-{}", machine.unwrap_or("here")),
            name: "Ops".into(),
            machine: machine.map(str::to_string),
            ..Default::default()
        };
        let err = the_one(vec![ops(None), ops(Some("vps"))], "ops", "x.md").unwrap_err().to_string();
        assert!(err.contains("id-here (here)") && err.contains("id-vps (on vps)"), "{err}");
        assert!(the_one(vec![ops(None)], "ops", "x.md").unwrap_err().to_string().contains("no memory file"));
        assert!(the_one(Vec::new(), "ops", "x.md").is_err());
    }
}
