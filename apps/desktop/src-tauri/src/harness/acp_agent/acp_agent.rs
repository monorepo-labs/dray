//! Agents the reader adds that speak ACP, run through one generic driver.
//!
//! fx, grok, OpenCode and Antigravity each keep their own module for their own
//! quirks. Everything else that speaks ACP comes through here: picked from the
//! public registry, which says how to install it, or typed in as a command.
//! The list lives on each server, in `<config_dir>/acp-agents.json`, so an
//! agent added to a remote server or a sandbox runs there.

pub mod auth;
pub mod commands;
pub mod driver;
pub mod elicitation;
pub mod mapper;
pub mod options;
pub mod registry;

use crate::harness::{intern, Harness};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use ts_rs::TS;

/// One added agent, as the list file holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AcpAgent {
    /// `[a-z0-9._-]`, the part after `acp:` in the harness's wire name.
    pub id: String,
    pub label: String,
    /// The program: an absolute path for one Dray installed, a name looked up
    /// on `PATH` for one the reader typed.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// `NAME=value` words typed ahead of a custom command.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// The registry's version, `None` for a custom command.
    #[serde(default)]
    pub version: Option<String>,
    /// Whether it came from the registry, which is what Remove also uninstalls.
    #[serde(default)]
    pub from_registry: bool,
    /// The registry's icon, kept inline as a `data:` URL so it draws offline
    /// and on any client.
    #[serde(default)]
    pub icon: Option<String>,
}

impl AcpAgent {
    pub fn harness(&self) -> Harness {
        Harness::Acp(intern(&self.id))
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ListFile {
    #[serde(default)]
    agents: Vec<AcpAgent>,
}

/// The file as last read, so a label lookup on a hot path costs no disk read.
static LOADED: LazyLock<Mutex<Option<Vec<AcpAgent>>>> = LazyLock::new(|| Mutex::new(None));

/// Labels handed out as `&'static str` for [`Harness::label`], interned once.
static LABELS: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(Default::default);

/// Whether `id` can be an agent's id: short, lowercase, no separators that a
/// path or the `acp:` wire name would read differently.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
        && !id.starts_with('.')
}

/// The name a sentence uses for an added agent: its label where this server
/// has it, its id otherwise.
pub fn label_of(id: &'static str) -> &'static str {
    if let Some(label) = LABELS.lock().unwrap().get(id) {
        return label;
    }
    let found = LOADED
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|agents| agents.iter().find(|a| a.id == id).map(|a| a.label.clone()));
    match found {
        Some(label) => {
            let interned = intern(&label);
            LABELS.lock().unwrap().insert(id.to_string(), interned);
            interned
        }
        None => id,
    }
}

async fn list_path() -> Result<PathBuf> {
    Ok(crate::store::config_dir().await?.join("acp-agents.json"))
}

/// Where Dray installs registry agents, one folder per id.
pub async fn install_root() -> Result<PathBuf> {
    Ok(crate::store::config_dir().await?.join("acp-agents"))
}

/// Every agent added on this server.
pub async fn list() -> Vec<AcpAgent> {
    let read = match list_path().await {
        Ok(path) => crate::store::read_json::<ListFile>(&path).await,
        Err(e) => Err(e),
    };
    let agents = match read {
        Ok(file) => file.agents.into_iter().filter(|a| valid_id(&a.id)).collect(),
        Err(err) => {
            eprintln!("[acp agents] {err:#}");
            Vec::new()
        }
    };
    remember(&agents);
    agents
}

fn remember(agents: &[AcpAgent]) {
    *LOADED.lock().unwrap() = Some(agents.to_vec());
    let mut labels = LABELS.lock().unwrap();
    labels.clear();
    for agent in agents {
        labels.insert(agent.id.clone(), intern(&agent.label));
    }
}

/// The agent behind `id`, read fresh, or an error saying it is not here.
pub async fn find(id: &str) -> Result<AcpAgent> {
    list()
        .await
        .into_iter()
        .find(|a| a.id == id)
        .with_context(|| format!("{id} isn't added on this machine. Add it in Settings › Accounts"))
}

/// Rewrites the list under the cross-process lock: the app and its server
/// both answer an add.
async fn update(change: impl FnOnce(&mut Vec<AcpAgent>) -> Result<()>) -> Result<Vec<AcpAgent>> {
    let _lock = crate::store::lock_across_processes("acp-agents").await;
    let path = list_path().await?;
    let mut file: ListFile = crate::store::read_json(&path).await?;
    change(&mut file.agents)?;
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let body = serde_json::to_vec_pretty(&file)?;
    crate::store::write_private_atomic(&path, &body)?;
    remember(&file.agents);
    Ok(file.agents)
}

/// Adds or replaces one agent by id.
pub async fn save(agent: AcpAgent) -> Result<Vec<AcpAgent>> {
    if !valid_id(&agent.id) {
        bail!("{} can't be an agent id", agent.id);
    }
    update(|agents| {
        agents.retain(|a| a.id != agent.id);
        agents.push(agent);
        Ok(())
    })
    .await
}

/// Takes one agent off the list, and its install with it where Dray made one.
pub async fn remove(id: &str) -> Result<Vec<AcpAgent>> {
    let mut gone = None;
    let agents = update(|agents| {
        if let Some(at) = agents.iter().position(|a| a.id == id) {
            gone = Some(agents.remove(at));
        }
        Ok(())
    })
    .await?;
    if gone.is_some_and(|a| a.from_registry) {
        if let Ok(root) = install_root().await {
            let _ = tokio::fs::remove_dir_all(root.join(id)).await;
        }
    }
    options::forget(id);
    auth::forget(id);
    commands::forget(id);
    Ok(agents)
}

/// A command line typed into Add custom, split as a shell would: leading
/// `NAME=value` words become the environment, the next word the program.
pub fn parse_command(line: &str) -> Result<(String, Vec<String>, BTreeMap<String, String>)> {
    let words = split_words(line)?;
    let mut env = BTreeMap::new();
    let mut rest = words.into_iter().peekable();
    while let Some(word) = rest.peek() {
        let Some((name, value)) = word.split_once('=') else { break };
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            break;
        }
        env.insert(name.to_string(), value.to_string());
        rest.next();
    }
    let program = rest.next().context("Type the command that starts the agent")?;
    Ok((program, rest.collect(), env))
}

