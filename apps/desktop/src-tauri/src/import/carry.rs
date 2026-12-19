//! Importing from another machine. The From machine packs the native files of
//! the sessions it offers ([`import_pack`]), the app carries the pack across
//! in chunks ([`import_read`], [`import_receive`]), and the Onto machine puts
//! the files in its own agents' stores and imports them as its own
//! ([`import_unpack`]). No machine reaches another: the app holds both
//! connections, and a chunk is small enough for any frame limit on the way.
//!
//! Paths move. Each project lands on Onto's folder of the same `origin`, else
//! the same path, else an attached project of the same name, and every `cwd`
//! the native files hold follows it, since that is where each agent resumes.
//! OpenCode keeps no files of its own to carry, so its sessions cross as
//! OpenCode's own export and land through its import, in the new folder.

use super::{antigravity, import_found, known_for, known_ids, opencode, pick, Found, Known, Picked, Roots, IMPORTING};
use crate::harness::Harness;
use crate::projects::basename as basename_of;
use crate::Fail;
use anyhow::{bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const FORMAT: u32 = 1;
const MANIFEST: &str = "import.json";
/// Well under the 16 MiB frame a websocket reader takes by default, once
/// base64 has grown it by a third.
const CHUNK: usize = 3 << 20;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format: u32,
    projects: Vec<PackedProject>,
    sessions: Vec<PackedSession>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackedProject {
    path: String,
    name: String,
    /// `origin`'s URL, which is how the same repo is found under another path.
    remote: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackedSession {
    agent: Agent,
    id: String,
    project: String,
    /// As the native files spell it, which is what gets rewritten.
    cwd: String,
    /// Where `cwd` sits inside the project, `""` at its root.
    within: String,
    /// Unix ms, so Onto orders them as this machine did.
    modified: u64,
    /// Relative to the agent's store, the transcript first. Each sits in the
    /// pack under `<index>/`.
    files: Vec<String>,
}

/// Every agent this build packs and lands, by its wire name below.
pub(super) const AGENTS: [&str; 8] = ["claude", "codex", "pi", "omp", "grok", "fx", "opencode", "antigravity"];
/// What a machine that sends no list lands; anything else in its pack fails
/// the whole manifest there. Import shipped in no release before the list, so
/// such a machine is a main build from before fx, which reads these five.
pub(super) const UNLISTED: [&str; 5] = ["claude", "codex", "pi", "omp", "grok"];

/// `harness`'s wire name in a pack, where import reads it at all.
pub(super) fn wire_name(harness: Harness) -> Option<&'static str> {
    Some(match harness {
        Harness::ClaudeCode => "claude",
        Harness::Codex => "codex",
        Harness::Pi => "pi",
        Harness::Omp => "omp",
        Harness::Grok => "grok",
        Harness::Fx => "fx",
        Harness::OpenCode => "opencode",
        Harness::Antigravity => "antigravity",
        _ => return None,
    })
}

/// The agent by name rather than [`Harness`], so the manifest's wire names stay
/// fixed whatever `Harness` serializes as.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
enum Agent {
    Claude,
    Codex,
    Pi,
    Omp,
    Grok,
    Fx,
    /// Keeps no files of its own; its sessions cross as OpenCode's export.
    Opencode,
    Antigravity,
}

impl From<Agent> for Harness {
    fn from(agent: Agent) -> Self {
        match agent {
            Agent::Claude => Harness::ClaudeCode,
            Agent::Codex => Harness::Codex,
            Agent::Pi => Harness::Pi,
            Agent::Omp => Harness::Omp,
            Agent::Grok => Harness::Grok,
            Agent::Fx => Harness::Fx,
            Agent::Opencode => Harness::OpenCode,
            Agent::Antigravity => Harness::Antigravity,
        }
    }
}

impl Agent {
    fn of(harness: Harness) -> Self {
        match harness {
            Harness::ClaudeCode => Self::Claude,
            Harness::Codex => Self::Codex,
            Harness::Pi => Self::Pi,
            Harness::Grok => Self::Grok,
            Harness::Fx => Self::Fx,
            Harness::OpenCode => Self::Opencode,
            Harness::Antigravity => Self::Antigravity,
            _ => Self::Omp,
        }
    }

    /// The folder its files sit under, `None` for OpenCode, which keeps none.
    fn root(self, roots: &Roots) -> Option<&Path> {
        match self {
            Self::Claude => Some(&roots.claude),
            Self::Codex => Some(&roots.codex),
            Self::Pi => Some(&roots.pi),
            Self::Omp => Some(&roots.omp),
            Self::Grok => Some(&roots.grok),
            Self::Fx => Some(&roots.fx),
            Self::Opencode => None,
            Self::Antigravity => Some(&roots.antigravity),
        }
    }
}

/// What [`import_pack`] answers: the pack waiting to be read.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPack {
    pub token: String,
    pub bytes: u64,
    pub sessions: u32,
}

