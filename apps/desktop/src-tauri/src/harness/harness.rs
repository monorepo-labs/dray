//! Per-harness integrations. Each CLI gets a directory with two stages:
//! `parser.rs` (wire format → its own typed events) and `mapper.rs` (those →
//! [`AgentEvent`](crate::events::AgentEvent)). A wire-format change then touches
//! only the parser, a vocabulary change only the mapper.

#[path = "claude_code/claude_code.rs"]
pub mod claude_code;

#[path = "codex/codex.rs"]
pub mod codex;

#[path = "pi/pi.rs"]
pub mod pi;

#[path = "omp/omp.rs"]
pub mod omp;

#[path = "fx/fx.rs"]
pub mod fx;

#[path = "grok/grok.rs"]
pub mod grok;

#[path = "opencode/opencode.rs"]
pub mod opencode;

#[path = "antigravity/antigravity.rs"]
pub mod antigravity;

pub mod rpc;
pub mod start_error;

pub mod acp;

#[path = "acp_agent/acp_agent.rs"]
pub mod acp_agent;

pub mod warm;

#[cfg(all(test, unix))]
pub(crate) mod scripted;

use serde::{Deserialize, Serialize};

/// Reads `null` as the type's default, which `#[serde(default)]` alone will not:
/// `default` answers for an *absent* key and fails a present-and-null one.
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

/// The child's `PATH`: the inherited one with the user-bin directories put
/// back.
///
/// Load-bearing rather than defensive. A bundled `.app` launched from Finder
/// inherits launchd's `PATH` — `/usr/bin:/bin:/usr/sbin:/sbin` — so a `dray`
/// installed to `~/.local/bin` is simply not there for the agent, and the
/// failure reads as "the CLI is broken" rather than "the CLI is unreachable".
/// Appended, not prepended: the user's own `PATH` should still win where the
/// two name the same binary.
///
/// Shared by both harnesses because the trap is the bundle's, not the CLI's.
///
/// The directory each resolved CLI was found in rides along too, and a `node`
/// found the same way: an npm-installed CLI is a `node` script, and under a
/// version manager `node` sits in a per-version `bin` the fixed list cannot
/// name. `bin`'s own dir leads, so a CLI runs on the `node` it was installed
/// beside rather than another harness's — a Claude on nvm's node 18 must not
/// pick the interpreter for a pi installed against fnm's node 22.
pub fn agent_path(bin: &std::path::Path) -> String {
    crate::binpath::child_path(agent_dirs(bin))
}