/// POSIX-ish word splitting: whitespace, single and double quotes, and
/// backslash escapes outside single quotes.
fn split_words(line: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => bail!("A quote in the command is never closed"),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c) => word.push(c),
                            None => bail!("A quote in the command is never closed"),
                        },
                        Some(c) => word.push(c),
                        None => bail!("A quote in the command is never closed"),
                    }
                }
            }
            '\\' => {
                started = true;
                if let Some(c) = chars.next() {
                    word.push(c);
                }
            }
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

/// An id for a custom agent from its program's name, kept apart from every id
/// already added.
/// Takes an agent another machine added, so a task placed here can run it
/// under the same `acp:<id>`. A registry one is installed fresh, since its
/// paths are that machine's; a custom one is kept as typed, its program
/// looked up here.
pub async fn adopt(agent: AcpAgent) -> Result<AcpAgent> {
    if let Some(have) = list().await.into_iter().find(|a| a.id == agent.id) {
        // Ids are picked per machine, so one may already name another agent.
        if !same_agent(&have, &agent) {
            bail!("{} names another agent on this machine; remove it there, or add this one under another name", agent.id);
        }
        return Ok(have);
    }
    let agent = if agent.from_registry {
        registry::install(&agent.id).await?
    } else {
        if resolve(&agent.command).await.is_none() {
            bail!("Couldn't find {} on this machine", agent.command);
        }
        AcpAgent { icon: None, version: None, ..agent }
    };
    save(agent.clone()).await?;
    options::forget(&agent.id);
    Ok(agent)
}

/// Whether `a` and `b` are one agent added on two machines: one registry
/// entry, or one command with the same arguments and environment. A custom
/// command's folder may differ by machine, so its file name is compared.
pub fn same_agent(a: &AcpAgent, b: &AcpAgent) -> bool {
    if a.from_registry || b.from_registry {
        return a.from_registry == b.from_registry;
    }
    let name = |c: &str| std::path::Path::new(c).file_name().map(|n| n.to_os_string());
    name(&a.command) == name(&b.command) && a.args == b.args && a.env == b.env
}