/// Packs what [`super::import_scan`] offers in `projects` for an import onto
/// another machine, whose [`super::import_known`] is `onto`.
pub async fn import_pack(projects: Vec<String>, onto: Option<Known>) -> Result<ImportPack, Fail> {
    let roots = Roots::here().await?;
    let picked = pick(projects, roots.clone(), known_for(onto).await?).await?;
    let mut manifest = Manifest { format: FORMAT, projects: Vec::new(), sessions: Vec::new() };
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let exports = pack_dir("exports").await?.join(uuid::Uuid::now_v7().simple().to_string());
    private_dir(&exports)?;
    for (project, found) in picked {
        if !manifest.projects.iter().any(|p| p.path == project) {
            let remote = origin(Path::new(&project)).await;
            manifest.projects.push(PackedProject { name: basename_of(&project), path: project.clone(), remote });
        }
        let agent = Agent::of(found.harness);
        let index = manifest.sessions.len();
        let (rel, path) = match agent.root(&roots) {
            Some(root) => {
                let Ok(rel) = found.path.strip_prefix(root) else { continue };
                (rel.to_string_lossy().replace('\\', "/"), found.path.clone())
            }
            None => {
                let rel = format!("{}.json", found.id);
                let path = exports.join(index.to_string()).join(&rel);
                std::fs::create_dir_all(path.parent().context("an export has a folder")?).context("could not make the exports' folder")?;
                if let Err(e) = opencode::export_to(&found, &path).await {
                    eprintln!("[import] could not export OpenCode session {}: {e:#}", found.id);
                    continue;
                }
                (rel, path)
            }
        };
        let mut list = vec![rel.clone()];
        // Claude Code keeps a session's subagents and big tool results in a
        // folder named for it beside the transcript.
        let folder = found.path.with_extension("");
        if agent == Agent::Claude && folder.is_dir() {
            let stem = rel.trim_end_matches(".jsonl");
            list.extend(crate::archive::walk(&folder)?.into_iter().map(|f| format!("{stem}/{f}")));
        }
        // grok's transcript is one file of a folder its resume reads whole.
        // Lock files and background shells' output are this machine's alone.
        if agent == Agent::Grok {
            if let (Some(dir), Some((stem, _))) = (found.path.parent(), rel.rsplit_once('/')) {
                list.extend(
                    crate::archive::walk(dir)?
                        .into_iter()
                        .filter(|f| !f.ends_with(".lock") && !f.starts_with("terminal/") && f != "updates.jsonl")
                        .map(|f| format!("{stem}/{f}")),
                );
            }
        }
        // fx's log sits in the session's own folder with its stored results.
        // Its `lock` names the process holding it, so it stays behind.
        if let (Agent::Fx, Some(dir), Some((id, _))) = (agent, found.path.parent(), rel.split_once('/')) {
            let rest = crate::archive::walk(dir)?.into_iter().filter(|f| f != "log.jsonl" && f != "lock");
            list.extend(rest.map(|f| format!("{id}/{f}")));
        }
        // agy resumes a conversation out of its database; the log is read
        // only by this import. Its `brain/` folder holds the rest the agent
        // wrote: big tool outputs, artifacts.
        if agent == Agent::Antigravity {
            let root = &roots.antigravity;
            let brain = antigravity::brain(root, &found.id);
            let prefix = format!("brain/{}", found.id);
            list.extend(crate::archive::walk(&brain)?.into_iter().map(|f| format!("{prefix}/{f}")).filter(|f| *f != rel));
            for db in antigravity::databases(root, &found.id) {
                if let Ok(rel) = db.strip_prefix(root) {
                    list.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        files.push((format!("{index}/{rel}"), path));
        if let Some(root) = agent.root(&roots) {
            files.extend(list[1..].iter().map(|f| (format!("{index}/{f}"), root.join(f))));
        }
        let cwd = dunce::canonicalize(&found.cwd).unwrap_or_else(|_| PathBuf::from(&found.cwd));
        let within = cwd.strip_prefix(&project).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        manifest.sessions.push(PackedSession {
            agent,
            id: found.id,
            project,
            cwd: found.cwd,
            within,
            modified: found.modified.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
            files: list,
        });
    }

    // One pack at a time per machine: a new one clears whatever an import
    // that never finished left.
    let dir = pack_dir("out").await?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).context("could not make the pack's folder")?;
    let token = uuid::Uuid::new_v4().simple().to_string();
    let path = dir.join(format!("{token}.tgz"));
    let sessions = manifest.sessions.len() as u32;
    let written = path.clone();
    let packed = tokio::task::spawn_blocking(move || write_pack(&manifest, files, &written)).await.context("the packer stopped");
    let _ = std::fs::remove_dir_all(&exports);
    packed??;
    let bytes = std::fs::metadata(&path).context("the pack is gone")?.len();
    Ok(ImportPack { token, bytes, sessions })
}

/// Up to [`CHUNK`] bytes of pack `token` from `offset`, base64. The read that
/// reaches the end deletes the pack.
pub async fn import_read(token: String, offset: u64) -> Result<String, Fail> {
    let path = pack_dir("out").await?.join(pack_name(&token)?);
    let chunk = tokio::task::spawn_blocking(move || -> Result<String> {
        let mut file = std::fs::File::open(&path).context("no such import pack")?;
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(offset))?;
        let mut buf = Vec::with_capacity(CHUNK);
        Read::by_ref(&mut file).take(CHUNK as u64).read_to_end(&mut buf)?;
        if offset + buf.len() as u64 >= len {
            let _ = std::fs::remove_file(&path);
        }
        Ok(base64::engine::general_purpose::STANDARD.encode(buf))
    })
    .await
    .context("the reader stopped")??;
    Ok(chunk)
}

/// Writes a chunk of pack `token` at `offset`; offset 0 starts it afresh.
pub async fn import_receive(token: String, offset: u64, data: String) -> Result<u64, Fail> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).context("not base64")?;
    let dir = pack_dir("in").await?;
    let path = dir.join(pack_name(&token)?);
    let len = tokio::task::spawn_blocking(move || -> Result<u64> {
        if offset == 0 {
            // An abandoned pack is a day old at most.
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let old = entry.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(86_400));
                if old.unwrap_or(false) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let mut file = std::fs::OpenOptions::new().create(true).write(true).truncate(offset == 0).open(&path)?;
        if file.metadata()?.len() != offset {
            bail!("the import pack arrived out of order");
        }
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(&bytes)?;
        Ok(offset + bytes.len() as u64)
    })
    .await
    .context("the writer stopped")??;
    Ok(len)
}