/// The dirs [`agent_path`] adds for `bin`, each once: its own first, then
/// every resolved CLI's and `node`'s.
pub fn agent_dirs(bin: &std::path::Path) -> Vec<std::path::PathBuf> {
    // A bare-name fallback's parent is `""`, and an empty `PATH` segment is
    // the working directory — a same-named file in the project would run.
    let mut dirs: Vec<std::path::PathBuf> = bin
        .is_absolute()
        .then(|| bin.parent().map(Into::into))
        .flatten()
        .into_iter()
        .collect();
    for dir in crate::binpath::resolved_bin_dirs() {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Whether a harness's failure text names a login problem, case-insensitively.
///
/// Each harness keeps its own needle list rather than sharing one: the lists
/// are written to under-match, since the failed-turn row draws the sentence
/// whatever this answers — a wording missed costs the login button and keeps
/// the report, while one claimed wrongly sends the reader to log in over
/// something else entirely. Widen only from a real capture.
pub fn mentions_any(text: &str, needles: &[&str]) -> bool {
    let text = text.to_lowercase();
    needles.iter().any(|needle| text.contains(needle))
}

/// Whether a `<harness>/<stage>` pair is being reported for the first time in
/// this run, recording it either way.
///
/// A poisoned lock answers false — a dropped event beats a panic raised from
/// the middle of a read loop written to survive anything.
fn first_of_its_kind(key: String) -> bool {
    static REPORTED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

    REPORTED.lock().is_ok_and(|mut seen| seen.insert(key))
}

#[cfg(test)]
mod report_tests {
    use super::{first_of_its_kind, request_name, wire_name};

    /// A refused request names its method on the report — the one thing the
    /// first Codex report lacked. A pi dialog title or a serde message in that
    /// slot does not leave the machine.
    #[test]
    fn a_refused_request_reports_its_method_alone() {
        assert_eq!(
            request_name("mcpServer/elicitation/request"),
            Some(("method", "mcpServer/elicitation/request"))
        );
        assert_eq!(request_name("can_use_tool"), Some(("method", "can_use_tool")));
        assert_eq!(request_name("Delete the branch?"), None);
        assert_eq!(request_name("missing field `itemId` at line 1 column 80"), None);
        assert_eq!(request_name(""), None);
    }

    /// A method or subtype rides the report; a message, or any other stage's
    /// detail, never does.
    #[test]
    fn only_a_wire_name_leaves_the_machine() {
        assert_eq!(wire_name("unknown_method", "$/cancel_request"), Some(("method", "$/cancel_request")));
        assert_eq!(wire_name("unknown_subtype", "compaction_update"), Some(("subtype", "compaction_update")));
        assert_eq!(wire_name("unknown_subtype", "odd name: \"fix my bug\""), None);
        assert_eq!(wire_name("unknown_subtype", "naïve_subtype"), None);
        assert_eq!(wire_name("map", "missing_field"), None);
        assert_eq!(wire_name("unknown_method", ""), None);
        assert_eq!(wire_name("unknown_method", &"x".repeat(65)), None);
    }

    /// The whole of the parse-failure report's volume guard: a wire format that
    /// moved fails every line of a live session, and the second failure says
    /// nothing the first did not.
    #[test]
    fn a_stage_is_reported_once_per_run() {
        assert!(first_of_its_kind("test-harness/parse".into()));
        assert!(!first_of_its_kind("test-harness/parse".into()));
        assert!(first_of_its_kind("test-harness/map".into()));
        assert!(first_of_its_kind("test-other/parse".into()));
    }
}

/// The property and value a failure may name on its report: the method or
/// subtype the CLI sent, the protocol's word and never the reader's. Without
/// it, OpenCode's `unknown_method` reports could not say which method. Held to
/// an identifier's characters, so a detail that is really a message stays here.
fn wire_name<'a>(stage: &str, detail: &'a str) -> Option<(&'static str, &'a str)> {
    let field = match stage {
        "unknown_method" => "method",
        "unknown_subtype" => "subtype",
        _ => return None,
    };
    is_wire_word(detail).then_some((field, detail))
}

fn is_wire_word(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 64
        && word.chars().all(|c| c.is_ascii_alphanumeric() || "_-/.$:".contains(c))
}

/// Logs a line this build could not use and files it for investigation, with
/// the raw line beside it. One file and one set of stages for every harness,
/// because the question it answers is the same: how well does *this build*
/// cover the wire format. Failing to *record* a failure is itself only logged —
/// the read loop must survive anything.
///
/// Reported here rather than at [`crate::store::record_parse_failure`] one call
/// down, which is the same chokepoint and cannot name the harness. Closed tags
/// go out and nothing else: `raw` is the whole CLI line, carrying prompts, file
/// contents and tool results, and `detail` is mostly a serde message free to
/// embed the value it choked on. Neither leaves the machine — bar a `detail`
/// that is a wire name, see [`wire_name`].
pub async fn record_failure(harness: Harness, session_id: &str, stage: &str, detail: &str, line: &str) {
    record(harness, session_id, stage, detail, line, wire_name(stage, detail)).await;
}

/// Files a request the CLI is blocked on that this build refused, as stage
/// `unsupported_request`, with its method on the report — Claude Code's
/// control-request subtype stands in for one. The urgent stage, and its report
/// said nothing without the name. `why` is the local reason, often a serde
/// message, and stays on the machine with the line.
pub async fn record_unsupported_request(
    harness: Harness,
    session_id: &str,
    method: &str,
    why: &str,
    line: &str,
) {
    let detail = match (method, why) {
        (_, "") => method.to_string(),
        ("", _) => why.to_string(),
        _ if why == method => method.to_string(),
        _ => format!("{method}: {why}"),
    };
    record(harness, session_id, "unsupported_request", &detail, line, request_name(method)).await;
}

/// The method an `unsupported_request` report may carry: the request's own
/// name, held to the same identifier test as [`wire_name`].
fn request_name(method: &str) -> Option<(&'static str, &str)> {
    is_wire_word(method).then_some(("method", method))
}

async fn record(
    harness: Harness,
    session_id: &str,
    stage: &str,
    detail: &str,
    line: &str,
    named: Option<(&'static str, &str)>,
) {
    let name = harness.wire_name();
    eprintln!("[{name} {stage} err] {detail}\n[{stage} err] raw line: {line}");

    let key = match named {
        Some((_, wire)) => format!("{name}/{stage}/{wire}"),
        None => format!("{name}/{stage}"),
    };
    if first_of_its_kind(key) {
        // Volume is the reason: a wire format that moved fails *every* line, so
        // reporting each one is one HTTPS request per line of a live session
        // for an answer the first already gave. What the event says is that
        // this build stopped covering the format, which is true once per run.
        let mut props = serde_json::json!({ "stage": stage, "harness": name });
        if let Some((field, wire)) = named {
            props[field] = wire.into();
        }
        crate::analytics::error("parse_failure", props);
    }

    if let Err(err) = crate::store::record_parse_failure(session_id, stage, detail, line).await {
        eprintln!("[{name} parse-failure write err] {err}");
    }
}

/// Copies the child's stderr to this process's, for logging only.
pub async fn read_stderr(harness: Harness, stderr: tokio::process::ChildStderr) -> anyhow::Result<()> {
    read_stderr_into(harness, stderr, Default::default()).await
}

/// [`read_stderr`], holding the end of it in `tail` for a start that fails.
pub async fn read_stderr_into(
    harness: Harness,
    stderr: tokio::process::ChildStderr,
    tail: start_error::StderrTail,
) -> anyhow::Result<()> {
    let name = harness.wire_name();
    let mut lines = rpc::AgentLines::new(stderr);

    while let Some(line) = lines.next_line().await? {
        if !line.trim().is_empty() {
            eprintln!("[{name} stderr] {line}");
            tail.push(&line);
        }
    }

    Ok(())
}

/// What a throwaway probe answered, kept by directory — every picker's list is
/// per-repo, and a probe costs a child. `fresh_for` is how long an answer
/// stands: `Duration::MAX` for the life of the process, where "restart the app"
/// is the accepted cure, and a window where the reader can change the answer
/// while Dray is open (pi's providers and extensions).
///
/// A failed probe is never cached, and the lock is not held across one, so two
/// early readers may probe twice rather than one waiting on the other.
pub struct ProbeCache<T> {
    entries: std::sync::Mutex<HashMap<String, (Instant, T)>>,
    fresh_for: Duration,
}

impl<T: Clone> ProbeCache<T> {
    pub fn new(fresh_for: Duration) -> Self {
        Self {
            entries: std::sync::Mutex::new(HashMap::new()),
            fresh_for,
        }
    }

    /// The cached answer for `key` while it is fresh, else `probe`'s.
    pub async fn get_or_probe<F, Fut>(&self, key: &str, probe: F) -> anyhow::Result<T>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = anyhow::Result<T>>,
    {
        if let Some((at, hit)) = self.entries.lock().unwrap().get(key) {
            if at.elapsed() < self.fresh_for {
                return Ok(hit.clone());
            }
        }

        let answer = probe().await?;
        self.entries
            .lock()
            .unwrap()
            .insert(key.to_string(), (Instant::now(), answer.clone()));
        Ok(answer)
    }

    /// The cached answer for `key` if still fresh, without ever probing. Lets a
    /// caller prefer a real probe result over a cheaper fallback it would
    /// otherwise return.
    pub fn peek(&self, key: &str) -> Option<T> {
        let entries = self.entries.lock().unwrap();
        let (at, hit) = entries.get(key)?;
        (at.elapsed() < self.fresh_for).then(|| hit.clone())
    }

    /// Stores `value` under `key` as fresh, replacing any entry. For a caller
    /// that probed outside [`Self::get_or_probe`] and decided for itself whether
    /// the answer is safe to cache.
    pub fn insert(&self, key: &str, value: T) {
        self.entries
            .lock()
            .unwrap()
            .insert(key.to_string(), (Instant::now(), value));
    }

    /// Drops one answer, so the next read of `key` probes again.
    pub fn remove(&self, key: &str) {
        self.entries.lock().unwrap().remove(key);
    }

    /// Drops every answer, so the next read probes again.
    pub fn forget(&self) {
        self.entries.lock().unwrap().clear();
    }
}

impl ProbeCache<Vec<crate::models::Model>> {
    /// The row for `id` in the last answer, however old. For resolving a model
    /// the picker already offered: probing again for it costs a send seconds,
    /// and a probe that failed then spawned the agent on its own default.
    pub fn known(&self, key: &str, id: &crate::models::ModelId) -> Option<crate::models::Model> {
        let entries = self.entries.lock().unwrap();
        entries.get(key)?.1.iter().find(|m| &m.id == id).cloned()
    }
}

#[cfg(test)]
mod probe_cache_tests {
    use super::ProbeCache;
    use crate::models::ModelId;
    use std::time::Duration;

    #[test]
    fn a_lapsed_list_still_names_the_models_it_offered() {
        let id = ModelId::new("anthropic/claude-haiku-5.5");
        let row = crate::harness::pi::models::from_id(&id, &[]).unwrap();
        let cache = ProbeCache::new(Duration::ZERO);
        cache.insert("", vec![row]);

        assert!(cache.peek("").is_none(), "lapsed, so the picker asks again");
        assert_eq!(cache.known("", &id).map(|m| m.id), Some(id));
        assert!(cache.known("", &ModelId::new("anthropic/other")).is_none());
    }
}

#[cfg(test)]
mod path_tests {
    /// The spawned binary's own dir is the first thing after the inherited
    /// `PATH`, ahead of every other harness's cached dir — so its `env node`
    /// lands on the node it was installed beside.
    #[test]
    #[cfg(unix)]
    fn the_spawned_binary_dir_leads_the_additions() {
        let bin = std::path::Path::new("/home/u/.fnm/node-versions/v22/installation/bin/pi");
        let mut inherited: Vec<std::path::PathBuf> = Vec::new();
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            if !inherited.contains(&dir) {
                inherited.push(dir);
            }
        }

        let path = super::agent_path(bin);
        let dirs: Vec<std::path::PathBuf> = std::env::split_paths(&path).collect();

        assert_eq!(&dirs[..inherited.len()], &inherited[..]);
        assert_eq!(dirs[inherited.len()], bin.parent().unwrap());
    }

    /// A bare-name fallback must add nothing: its parent is `""`, which as a
    /// `PATH` segment is the working directory.
    #[test]
    fn a_bare_name_adds_no_empty_segment() {
        let path = super::agent_path(std::path::Path::new("pi"));

        assert!(!path.split(':').any(str::is_empty), "{path}");
    }
}

#[cfg(test)]
mod wire_tests {
    use super::Harness;

    /// The one that matters. `index.json` is rewritten whole by whichever build
    /// writes last, so a name a newer build wrote reaches an older one — and
    /// serde's default there is to fail the *value*, which fails the line,
    /// which is the whole file. One `"pi"` from a dev build made a released app
    /// read 256 sessions as none at all.
    #[test]
    fn a_name_this_build_does_not_know_costs_nothing() {
        let harness: Harness = serde_json::from_str(r#""some_future_agent""#).expect("parses");

        assert_eq!(harness, Harness::Other("some_future_agent"));
    }

    /// And it is written back exactly as it arrived. A placeholder would parse
    /// fine and quietly destroy the harness of every session it did not
    /// recognise — the worse half of this failure, not a lesser one.
    #[test]
    fn an_unknown_name_survives_a_round_trip() {
        for name in ["some_future_agent", "claude_code", "codex", "pi", "omp", "fx", "opencode"] {
            let json = format!("\"{name}\"");
            let parsed: Harness = serde_json::from_str(&json).expect("parses");

            assert_eq!(serde_json::to_string(&parsed).expect("serializes"), json);
        }
    }

    /// Interning is what lets [`Harness::Other`] stay `Copy`, and it is only
    /// safe because the same name is the same pointer — otherwise every read of
    /// a session index would leak another copy of it.
    #[test]
    fn one_name_is_interned_once() {
        let a: Harness = serde_json::from_str(r#""repeated_agent""#).unwrap();
        let b: Harness = serde_json::from_str(r#""repeated_agent""#).unwrap();

        let (Harness::Other(a), Harness::Other(b)) = (a, b) else {
            panic!("both should be unknown");
        };

        assert!(std::ptr::eq(a, b), "the same name leaked twice");
    }

    /// An unknown harness is a value read off disk, never one to offer — so no
    /// spelling resolves to one, and a picker or availability read built from
    /// [`Harness::ALL`] cannot reach it.
    #[test]
    fn an_unknown_harness_is_not_offerable() {
        assert!(Harness::from_wire_name("some_future_agent").is_none());
        assert!(!Harness::ALL.iter().any(|h| matches!(h, Harness::Other(_))));
    }

    /// Nothing this build cannot name may be handed a CLI to spawn. Every
    /// route to one goes through this, so a `false` here is what keeps the
    /// refusal ahead of the child rather than running somebody else's agent in
    /// this reader's session.
    #[test]
    fn an_unknown_harness_names_no_cli() {
        assert!(!Harness::Other("some_future_agent").names_a_cli());

        for harness in Harness::ALL {
            assert!(harness.names_a_cli(), "{harness:?} has no CLI to spawn");
        }
    }
}

#[cfg(test)]
mod capability_tests {
    use super::{FastMode, Harness};

    /// Claude Code is the only CLI with a worktree flag, and a harness wrongly
    /// marked here never gets a tree at all — it bails inside `Session::init`
    /// with its index row already written.
    #[test]
    fn only_claude_code_makes_its_own_worktree() {
        assert!(Harness::ClaudeCode.caps().creates_own_worktree);

        for harness in Harness::ALL {
            if harness != Harness::ClaudeCode {
                assert!(
                    !harness.caps().creates_own_worktree,
                    "{harness:?} has no `-w`, so Dray has to make the tree"
                );
            }
        }
    }

    /// The two ACP harnesses take `session/set_config_option`, pi takes
    /// `set_thinking_level` and Codex the next `turn/start`'s `effort`, verified
    /// live against each — so every other effort
    /// change replaces the child. Stated because `true` here silently drops the
    /// change on a harness whose wire cannot carry it.
    #[test]
    fn only_harnesses_with_an_effort_request_apply_it_in_place() {
        const IN_PLACE: [Harness; 7] = [
            Harness::Codex,
            Harness::Fx,
            Harness::Grok,
            Harness::Pi,
            Harness::Omp,
            Harness::OpenCode,
            Harness::Antigravity,
        ];

        for harness in Harness::ALL {
            assert_eq!(
                harness.caps().applies_effort_in_place,
                IN_PLACE.contains(&harness),
                "{harness:?} disagrees with its CLI about the effort route"
            );
        }
    }

    /// grok speaks the same protocol as fx and answers the stance question the
    /// other way, which is the pair worth pinning: `session/set_mode` is inert
    /// on grok — `{}` for every mode id, legal or invented, with a card still
    /// raised afterwards — so a stance change there has to replace the child.
    #[test]
    fn grok_moves_its_model_in_place_and_its_stance_by_respawn() {
        let caps = Harness::Grok.caps();
        assert!(caps.applies_model_in_place);
        assert!(!caps.applies_permission_in_place);
    }

    /// Each answer was captured, not chosen, and each is a different shape —
    /// which is why one enum holds them rather than a pair of bools that could
    /// spell a combination nothing has. Stated because the wrong arm fails
    /// *silently*: a pick recorded in the index that never reaches the child.
    #[test]
    fn each_harness_reaches_fast_mode_its_own_way() {
        assert_eq!(Harness::ClaudeCode.caps().fast_mode, FastMode::InPlace);
        assert_eq!(Harness::Codex.caps().fast_mode, FastMode::InPlace);
        assert_eq!(Harness::Fx.caps().fast_mode, FastMode::InPlace);
        assert_eq!(Harness::Pi.caps().fast_mode, FastMode::Unsupported);
        // grok's fast tier is a model id (`grok-4.7-build-fast`) rather than a
        // flag, so its switch is a model switch — which reaches a running child.
        assert_eq!(Harness::Grok.caps().fast_mode, FastMode::InPlace);
        assert!(!Harness::Pi.caps().fast_mode.offered());
        assert!(Harness::Fx.caps().fast_mode.offered());
    }
}

#[cfg(test)]
mod install_tests {
    use super::Harness;

    /// The cure has to be nameable for every agent, or the notice degrades to
    /// the errno it was written to replace. A harness added later fails here
    /// rather than shipping a card with an empty command in it.
    #[test]
    fn every_agent_names_its_own_cure() {
        for harness in Harness::ALL {
            assert!(!harness.label().is_empty());
            #[cfg(not(windows))]
            assert!(
                harness.install_command().starts_with("curl -fsSL "),
                "{:?} has no copyable install command",
                harness
            );
            // PowerShell on Windows, and nothing where the vendor publishes no
            // installer there; the docs link below is the cure then.
            #[cfg(windows)]
            assert!(
                matches!(harness, Harness::Fx | Harness::OpenCode)
                    == harness.install_command().is_empty()
                    && (harness.install_command().is_empty()
                        || harness.install_command().starts_with("irm https://")
                            && harness.install_command().ends_with(".ps1 | iex")),
                "{:?} has the wrong Windows install command",
                harness
            );
            assert!(
                harness.docs_url().starts_with("https://"),
                "{:?} has no install guide to link",
                harness
            );
        }

        // And they are not each other's. One `match` arm copied and left
        // unedited is the way this goes wrong, and it reads as correct. Over
        // every pair rather than the one pair, or the third harness ships
        // Codex's installer and this still passes.
        for (i, a) in Harness::ALL.iter().enumerate() {
            for b in &Harness::ALL[i + 1..] {
                if !a.install_command().is_empty() {
                    assert_ne!(
                        a.install_command(),
                        b.install_command(),
                        "{a:?} and {b:?} share an install command"
                    );
                }
                assert_ne!(a.docs_url(), b.docs_url(), "{a:?} and {b:?} share a docs URL");
                assert_ne!(a.label(), b.label(), "{a:?} and {b:?} share a label");
            }
        }
    }

    /// `dray setup` installs agents off `dray_proto::AGENTS`, since the CLI
    /// cannot link this crate. Both tables name every agent the same way.
    #[test]
    fn dray_setup_installs_what_the_app_names() {
        assert_eq!(dray_proto::AGENTS.len(), Harness::ALL.len());
        for harness in Harness::ALL {
            let agent = dray_proto::AGENTS
                .iter()
                .find(|a| a.id == harness.wire_name())
                .unwrap_or_else(|| panic!("{harness:?} is missing from dray_proto::AGENTS"));
            assert_eq!(agent.name, harness.label());
            let install = if cfg!(windows) { agent.install_windows } else { agent.install };
            assert_eq!(install, harness.install_command());
            assert_eq!(agent.docs, harness.docs_url());
            assert_eq!(agent.login, harness.login_command());
        }
    }

    /// The login command is stated twice — once for the reader to copy, once
    /// as argv for the launcher — and the two must describe one command. Drift
    /// here is silent: the copied spelling still works by hand while the
    /// button quietly logs in to something else, or nothing.
    #[test]
    fn both_spellings_of_the_login_command_agree() {
        for harness in Harness::ALL {
            let words: Vec<&str> = harness.login_command().split(' ').collect();
            assert_eq!(
                words[1..],
                *harness.login_args(),
                "{:?} spells its login command two different ways",
                harness
            );
        }

        assert_ne!(
            Harness::ClaudeCode.login_command(),
            Harness::Codex.login_command()
        );
    }
}

use ts_rs::TS;
/// Which agent runs a session.
///
/// **Unknown spellings are kept, not refused.** `index.json` is a shared store
/// rewritten whole by whichever build writes last, so a value a newer build
/// wrote reaches an older one — and serde's default for an unrecognised variant
/// is to fail the *line*, which here is the whole file. One `"pi"` written by a
/// dev build made a released app read 256 sessions as none at all, with
/// `unknown variant \`pi\`` the only thing said about it.
///
/// So this is the same bargain [`SessionIndexItem.unknown`] makes one level
/// out: carry what you cannot understand through untouched. [`Harness::Other`]
/// holds the original string and serializes it back verbatim, so an old build
/// reading and rewriting the index leaves a newer build's sessions exactly as it
/// found them. Storing a placeholder instead would parse fine and quietly
/// destroy the harness of every session it did not recognise, which is the
/// worse half of this failure rather than a lesser one.
///
/// It is **not** in [`Harness::ALL`]: that is the set this build offers, and an
/// unknown one is not offerable. Nothing spawns for it either — see
/// [`Harness::names_a_cli`].
///
/// [`SessionIndexItem.unknown`]: crate::store::SessionIndexItem
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[ts(
    export,
    export_to = "events.ts",
    type = r#""claude_code" | "codex" | "pi" | "omp" | "fx" | "grok" | "opencode" | "antigravity" | `acp:${string}`"#
)]
// Serialized through `wire_name` alone, so no variant attribute renames it.
#[serde(into = "String")]
pub enum Harness {
    ClaudeCode,
    Codex,
    Pi,
    /// oh-my-pi, a fork of pi driven over its own dialect of pi's RPC.
    Omp,
    Fx,
    Grok,
    /// One word on the wire, as the CLI spells itself.
    OpenCode,
    /// Google's Antigravity CLI, `agy`.
    Antigravity,
    /// An agent the reader added that speaks ACP, from the registry or as a
    /// command of their own, by its id in [`acp_agent`]'s list. `acp:<id>` on
    /// the wire, so no id can shadow a built-in. Interned like `Other`.
    Acp(&'static str),
    /// A harness some other build named and this one has never heard of, with
    /// its spelling kept so a round trip does not lose it.
    ///
    /// `&'static str` rather than `String`, from the intern table below, so
    /// this type stays `Copy`. It is passed by value through most of
    /// `session.rs`, and a `String` here put a `.clone()` on 44 call sites —
    /// permanent reader load on the hot path, to carry a tag.
    Other(&'static str),
}

/// Spellings read off the wire that this build does not know.
///
/// Leaked on first sight and shared thereafter, which is what lets
/// [`Harness::Other`] stay `Copy`. Bounded by the number of *distinct* harness
/// names any build ever writes — one or two in practice — so this is a fixed
/// cost, not a leak that grows with use.
/// What marks an added ACP agent's wire name.
pub const ACP_PREFIX: &str = "acp:";

static UNKNOWN_NAMES: std::sync::Mutex<Option<std::collections::HashSet<&'static str>>> =
    std::sync::Mutex::new(None);

pub(crate) fn intern(name: &str) -> &'static str {
    let mut guard = UNKNOWN_NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let names = guard.get_or_insert_with(Default::default);

    if let Some(existing) = names.get(name) {
        return existing;
    }

    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(leaked);
    leaked
}

impl<'de> Deserialize<'de> for Harness {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;

        Ok(Harness::from_wire_name(&name).unwrap_or_else(|| Harness::Other(intern(&name))))
    }
}

impl From<Harness> for String {
    fn from(harness: Harness) -> String {
        harness.wire_name()
    }
}

impl Harness {
    /// Every harness this build offers.
    ///
    /// [`Harness::Other`] is deliberately absent: it is a value read off disk,
    /// never one to pick, so a picker or an availability read built from this
    /// cannot offer it.
    pub const ALL: [Harness; 8] = [
        Harness::ClaudeCode,
        Harness::Codex,
        Harness::Pi,
        Harness::Omp,
        Harness::Fx,
        Harness::Grok,
        Harness::OpenCode,
        Harness::Antigravity,
    ];

    /// How the wire spells it — what `dray new --harness` takes and what an
    /// index entry holds.
    ///
    /// Every caller that needs the *set* of spellings builds it from
    /// [`Harness::ALL`] rather than writing a second list — that second copy is
    /// what drifts, and `--harness pi` was once refused by a hand-written match
    /// in `orchestration` for a harness the app could already run.
    ///
    /// Spelled out here rather than read back out of the serializer: the enum
    /// serializes `into = "String"` *through this function*, so asking serde
    /// would recurse.
    pub fn wire_name(self) -> String {
        match self {
            Harness::ClaudeCode => "claude_code".to_string(),
            Harness::Codex => "codex".to_string(),
            Harness::Pi => "pi".to_string(),
            Harness::Omp => "omp".to_string(),
            Harness::Fx => "fx".to_string(),
            Harness::Grok => "grok".to_string(),
            Harness::OpenCode => "opencode".to_string(),
            Harness::Antigravity => "antigravity".to_string(),
            Harness::Acp(id) => format!("{ACP_PREFIX}{id}"),
            Harness::Other(name) => name.to_string(),
        }
    }

    /// The harness that spelling names, if this build has one. An `acp:` name
    /// always does, whether or not this machine has that agent added: a send
    /// to one it lacks is refused at spawn with a sentence that says so.
    pub fn from_wire_name(name: &str) -> Option<Harness> {
        if let Some(id) = name.strip_prefix(ACP_PREFIX) {
            return acp_agent::valid_id(id).then(|| Harness::Acp(intern(id)));
        }
        Harness::ALL.into_iter().find(|h| h.wire_name() == name)
    }

    /// The added agent's id, where this is one.
    pub fn acp_id(self) -> Option<&'static str> {
        match self {
            Harness::Acp(id) => Some(id),
            _ => None,
        }
    }

    /// Whether this build has a CLI to spawn for it.
    ///
    /// The one question every path from a [`Harness`] to a running child has to
    /// ask. False for [`Harness::Other`] and nothing else: a name this build
    /// cannot resolve must be *refused*, never fall back to Claude Code —
    /// spawning the wrong agent into somebody's session is the failure the
    /// tolerant read is protecting against, not a milder version of it.
    pub fn names_a_cli(self) -> bool {
        !matches!(self, Harness::Other(_))
    }
}

/// When a fast-mode pick can reach the child, if at all.
///
/// One enum rather than a pair of bools, because the answers are not two
/// independent questions: "offered" and "changeable" would let a harness claim
/// a combination no CLI has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastMode {
    /// No route to it on this CLI's wire. pi plumbs `serviceTier` through its
    /// provider layer and populates it from nowhere: no flag, no settings key,
    /// and `set_model`/`set_session_name` are the only setters its RPC has.
    Unsupported,
    /// Reaches a running child. Claude Code's `apply_flag_settings` carries
    /// `{"fastMode": <bool>}` both ways, verified against v2.1.270 — the reply
    /// is `success` and the next `init`/`result` reports the new state. fx
    /// 0.0.14's `fast` config option does the same per session, and Codex's
    /// `serviceTier` rides the next `turn/start` and sticks to the thread.
    InPlace,
}

impl FastMode {
    /// Whether the reader can be offered it here at all.
    pub fn offered(self) -> bool {
        self != FastMode::Unsupported
    }
}

/// What [`crate::session`] has to know about a harness, in one place.
///
/// Every field here was an equality test against a *named* harness scattered
/// through that file. Two of the eight branch sites are `match` arms the
/// compiler checks; the other six were `==`, and a third harness slips past
/// every one of them silently and in the wrong direction — the worktree rule
/// kept treating "make the tree myself" as Codex's alone, so a pi worktree
/// session would have bailed inside `Session::init` with its index row already
/// written.
///
/// **These describe what Dray does, not what the CLI can do.** grok's stance
/// moves on `/always-approve on` sent as prompt text and this build still
/// respawns for one, because that costs a bubble. A `false` is safe in a way
/// a `true` is not: replacing a child always applies the change, where applying
/// it in place is only correct if the wire really carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// Whether the CLI creates a worktree itself, given a name.
    ///
    /// Claude Code's `-w` does. Nothing else has such a flag, so Dray resolves
    /// a base ref and makes the tree before the spawn — and a harness wrongly
    /// marked `true` here never gets a tree at all.
    pub creates_own_worktree: bool,
    /// Whether a running child can be moved onto another model without being
    /// replaced.
    pub applies_model_in_place: bool,
    /// Whether a running child can be moved onto another effort.
    ///
    /// False for Claude Code, and that is the CLI's own fact rather than a
    /// choice here: there is no `set_effort` control request, and an `effort`
    /// field on `set_model` is accepted and ignored.
    pub applies_effort_in_place: bool,
    /// Whether a running child can be moved onto another permission mode.
    pub applies_permission_in_place: bool,
    /// Where this harness's fast mode can be reached from, if anywhere.
    pub fast_mode: FastMode,
    /// Whether the CLI expands an `@path` mention in a prompt into the file's
    /// contents.
    ///
    /// Claude Code's own parser does, before the model turn and with no tool
    /// call on the wire, which is what makes a non-image attachment cost a path
    /// rather than a context window. Neither other harness has such a parser, so
    /// an `@path` sent there reaches the model as literal punctuation it has to
    /// guess the meaning of — the file is named in prose instead, which any
    /// model can read and act on with its own tools.
    pub expands_at_mentions: bool,
    /// Whether a session can be forked.
    pub forkable: bool,
    /// Whether a fork has a second half only the CLI can perform.
    ///
    /// Claude Code's does. What Dray copies is its *own* log; the conversation
    /// the CLI holds is forked lazily on the first send, with
    /// `--resume <parent> --fork-session`, so the fork's index entry carries
    /// `fork_from` as an instruction until that happens. grok's does too, by
    /// the same route for a different reason: its fork is one eager request,
    /// so what the instruction defers is not the copy but the *call*, made on
    /// the child the first send was going to spawn anyway.
    ///
    /// pi's does not, and that makes pi's fork the simpler of the two. Its
    /// resume handle is a *file*, so copying that file is the entire fork — the
    /// first send is an ordinary spawn on a session that already holds the
    /// conversation. Setting `fork_from` there would be an instruction with
    /// nothing to carry it out.
    pub fork_needs_cli: bool,
}

/// OpenCode 2 on Windows. OpenCode publishes no `install.ps1` (404), but its
/// `install` script does this same thing under Git Bash: the newest
/// `@opencode/cli` binary package off npm's registry (`-baseline` for a CPU
/// without AVX2), its `opencode.exe` into `~/.opencode/bin`, which `binpath`
/// knows. The user `PATH` gets the folder too, for the reader's own
/// terminals. Needs nothing but PowerShell and Windows' own `tar`. The CPU and
/// `PATH` steps call into .NET, which a PC that locks PowerShell down refuses,
/// so each goes on without, taking AVX2 as there.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const OPENCODE_WINDOWS_INSTALL: &str = concat!(
    "$ErrorActionPreference='Stop';$ProgressPreference='SilentlyContinue';",
    "$a=if($env:PROCESSOR_ARCHITECTURE -eq 'ARM64'){'arm64'}else{'x64'};",
    "$k=try{(Add-Type -MemberDefinition '[DllImport(\"kernel32.dll\")] public static extern bool IsProcessorFeaturePresent(int f);' -Name K -Namespace OpenCodeInstall -PassThru)::IsProcessorFeaturePresent(40)}catch{$true};",
    "if($a -eq 'x64' -and -not $k){$a='x64-baseline'};",
    "$v=(Invoke-RestMethod https://registry.npmjs.org/@opencode/cli/latest).version;",
    "$t=Join-Path $env:TEMP \"opencode-install-$v\";New-Item -ItemType Directory -Force $t|Out-Null;",
    "Invoke-WebRequest \"https://registry.npmjs.org/@opencode/cli-windows-$a/-/cli-windows-$a-$v.tgz\" -OutFile \"$t\\cli.tgz\";",
    "& \"$env:SystemRoot\\System32\\tar.exe\" -xzf \"$t\\cli.tgz\" -C $t;if($LASTEXITCODE){throw 'could not unpack OpenCode'};",
    "$d=Join-Path $HOME '.opencode\\bin';New-Item -ItemType Directory -Force $d|Out-Null;",
    "Move-Item -Force \"$t\\package\\bin\\opencode.exe\" \"$d\\opencode.exe\";Remove-Item -Recurse -Force $t;",
    "try{$p=[Environment]::GetEnvironmentVariable('Path','User');",
    "if(\";$p;\" -notlike \"*;$d;*\"){$n=(@($d,$p)|Where-Object{$_}) -join ';';[Environment]::SetEnvironmentVariable('Path',$n,'User')}}catch{};",
    "Write-Output \"installed OpenCode $v\"",
);