pub fn custom_id(program: &str, taken: &[AcpAgent]) -> String {
    let stem = std::path::Path::new(program)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("agent");
    let mut base: String = stem
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    base = base.trim_matches('-').to_string();
    if base.is_empty() {
        base = "agent".to_string();
    }
    let mut id = base.clone();
    let mut n = 2;
    while taken.iter().any(|a| a.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// Whether the agent's program can be found here.
pub async fn installed(agent: &AcpAgent) -> bool {
    resolve(&agent.command).await.is_some()
}

/// The program as an absolute path: as written where it already is one, else
/// looked up on the `PATH` an agent's children get, then where every other
/// agent is looked for: version managers' folders and a login shell, which a
/// bundled app launched from the Dock needs.
pub async fn resolve(program: &str) -> Option<PathBuf> {
    let path = std::path::Path::new(program);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    if program.contains(std::path::MAIN_SEPARATOR) {
        return None;
    }
    let search = crate::harness::agent_path(std::path::Path::new(program));
    let found = std::env::split_paths(&search)
        .map(|dir| dir.join(program))
        .find(|candidate| is_executable(candidate));
    if found.is_some() {
        return found;
    }
    // A login shell per availability read is too dear, so a miss stands 10s,
    // as binpath's do.
    static MISSED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> =
        std::sync::LazyLock::new(Default::default);
    let fresh = |at: &std::time::Instant| at.elapsed() < std::time::Duration::from_secs(10);
    if MISSED.lock().unwrap().get(program).is_some_and(fresh) {
        return None;
    }
    let found = crate::binpath::find(program).await.filter(|p| p.is_absolute());
    if found.is_none() {
        MISSED.lock().unwrap().insert(program.to_string(), std::time::Instant::now());
    }
    found
}

fn is_executable(path: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file() || path.with_extension("exe").is_file() || path.with_extension("cmd").is_file()
    }
}

/// What a client draws for each added agent, emitted on any change.
pub fn notify_changed(sink: &crate::sink::Sink) {
    let _ = sink.emit("acp_agents_changed", serde_json::json!({}));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_command_splits_like_a_shell() {
        let (program, args, env) = parse_command("omp acp").unwrap();
        assert_eq!(program, "omp");
        assert_eq!(args, ["acp"]);
        assert!(env.is_empty());

        let (program, args, env) = parse_command(r#"KEY=a\ b  "/opt/my agent/bin" --mode 'acp x'"#).unwrap();
        assert_eq!(program, "/opt/my agent/bin");
        assert_eq!(args, ["--mode", "acp x"]);
        assert_eq!(env.get("KEY").map(String::as_str), Some("a b"));

        assert!(parse_command("   ").is_err());
        assert!(parse_command("omp 'acp").is_err());
    }

    #[test]
    fn ids_are_safe_on_disk_and_on_the_wire() {
        assert!(valid_id("omp"));
        assert!(valid_id("pi-acp"));
        assert!(!valid_id("Omp"));
        assert!(!valid_id("a/b"));
        assert!(!valid_id("..x"));
        assert!(!valid_id(""));
    }

    #[test]
    fn a_custom_id_never_repeats_one_taken() {
        let taken = |id: &str| AcpAgent {
            id: id.into(),
            label: id.into(),
            command: id.into(),
            args: vec![],
            env: Default::default(),
            version: None,
            from_registry: false,
            icon: None,
        };
        assert_eq!(custom_id("/usr/bin/omp", &[]), "omp");
        assert_eq!(custom_id("omp", &[taken("omp")]), "omp-2");
        assert_eq!(custom_id("My Agent.exe", &[]), "my-agent");
    }

    #[test]
    fn an_acp_harness_round_trips_and_names_its_id() {
        let harness: Harness = serde_json::from_str("\"acp:omp\"").unwrap();
        assert_eq!(harness.acp_id(), Some("omp"));
        assert_eq!(serde_json::to_string(&harness).unwrap(), "\"acp:omp\"");
        assert!(harness.names_a_cli());
        assert!(!Harness::ALL.contains(&harness));
    }
}