/// Imports pack `token`, received whole, onto this machine.
pub async fn import_unpack(token: String, sink: crate::sink::Sink) -> Result<super::ImportResult, Fail> {
    let _importing = IMPORTING.lock().await;
    let pack = pack_dir("in").await?.join(pack_name(&token)?);
    let staging = pack_dir("staging").await?.join(&token);
    let _ = std::fs::remove_dir_all(&staging);
    private_dir(&staging)?;
    let unpacked = {
        let (pack, staging) = (pack.clone(), staging.clone());
        tokio::task::spawn_blocking(move || -> Result<Manifest> {
            let file = std::fs::File::open(&pack).context("no such import pack")?;
            crate::archive::unpack(file, &staging)?;
            let manifest: Manifest = serde_json::from_slice(&std::fs::read(staging.join(MANIFEST)).context("no manifest")?)
                .context("not an import pack this build reads")?;
            if manifest.format > FORMAT {
                bail!("the import pack is newer than this machine reads; update it");
            }
            Ok(manifest)
        })
        .await
        .context("the unpacker stopped")?
    };
    let _ = std::fs::remove_file(&pack);
    let result = match unpacked {
        Ok(manifest) => place_all(manifest, &staging, &sink).await,
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_dir_all(&staging);
    Ok(result?)
}

async fn place_all(manifest: Manifest, staging: &Path, sink: &crate::sink::Sink) -> Result<super::ImportResult> {
    let roots = Roots::here().await?;
    let known = known_ids().await?;
    let attached: Vec<(String, Option<String>)> = {
        let mut out = Vec::new();
        for project in crate::projects::read_projects().await.unwrap_or_default() {
            let remote = origin(Path::new(&project.path)).await;
            out.push((project.path, remote));
        }
        out
    };
    let mut lands: HashMap<String, Option<String>> = HashMap::new();
    let mut missing = Vec::new();
    for p in &manifest.projects {
        let land = landing(p, &attached);
        if land.is_none() {
            missing.push(p.name.clone());
        }
        lands.insert(p.path.clone(), land);
    }

    let mut picked: Vec<Picked> = Vec::new();
    for (index, s) in manifest.sessions.into_iter().enumerate() {
        if known.dray.contains(&s.id) || known.imported.contains(&s.id) {
            continue;
        }
        let Some(Some(project)) = lands.get(&s.project) else { continue };
        let harness = Harness::from(s.agent);
        let cwd = Some(Path::new(project).join(&s.within)).filter(|p| !s.within.is_empty() && p.is_dir()).unwrap_or_else(|| PathBuf::from(project));
        let cwd = cwd.to_string_lossy().into_owned();
        let placed = match s.agent.root(&roots) {
            Some(root) => put(&s, index, staging, root, &cwd),
            None => take_in(&s, index, staging, &cwd).await,
        };
        match placed {
            Ok(path) => {
                let modified = SystemTime::UNIX_EPOCH + Duration::from_millis(s.modified);
                picked.push((project.clone(), Found { harness, id: s.id, path, cwd, modified }));
            }
            Err(e) => eprintln!("[import] could not place {}: {e:#}", s.id),
        }
    }
    picked.sort_by(|a, b| b.1.modified.cmp(&a.1.modified));
    import_found(picked, missing, true, sink).await
}

/// Where a project from another machine lands here: the attached project
/// with its `origin`, else the folder at its path, else the attached project
/// of its name.
fn landing(p: &PackedProject, attached: &[(String, Option<String>)]) -> Option<String> {
    if let Some(remote) = p.remote.as_deref().map(same_remote) {
        if let Some((path, _)) = attached.iter().find(|(_, r)| r.as_deref().map(same_remote).as_deref() == Some(&remote)) {
            return Some(path.clone());
        }
    }
    if let Ok(here) = dunce::canonicalize(&p.path) {
        if here.is_dir() {
            return Some(here.to_string_lossy().into_owned());
        }
    }
    attached.iter().find(|(path, _)| basename_of(path) == p.name).map(|(path, _)| path.clone())
}

/// A remote URL as host and path, so `git@github.com:a/b.git` and
/// `https://github.com/a/b` match.
fn same_remote(url: &str) -> String {
    let url = url.trim().trim_end_matches('/').trim_end_matches(".git");
    let url = url.split_once("://").map_or(url, |(_, rest)| rest);
    let url = url.rsplit_once('@').map_or(url, |(_, rest)| rest);
    url.replacen(':', "/", 1).to_lowercase()
}

/// Writes one session's files into this machine's store, each `cwd` in them
/// moved to `cwd`, answering where its transcript went. Refuses a transcript
/// already there: this machine has that session natively.
fn put(s: &PackedSession, index: usize, staging: &Path, root: &Path, cwd: &str) -> Result<PathBuf> {
    // agy resumes out of the database, which a conversation can hold here
    // with its log gone.
    if s.agent == Agent::Antigravity && !antigravity::databases(root, &s.id).is_empty() {
        bail!("Antigravity already holds {}", s.id);
    }
    let mut transcript = None;
    for rel in &s.files {
        if !rel.split('/').all(crate::archive::safe_name) {
            bail!("the pack names a path outside its store: {rel}");
        }
        // Claude Code and grok each find a session in its cwd's own folder.
        let dest_rel = match (s.agent, rel.split_once('/')) {
            (Agent::Claude, Some((_, rest))) => format!("{}/{rest}", crate::archive::claude_dir(cwd)),
            (Agent::Grok, Some((_, rest))) => {
                let dir = crate::archive::grok_dir(cwd);
                // Past that grok names the folder by a hash this build can't make.
                if dir.len() > 255 {
                    bail!("{cwd} is too long a path for grok's store");
                }
                format!("{dir}/{rest}")
            }
            _ => rel.clone(),
        };
        let dest = root.join(&dest_rel);
        if transcript.is_none() && dest.exists() {
            bail!("{} is already here", dest.display());
        }
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let from = staging.join(index.to_string()).join(rel);
        // Every fx line ends in a crc over the rest, and fx refuses to load a
        // session with one wrong. It runs a resumed session in the cwd it is
        // handed, whatever its log names, so the log moves byte for byte.
        // agy resumes out of its database alone, so its logs, which only this
        // import reads, can name the new checkout wherever they name a path.
        if rel.ends_with(".jsonl") && s.agent == Agent::Antigravity {
            std::fs::write(&dest, rebased(&std::fs::read_to_string(&from)?, &s.cwd, cwd))?;
        } else if rel.ends_with(".jsonl") && s.agent != Agent::Fx {
            std::fs::write(&dest, moved(&std::fs::read_to_string(&from)?, &s.cwd, cwd))?;
        } else if s.agent == Agent::Grok && rel.ends_with("/summary.json") {
            std::fs::write(&dest, moved_summary(&std::fs::read(&from)?, &s.cwd, cwd))?;
        } else {
            std::fs::copy(&from, &dest)?;
        }
        transcript.get_or_insert(dest);
    }
    let transcript = transcript.context("the pack holds no transcript")?;
    // fx opens a session's `lock` without making it, and answers "Session
    // could not be loaded" where it is missing.
    if s.agent == Agent::Fx {
        std::fs::File::create(transcript.with_file_name("lock"))?;
    }
    Ok(transcript)
}

/// Takes one OpenCode session's export into OpenCode here, in `cwd`,
/// answering the export, which the import then reads. Refuses one OpenCode
/// here already holds, as [`put`] does.
async fn take_in(s: &PackedSession, index: usize, staging: &Path, cwd: &str) -> Result<PathBuf> {
    let rel = s.files.first().context("the pack holds no export")?;
    if !crate::archive::safe_name(rel) {
        bail!("the pack names a path outside its store: {rel}");
    }
    if opencode::holds(&s.id).await {
        bail!("OpenCode already holds {}", s.id);
    }
    let export = staging.join(index.to_string()).join(rel);
    // Paths into the old checkout read as the new one, for Dray's rows and
    // for the agent reading its history once it resumes.
    if s.cwd != cwd {
        let mut body: Value = serde_json::from_slice(&std::fs::read(&export)?).context("OpenCode's export is not JSON")?;
        rebase(&mut body, &s.cwd, cwd);
        std::fs::write(&export, serde_json::to_vec(&body)?)?;
    }
    opencode::take_in(&export, cwd).await?;
    Ok(export)
}

/// Every string in `value` naming `from` or a path under it names `to` instead.
/// The session may come from Windows or land on it, so a path under `from` is
/// matched after either separator and written whole in `to`'s.
fn rebase(value: &mut Value, from: &str, to: &str) {
    match value {
        Value::String(text) => {
            let from = from.trim_end_matches(['/', '\\']);
            let to = to.trim_end_matches(['/', '\\']);
            // A root folder trims to nothing, which every string contains.
            if from.is_empty() {
                return;
            }
            if text == from {
                *text = to.to_string();
            } else if text.contains(from) {
                *text = moved_paths(text, from, to);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rebase(v, from, to)),
        Value::Object(map) => map.values_mut().for_each(|v| rebase(v, from, to)),
        _ => {}
    }
}

/// `body` with every path under `from`, in any string of any line, under `to`
/// instead. Other lines are left byte for byte.
fn rebased(body: &str, from: &str, to: &str) -> String {
    if from == to {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    for line in body.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        match serde_json::from_str::<Value>(text) {
            Ok(mut value) if text.contains(from) => {
                rebase(&mut value, from, to);
                out.push_str(&serde_json::to_string(&value).unwrap_or_else(|_| text.to_string()));
                out.push_str(&line[text.len()..]);
            }
            _ => out.push_str(line),
        }
    }
    out
}

/// `body` with every line's `cwd` (and Codex's `payload.cwd`) that read `from`
/// reading `to`. Other lines are left byte for byte.
fn moved(body: &str, from: &str, to: &str) -> String {
    if from == to {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    for line in body.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        let mut value: Value = match serde_json::from_str(text) {
            Ok(v) if text.contains(from) => v,
            _ => {
                out.push_str(line);
                continue;
            }
        };
        let mut changed = false;
        for holder in [None, Some("payload")] {
            let holder = match holder {
                None => Some(&mut value),
                Some(key) => value.get_mut(key),
            };
            if let Some(slot) = holder.and_then(|h| h.get_mut("cwd")).filter(|c| c.as_str() == Some(from)) {
                *slot = Value::String(to.to_string());
                changed = true;
            }
        }
        if changed {
            out.push_str(&serde_json::to_string(&value).unwrap_or_else(|_| text.to_string()));
            out.push_str(&line[text.len()..]);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// grok's `summary.json` with its `info.cwd` reading `to`, where it read `from`.
fn moved_summary(body: &[u8], from: &str, to: &str) -> Vec<u8> {
    let Ok(mut value) = serde_json::from_slice::<Value>(body) else { return body.to_vec() };
    match value.pointer_mut("/info/cwd") {
        Some(slot) if slot.as_str() == Some(from) => *slot = Value::String(to.to_string()),
        _ => return body.to_vec(),
    }
    serde_json::to_vec_pretty(&value).unwrap_or_else(|_| body.to_vec())
}

/// `text` with each path under `from` moved under `to`, its separators turned
/// into `to`'s. A path ends where the text around it does: at whitespace or
/// a quote or bracket.
fn moved_paths(text: &str, from: &str, to: &str) -> String {
    let sep = if to.contains('\\') && !to.contains('/') { '\\' } else { '/' };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(from) {
        let after = &rest[at + from.len()..];
        let Some(first) = after.chars().next().filter(|c| *c == '/' || *c == '\\') else {
            out.push_str(&rest[..at + from.len()]);
            rest = after;
            continue;
        };
        out.push_str(&rest[..at]);
        out.push_str(to);
        let tail = &after[first.len_utf8()..];
        let len = tail.find(|c: char| c.is_whitespace() || "\"'`<>()[]{}".contains(c)).unwrap_or(tail.len());
        out.push(sep);
        out.extend(tail[..len].chars().map(|c| if c == '/' || c == '\\' { sep } else { c }));
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

fn write_pack(manifest: &Manifest, files: Vec<(String, PathBuf)>, path: &Path) -> Result<()> {
    let out = std::fs::File::create(path)?;
    let gz = flate2::write::GzEncoder::new(out, flate2::Compression::default());
    let mut tar = tar::Builder::new(gz);
    let body = serde_json::to_vec(manifest)?;
    let mut header = tar::Header::new_gnu();
    header.set_size(body.len() as u64);
    header.set_mode(0o600);
    header.set_cksum();
    tar.append_data(&mut header, MANIFEST, body.as_slice())?;
    for (name, file) in files {
        let mut f = std::fs::File::open(&file).with_context(|| format!("could not read {}", file.display()))?;
        tar.append_file(&name, &mut f).with_context(|| format!("could not pack {}", file.display()))?;
    }
    tar.into_inner()?.finish()?.flush()?;
    Ok(())
}

/// A folder only this user can read: what it holds is transcripts, prompts
/// and tool output, and a temp folder's default mode lets anyone in.
fn private_dir(dir: &Path) -> Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir).with_context(|| format!("could not make {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

async fn pack_dir(side: &str) -> Result<PathBuf> {
    let import = crate::store::get_home_app_dir().await?.join("import");
    private_dir(&import)?;
    let dir = import.join(side);
    tokio::fs::create_dir_all(&dir).await?;
    Ok(dir)
}

fn pack_name(token: &str) -> Result<String> {
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_alphanumeric()) {
        bail!("not an import pack: {token}");
    }
    Ok(format!("{token}.tgz"))
}

async fn origin(dir: &Path) -> Option<String> {
    let out = tokio::process::Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .ok()?;
    let url = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !url.is_empty()).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_matches_however_it_is_spelled() {
        assert_eq!(same_remote("git@github.com:Acme/Pennant.git"), same_remote("https://github.com/acme/pennant"));
        assert_eq!(same_remote("ssh://git@github.com/acme/pennant.git/"), "github.com/acme/pennant");
        assert_ne!(same_remote("https://github.com/acme/pennant"), same_remote("https://github.com/acme/ledger"));
    }

    #[test]
    fn a_moved_transcript_names_its_new_folder_and_nothing_else() {
        let body = concat!(
            "{\"type\":\"user\",\"cwd\":\"/a/p\",\"message\":{\"content\":\"read /a/p/x\"}}\n",
            "{\"type\":\"session_meta\",\"payload\":{\"cwd\":\"/a/p\"}}\n",
            "not json /a/p\n",
            "{\"type\":\"x\",\"cwd\":\"/a/other\"}\n",
        );
        let out = moved(body, "/a/p", "/b/q");
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].contains("\"cwd\":\"/b/q\"") && lines[0].contains("read /a/p/x"));
        let meta: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(meta["payload"]["cwd"], "/b/q");
        assert_eq!(lines[2], "not json /a/p");
        assert_eq!(lines[3], "{\"type\":\"x\",\"cwd\":\"/a/other\"}");
    }

    #[test]
    fn a_project_lands_on_its_origin_before_its_path_or_name() {
        let p = PackedProject { path: "/nowhere/pennant".into(), name: "pennant".into(), remote: Some("git@github.com:acme/pennant.git".into()) };
        let attached = vec![
            ("/srv/pennant".to_string(), None),
            ("/srv/code/pn".to_string(), Some("https://github.com/acme/pennant".to_string())),
        ];
        assert_eq!(landing(&p, &attached).as_deref(), Some("/srv/code/pn"));
        assert_eq!(landing(&p, &attached[..1]).as_deref(), Some("/srv/pennant"));
        assert_eq!(landing(&p, &[]), None);
    }

    #[test]
    fn an_export_names_its_new_checkout_and_leaves_lookalikes_alone() {
        let mut body = serde_json::json!({
            "info": {"location": {"directory": "/a/p"}},
            "messages": [{"content": [{"state": {"input": {"path": "/a/p/notes.txt"}, "content": [{"text": "Read file /a/p/notes.txt"}]}}]},
                         {"text": "see /a/pp/x and /a/p"}],
        });
        rebase(&mut body, "/a/p", "/b/q");
        assert_eq!(body["info"]["location"]["directory"], "/b/q");
        assert_eq!(body["messages"][0]["content"][0]["state"]["input"]["path"], "/b/q/notes.txt");
        assert_eq!(body["messages"][0]["content"][0]["state"]["content"][0]["text"], "Read file /b/q/notes.txt");
        assert_eq!(body["messages"][1]["text"], "see /a/pp/x and /a/p", "only a path under the folder moves inside text");

        let mut windows = serde_json::json!({"path": "C:\\a\\p\\src\\main.rs", "other": "C:\\a\\pp\\x"});
        rebase(&mut windows, "C:\\a\\p", "/b/q");
        assert_eq!(windows["path"], "/b/q/src/main.rs", "a Windows path moves whole into the new folder's spelling");
        assert_eq!(windows["other"], "C:\\a\\pp\\x");
        let mut onto_windows = serde_json::json!({"path": "/a/p/src/notes.txt"});
        rebase(&mut onto_windows, "/a/p", "C:\\b\\q");
        assert_eq!(onto_windows["path"], "C:\\b\\q\\src\\notes.txt");
        let mut said = serde_json::json!("Read file C:\\a\\p\\src\\x.rs (2 lines)");
        rebase(&mut said, "C:\\a\\p", "/b/q");
        assert_eq!(said, "Read file /b/q/src/x.rs (2 lines)", "a path ends where its sentence goes on");
    }

    #[test]
    fn a_moved_grok_summary_names_its_new_folder() {
        let body = br#"{"info":{"id":"g1","cwd":"/a/p"},"git_root_dir":"/a/p/"}"#;
        let out: Value = serde_json::from_slice(&moved_summary(body, "/a/p", "/b/q")).unwrap();
        assert_eq!(out["info"]["cwd"], "/b/q");
        assert_eq!(moved_summary(body, "/x", "/b/q"), body.to_vec(), "another folder's is left alone");
    }

    #[test]
    fn an_fx_session_lands_byte_for_byte_with_a_lock() {
        let root = std::env::temp_dir().join(format!("dray-carry-{}", uuid::Uuid::now_v7().simple()));
        let (staging, store) = (root.join("staging"), root.join("v2"));
        let log = "{\"v\":1,\"seq\":1,\"kind\":\"session_created\",\"id\":\"T1\",\"workspace\":\"/a/p\",\"crc\":\"00\"}\n";
        std::fs::create_dir_all(staging.join("0/T1/blobs")).unwrap();
        std::fs::write(staging.join("0/T1/log.jsonl"), log).unwrap();
        std::fs::write(staging.join("0/T1/blobs/ab"), "blob").unwrap();
        let s = PackedSession {
            agent: Agent::Fx,
            id: "T1".into(),
            project: "/a/p".into(),
            cwd: "/a/p".into(),
            within: String::new(),
            modified: 0,
            files: vec!["T1/log.jsonl".into(), "T1/blobs/ab".into()],
        };
        let transcript = put(&s, 0, &staging, &store, "/b/q").unwrap();
        assert_eq!(transcript, store.join("T1/log.jsonl"));
        assert_eq!(std::fs::read_to_string(&transcript).unwrap(), log, "a rewritten line fails its crc");
        assert!(store.join("T1/lock").is_file());
        assert_eq!(std::fs::read_to_string(store.join("T1/blobs/ab")).unwrap(), "blob");
        assert!(put(&s, 0, &staging, &store, "/b/q").is_err(), "a session already here stays");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_antigravity_conversation_lands_with_its_database() {
        let root = std::env::temp_dir().join(format!("dray-carry-{}", uuid::Uuid::now_v7().simple()));
        let (staging, store) = (root.join("staging"), root.join("antigravity-cli"));
        let log = "brain/C1/.system_generated/logs/transcript_full.jsonl";
        std::fs::create_dir_all(staging.join("0/brain/C1/.system_generated/logs")).unwrap();
        std::fs::create_dir_all(staging.join("0/conversations")).unwrap();
        let body = concat!(
            "{\"type\":\"USER_INPUT\"}\n",
            "{\"tool_calls\":[{\"args\":{\"Path\":\"/a/p/README.md\"}}],\"content\":\"made [x](file:///a/p/x.txt), not /a/pp\"}\n",
        );
        std::fs::write(staging.join("0").join(log), body).unwrap();
        std::fs::write(staging.join("0/conversations/C1.db"), "db").unwrap();
        let s = PackedSession {
            agent: Agent::Antigravity,
            id: "C1".into(),
            project: "/a/p".into(),
            cwd: "/a/p".into(),
            within: String::new(),
            modified: 0,
            files: vec![log.into(), "conversations/C1.db".into()],
        };
        assert_eq!(put(&s, 0, &staging, &store, "/b/q").unwrap(), store.join(log));
        let landed = std::fs::read_to_string(store.join(log)).unwrap();
        let lines: Vec<&str> = landed.lines().collect();
        assert_eq!(lines[0], "{\"type\":\"USER_INPUT\"}");
        let step: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(step["tool_calls"][0]["args"]["Path"], "/b/q/README.md");
        assert_eq!(step["content"], "made [x](file:///b/q/x.txt), not /a/pp");
        assert_eq!(std::fs::read_to_string(store.join("conversations/C1.db")).unwrap(), "db");
        std::fs::remove_file(store.join(log)).unwrap();
        assert!(put(&s, 0, &staging, &store, "/b/q").is_err(), "a conversation agy holds stays, log or none");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn every_agent_named_is_one_a_pack_spells() {
        for name in AGENTS {
            let agent: Agent = serde_json::from_value(Value::String(name.into())).unwrap();
            assert_eq!(wire_name(Harness::from(agent)), Some(name));
        }
        assert!(UNLISTED.iter().all(|f| AGENTS.contains(f)));
    }

    #[test]
    fn a_pack_name_is_a_token_and_nothing_more() {
        assert!(pack_name("abc123").is_ok());
        assert!(pack_name("../x").is_err());
        assert!(pack_name("").is_err());
    }
}