impl Harness {
    /// The one table. Exhaustive, so a harness added later is asked every
    /// question the last one was asked.
    pub fn caps(self) -> Capabilities {
        match self {
            // Both switches are control requests on its own channel, verified
            // against the CLI: the reply after `set_model` comes from the new
            // model, so no respawn is needed.
            Harness::ClaudeCode => Capabilities {
                creates_own_worktree: true,
                applies_model_in_place: true,
                applies_effort_in_place: false,
                applies_permission_in_place: true,
                fast_mode: FastMode::InPlace,
                expands_at_mentions: true,
                forkable: true,
                fork_needs_cli: true,
            },
            // Every control rides the next `turn/start`, which sticks to the
            // thread: model, effort, approval policy, `sandboxPolicy` and
            // `serviceTier`, measured on 0.164. Forked by `thread/fork` on the
            // fork's first spawn, the lazy route Claude Code's takes.
            Harness::Codex => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: true,
                applies_effort_in_place: true,
                applies_permission_in_place: true,
                fast_mode: FastMode::InPlace,
                expands_at_mentions: false,
                forkable: true,
                fork_needs_cli: true,
            },
            // pi has no worktree flag. Model and effort go through `set_model`
            // and `set_thinking_level`, mid-run included; the stance is
            // `--tools`, fixed at spawn, so changing it is a respawn.
            //
            // Forkable, and by the cheapest route of the three. pi's own `fork`
            // is still the wrong tool — `clone` hijacks the running process,
            // and `--fork` and `--session` are refused together, so pi would
            // name the file rather than take the one Dray chose. It is not
            // needed: pi's resume handle *is* a file, so copying it is the whole
            // fork. Verified live — a pi spawned on a copy reports the new path,
            // counts the parent's messages, and quotes its first prompt back.
            Harness::Pi => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: true,
                applies_effort_in_place: true,
                applies_permission_in_place: false,
                fast_mode: FastMode::Unsupported,
                expands_at_mentions: false,
                forkable: true,
                fork_needs_cli: false,
            },
            // pi's, measured on omp 19.8: `set_model` and `set_thinking_level`
            // land mid-run, and the stance is `--approval-mode` (or `--tools`
            // for Plan), fixed at spawn. Forked by copying its session folder
            // under a new id, which `--session-id` then opens.
            Harness::Omp => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: true,
                applies_effort_in_place: true,
                applies_permission_in_place: false,
                fast_mode: FastMode::Unsupported,
                expands_at_mentions: false,
                forkable: true,
                fork_needs_cli: false,
            },
            // ACP carries all four as session settings —
            // `session/set_config_option` for model, effort and fast,
            // `session/set_mode` for the stance — each verified live to move
            // the session's own `currentValue`. Model, effort and fast write
            // nothing to fx's settings file; the stance does, by fx's design
            // since 0.0.14.
            //
            // Forkable by pi's route: `fx session recover` copies the
            // conversation at the press with no child needed, so the first send
            // is an ordinary `session/resume` of the copy. 0.0.15's `/fork` is
            // TUI-only, with no ACP method. No `-w`; Dray makes the tree.
            Harness::Fx => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: true,
                applies_effort_in_place: true,
                applies_permission_in_place: true,
                fast_mode: FastMode::InPlace,
                expands_at_mentions: false,
                forkable: true,
                fork_needs_cli: false,
            },
            // ACP again, and the split from fx one row up is the whole of what
            // grok's own wire says. `session/set_config_option` moves model and
            // effort on a running child, both verified live — the reply
            // restates the session's whole option list and a `session/resume`
            // in a fresh process comes back on the level that was set.
            //
            // The stance is the opposite answer, and it is measured rather than
            // cautious: `session/set_mode` answers `{}` for `bypassPermissions`,
            // for grok's own `always-approve` and for `nonsense-mode` alike and
            // changes nothing — a shell command still raised a card after it.
            // `_meta.permissionMode` carrying Claude's enum is swallowed the
            // same way. What does move it is `/always-approve on` sent as
            // *prompt text*, which costs a bubble in the transcript for a
            // setting change, so a stance change is a respawn here.
            //
            // Forkable, and by Claude Code's route rather than pi's despite
            // being the eager call of the two. `_x.ai/session/fork` copies the
            // conversation inside the request, so it needs a child to make it
            // on — and the *first send's own spawn* is that child, arriving for
            // free on exactly the send that needs it. So the CLI's half rides
            // the spawn as Claude Code's does and this is `fork_needs_cli`,
            // where forking at the moment the reader asks would cost a child
            // process and its MCP servers per fork, for a row that may never be
            // sent to.
            //
            // Measured: the call answers in **0.07s** on a child with no
            // session open at all, since it reads the parent off grok's own
            // store rather than out of a live session — including a parent
            // whose child is alive in another process and finished a turn a
            // moment earlier.
            Harness::Grok => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: true,
                applies_effort_in_place: true,
                applies_permission_in_place: false,
                // **The twin id is the mechanism.** grok has no fast flag and no
                // settings key: `grok-4.7-build-fast` is the fast tier of
                // `grok-4.7`, a row in the same list. So the switch is a model
                // switch, which grok takes on a running child — the gateway's
                // `-fast` ids name a tier the same way, and are hidden from the
                // picker for the same reason.
                fast_mode: FastMode::InPlace,
                expands_at_mentions: false,
                forkable: true,
                fork_needs_cli: true,
            },
            // ACP, and plain ACP. `session/set_config_option` moves model and
            // effort on a running child, mid-turn included, measured on 1.19.5.
            // The stance is permission rules read from `OPENCODE_PERMISSION` at
            // spawn, so it is a respawn. No fast tier.
            //
            // Forked by Codex's lazy route: `session/fork` names the parent's
            // OpenCode id, which the fork's entry takes at the press, and runs
            // on the first send's own spawn. In place only — OpenCode keeps the
            // copy in the parent's folder whatever `cwd` it is handed.
            Harness::OpenCode => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: true,
                applies_effort_in_place: true,
                applies_permission_in_place: false,
                fast_mode: FastMode::Unsupported,
                expands_at_mentions: false,
                forkable: true,
                fork_needs_cli: true,
            },
            // ACP once more, through `agy acp`. `session/set_config_option`
            // moves `model`, `thought_level` and `mode` on a live session,
            // measured on 1.5.26. The stance is `mode` (default, auto, plan),
            // except Bypass, which is `--dangerously-skip-permissions` at spawn:
            // see `stance_in_place`. Forked by `session/fork` on the fork's
            // first send, OpenCode's lazy route. No fast tier.
            Harness::Antigravity => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: true,
                applies_effort_in_place: true,
                applies_permission_in_place: true,
                fast_mode: FastMode::Unsupported,
                expands_at_mentions: false,
                forkable: true,
                fork_needs_cli: true,
            },
            // Plain ACP, driven by what the agent says on the wire: model and
            // level are config options (or the older `session/set_model`), the
            // stance is its own mode or Dray answering its asks. Forked by
            // `session/fork` on the fork's first send, OpenCode's lazy route —
            // but ACP's fork is unstable and per agent, so `SessionManager::fork`
            // asks the agent's own `initialize` and refuses one without it.
            Harness::Acp(_) => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: true,
                applies_effort_in_place: true,
                applies_permission_in_place: true,
                fast_mode: FastMode::Unsupported,
                expands_at_mentions: false,
                forkable: true,
                fork_needs_cli: true,
            },
            // A session some other build wrote and this one cannot run. `false`
            // throughout: the row still draws, so the reader can see the session
            // is there and read its transcript, and `names_a_cli` is what stops
            // anything spawning a child for a CLI it cannot name.
            Harness::Other(_) => Capabilities {
                creates_own_worktree: false,
                applies_model_in_place: false,
                applies_effort_in_place: false,
                applies_permission_in_place: false,
                fast_mode: FastMode::Unsupported,
                expands_at_mentions: false,
                forkable: false,
                fork_needs_cli: false,
            },
        }
    }

    /// What to call it in a sentence somebody reads.
    pub fn label(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "Claude Code",
            Harness::Codex => "Codex",
            Harness::Pi => "pi",
            Harness::Omp => "omp",
            Harness::Fx => "fx",
            // xAI's own name for the product, which is what its docs and its
            // installer call it — `grok` alone is the chat assistant.
            Harness::Grok => "Grok Build",
            Harness::OpenCode => "OpenCode",
            Harness::Antigravity => "Antigravity",
            Harness::Acp(id) => acp_agent::label_of(id),
            // Its own spelling, the only thing known about it — and the honest
            // thing to put in a sentence, since the name a newer build wrote is
            // the one its reader will recognise.
            Harness::Other(name) => name,
        }
    }

    /// The command that installs it: run by onboarding's Install, or copied into
    /// a terminal by the reader.
    ///
    /// Each vendor's own installer, not npm: it is the one route that needs
    /// nothing already on the machine (no Node, no package manager) and it is
    /// the one every other install surface — the vendor's own docs, `dray
    /// update`'s pattern for itself — already points at. Both verified live
    /// (`curl -fsSL … | sh -n`, a dry parse, not a run) before landing here.
    ///
    /// Run only for an agent that is not on the machine at all, so it never puts
    /// a second copy beside one the reader installed some other way.
    #[cfg(not(windows))]
    pub fn install_command(self) -> &'static str {
        self.unix_install_command()
    }

    /// [`install_command`](Self::install_command) for a Mac or Linux machine,
    /// whatever this one runs: a Boat sandbox is Linux even when the server
    /// driving it is on Windows.
    pub fn unix_install_command(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "curl -fsSL https://claude.ai/install.sh | bash",
            Harness::Codex => "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
            // pi also publishes to npm, and the page below names that route for
            // anyone who wants it. This is the one that needs nothing already
            // installed, which is the rule the other two follow.
            Harness::Pi => "curl -fsSL https://pi.dev/install.sh | sh",
            // The prebuilt binary to `~/.local/bin/omp`, checksum-verified.
            Harness::Omp => "curl -fsSL https://omp.sh/install | sh",
            // Vercel's own installer, off fx.sh/docs/getting-started/installation.
            Harness::Fx => "curl -fsSL https://fx.sh/setup.sh | bash",
            Harness::Grok => "curl -fsSL https://x.ai/cli/install.sh | bash",
            // OpenCode 2's. `/install` is OpenCode 1's and stays 1's. Both
            // install to `~/.opencode/bin`, which `binpath` knows.
            Harness::OpenCode => "curl -fsSL https://opencode.ai/v2/install | bash",
            // Installs to `~/.local/bin/agy`, and agy updates itself from there.
            Harness::Antigravity => "curl -fsSL https://antigravity.google/cli/install.sh | bash",
            // Installed from Settings, from the registry's own listing.
            Harness::Acp(_) => "",
            // Empty, because there is nothing to install: the CLI is not what
            // is missing, this build is. A command guessed from the name would
            // be the one thing worse than no command.
            Harness::Other(_) => "",
        }
    }

    /// On Windows, the PowerShell installer each vendor publishes beside its
    /// `install.sh`, which Git Bash cannot stand in for: Claude Code's refuses
    /// MINGW. fx runs on macOS and Linux alone (its docs, and no Windows build
    /// on releases.fx.sh), so it answers empty.
    #[cfg(windows)]
    pub fn install_command(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "irm https://claude.ai/install.ps1 | iex",
            Harness::Codex => "irm https://chatgpt.com/codex/install.ps1 | iex",
            Harness::Pi => "irm https://pi.dev/install.ps1 | iex",
            Harness::Omp => "irm https://omp.sh/install.ps1 | iex",
            Harness::Grok => "irm https://x.ai/cli/install.ps1 | iex",
            Harness::Antigravity => "irm https://antigravity.google/cli/install.ps1 | iex",
            Harness::OpenCode => OPENCODE_WINDOWS_INSTALL,
            Harness::Fx | Harness::Acp(_) | Harness::Other(_) => "",
        }
    }

    /// Whether the CLI runs on this OS at all: fx has no Windows build.
    pub fn runs_here(self) -> bool {
        !(cfg!(windows) && self == Harness::Fx)
    }

    /// "Install it with `…`", or the vendor's page where there is no command
    /// to give, for a sentence that goes on to say what to do next. A command
    /// too long to read in a sentence, OpenCode's on Windows, gives the page.
    pub fn install_advice(self) -> String {
        match (self.install_command(), self.docs_url()) {
            ("", "") => format!("Dray can't install {}", self.label()),
            ("", docs) => format!("Install it from {docs}"),
            (command, docs) if command.len() > 100 && !docs.is_empty() => format!("Install it from {docs}"),
            (command, _) => format!("Install it with `{command}`"),
        }
    }

    /// Where the vendor documents installing it, for the reader without `curl`
    /// or wary of piping one into a shell — the escape hatch
    /// [`install_command`](Self::install_command) exists beside rather than
    /// behind.
    pub fn docs_url(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "https://code.claude.com/docs/en/quickstart",
            Harness::Codex => "https://learn.chatgpt.com/docs/codex/cli",
            Harness::Pi => "https://pi.dev/docs/latest",
            Harness::Omp => "https://github.com/can1357/oh-my-pi#install",
            Harness::Fx => "https://fx.sh/docs/getting-started/installation",
            Harness::Grok => "https://docs.x.ai/build/quickstart",
            Harness::OpenCode => "https://opencode.ai/docs/",
            Harness::Antigravity => "https://antigravity.google/docs/cli/overview",
            Harness::Acp(_) => "",
            // Empty, so the notice draws no link rather than a wrong one: the
            // cure here is a newer Dray, not a CLI to install.
            Harness::Other(_) => "",
        }
    }

    /// The command that logs it in, spelled the way a reader would type it.
    ///
    /// Both verified against the installed CLIs rather than guessed:
    /// `claude auth --help` lists `login`, and Claude Code's own error prose
    /// names `claude auth login` outright. `codex login` is a top-level
    /// subcommand. Neither has a non-interactive form worth reaching for, so
    /// both want a real terminal — which is the whole shape of the cure.
    pub fn login_command(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "claude auth login",
            Harness::Codex => "codex login",
            // `pi auth login` (pi 1.5.1) needs a provider and this line has
            // none, so it opens pi and [`Harness::login_hint`] says to type
            // `/login` there. The Accounts tab knows the provider and uses
            // `pi auth login <provider>`.
            Harness::Pi => "pi",
            // `omp login` asks which provider, then runs its sign-in.
            Harness::Omp => "omp login",
            // `fx login [vercel|codex|grok]` — bare, it asks which. Verified
            // against `fx --help`.
            Harness::Fx => "fx login",
            // A browser flow against `auth.x.ai`, or `--device-auth` where
            // there is no browser to open. The plain form is the one to name.
            Harness::Grok => "grok login",
            // Asks which provider, then for its key or a browser sign-in.
            Harness::OpenCode => "opencode auth login",
            // agy has no login subcommand: run bare, it signs in before anything
            // else, and `/login` there switches account.
            Harness::Antigravity => "agy",
            // Its own business, done in its own CLI.
            Harness::Acp(_) => "",
            // Nothing to log in to, for the same reason there is nothing to
            // install: this build cannot name the CLI, let alone drive it.
            Harness::Other(_) => "",
        }
    }

    /// The same command as arguments after the *resolved* binary.
    ///
    /// The launcher cannot use [`login_command`](Self::login_command): a
    /// `.command` script runs under launchd's `PATH`, which holds no `claude`
    /// installed to `~/.local/bin` — the trap [`binpath`](crate::binpath)
    /// exists to solve, one layer out. So the reader copies one spelling and
    /// the terminal runs another, and a test pins the two together.
    pub fn login_args(self) -> &'static [&'static str] {
        match self {
            Harness::ClaudeCode => &["auth", "login"],
            Harness::Codex => &["login"],
            Harness::Pi => &[],
            Harness::Omp => &["login"],
            Harness::Fx => &["login"],
            Harness::Grok => &["login"],
            Harness::OpenCode => &["auth", "login"],
            Harness::Antigravity => &[],
            Harness::Acp(_) | Harness::Other(_) => &[],
        }
    }

    /// What the reader still has to do once [`Harness::login_command`] has run,
    /// or `None` where the command is the whole cure.
    ///
    /// Only pi needs one, and it needs one badly: its command opens a TUI
    /// rather than starting a login, so without this the notice hands over a
    /// terminal and no next step. Drawn beside the sentence rather than in the
    /// button's tooltip — a reader who clicks without hovering would otherwise
    /// meet the TUI never having been told.
    ///
    /// pi's credentials are **per provider**, which is why the hint names
    /// picking one. It is also why pi can be logged in for one provider and
    /// out for another, and why a working Codex session says nothing about
    /// whether pi can reach the same account: the two keep separate stores.
    pub fn login_hint(self) -> Option<&'static str> {
        match self {
            Harness::Pi => Some("then type /login and pick the provider"),
            // Per provider too, and the command asks which. A working Codex
            // login says nothing about fx: it keeps its own store.
            Harness::Fx | Harness::OpenCode | Harness::Omp => Some("and pick the provider it asks for"),
            Harness::Antigravity => Some("and sign in with Google"),
            Harness::ClaudeCode | Harness::Codex | Harness::Grok | Harness::Acp(_) | Harness::Other(_) => None,
        }
    }
}

#[cfg(test)]
mod login_tests {
    use super::Harness;

    /// A harness that can be driven has to be able to say how to log into it.
    /// An empty command reaches the notice as a Log in button that runs the
    /// binary bare and a Copy button that copies nothing.
    #[test]
    fn every_drivable_harness_names_a_login() {
        for harness in Harness::ALL {
            assert!(
                !harness.login_command().is_empty(),
                "{harness:?} draws a login notice with no command in it"
            );
        }
    }

    /// The pairing is the rule, not pi being the one with a hint. A command
    /// that lands somewhere other than a login needs the rest said out loud,
    /// and `login_args` is how you tell the two apart: an empty one means the
    /// command opens the CLI rather than starting anything.
    #[test]
    fn a_login_that_only_opens_the_cli_carries_a_hint() {
        for harness in Harness::ALL {
            if harness.login_args().is_empty() {
                assert!(
                    harness.login_hint().is_some(),
                    "{harness:?} opens its CLI and says nothing about what to do there"
                );
            }
        }
    }

    /// `Other` is the harness this build cannot name, let alone drive, so it
    /// must not claim a cure. It is excluded from `ALL`, which is why the two
    /// tests above cannot cover it.
    #[test]
    fn an_unknown_harness_offers_nothing() {
        let unknown = Harness::Other("some_future_agent");
        assert!(unknown.login_command().is_empty());
        assert!(unknown.login_hint().is_none());
    }
}

#[cfg(test)]
mod prompt_tests {
    /// A harness missing the line is an agent that answers "Dray can't do
    /// that" and stops there, on that harness alone.
    #[test]
    fn every_prompt_offers_a_feature_request() {
        for prompt in [
            include_str!("claude_code/system_prompt.md"),
            include_str!("codex/developer_instructions.md"),
            include_str!("fx/system_prompt.md"),
            include_str!("grok/system_prompt.md"),
            include_str!("pi/system_prompt.md"),
            include_str!("omp/system_prompt.md"),
            include_str!("opencode/system_prompt.md"),
            include_str!("antigravity/system_prompt.md"),
        ] {
            assert!(prompt.contains("gh issue create --repo monorepo-labs/dray"));
            assert!(prompt.contains("https://github.com/monorepo-labs/dray/issues/new?title="));
        }
    }

    /// agy tries its sandbox first unless told otherwise, and on a Mac nothing
    /// but leaving it, one command at a time, reaches Dray's socket.
    #[test]
    fn antigravity_runs_dray_alone_outside_its_sandbox() {
        let prompt = include_str!("antigravity/system_prompt.md");
        assert!(prompt.contains("set it to true for a `dray` command from the first try"));
        assert!(prompt.contains("Never bypass the sandbox for anything else"));
        // A secret read alone would print it.
        assert!(prompt.contains("`dray secret get <grant>`, which goes inside the single command"));
    }

    /// A harness missing the line is an agent that never knows the user's
    /// terminal tab is there to read.
    #[test]
    fn every_prompt_and_the_skill_name_the_terminal() {
        for prompt in [
            include_str!("claude_code/system_prompt.md"),
            include_str!("codex/developer_instructions.md"),
            include_str!("fx/system_prompt.md"),
            include_str!("grok/system_prompt.md"),
            include_str!("pi/system_prompt.md"),
            include_str!("omp/system_prompt.md"),
            include_str!("opencode/system_prompt.md"),
            include_str!("antigravity/system_prompt.md"),
            include_str!("../../../../cli/skill/SKILL.md"),
        ] {
            assert!(prompt.contains("dray terminal run"));
        }
    }
}
