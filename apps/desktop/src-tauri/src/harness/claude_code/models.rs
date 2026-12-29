//! Which models Claude Code can run here, asked of Claude Code.
//!
//! The `initialize` reply carries `models` (v2.1.310): the bare aliases plus
//! every pinned generation the CLI still serves, each with its own effort
//! ladder and fast-mode flag. Read the way Codex's `model/list` is, with
//! [`claude_models`] as the fallback — what the picker draws until the probe
//! lands and wherever it cannot run.
//!
//! **The first read waits for it, briefly, and nothing after does.** The picker
//! repairs the composer's pick against whatever list lands first, so answering
//! the table at once moved a remembered `claude-opus-4-6` onto `opus` before
//! the real list could name it. So [`list`] waits up to [`FIRST_WAIT`] for the
//! probe (0.84s measured) and falls back to the table past that; a probe landing
//! later still emits `models_changed`, fx's bargain.

use super::commands::initialize;
use crate::models::{claude_models, Effort, Model, ModelId};
use crate::sink::Sink;
use serde::Deserialize;
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    LazyLock,
};
use std::time::Duration;
use tokio::sync::watch;

#[derive(Clone)]
enum Probe {
    Pending,
    Listed(Vec<Model>),
    Failed,
}

/// What the CLI last listed. Kept across a [`forget`], so a refresh serves the
/// old answer while the new one is read rather than flashing the table.
static STATE: LazyLock<watch::Sender<Probe>> = LazyLock::new(|| watch::channel(Probe::Pending).0);

/// Whether a probe has been started since the last [`forget`]. A failed one is
/// not retried until then: the CLI does not grow a model list by being asked
/// again, and a probe is a child.
static PROBED: AtomicBool = AtomicBool::new(false);

/// How long the first read waits on the probe. A hung CLI costs the picker this
/// once, where the probe's own timeout is 15s.
const FIRST_WAIT: Duration = Duration::from_secs(4);

/// What the picker draws: the CLI's own list once read, the table otherwise.
pub async fn list(sink: &Sink) -> Vec<Model> {
    if !PROBED.swap(true, Ordering::SeqCst) {
        let sink = sink.clone();
        tokio::spawn(async move {
            match probe().await {
                Ok(models) => {
                    STATE.send_replace(Probe::Listed(models));
                    if let Err(err) = sink.emit("models_changed", ()) {
                        eprintln!("[claude models_changed emit err] {err}");
                    }
                }
                Err(err) => {
                    eprintln!("[claude models] {err:#}");
                    // A refresh's failure keeps the list it already had.
                    STATE.send_if_modified(|state| {
                        let pending = matches!(state, Probe::Pending);
                        if pending {
                            *state = Probe::Failed;
                        }
                        pending
                    });
                }
            }
        });
    }

    let mut answer = STATE.subscribe();
    let _ = tokio::time::timeout(
        FIRST_WAIT,
        answer.wait_for(|state| !matches!(state, Probe::Pending)),
    )
    .await;
    listed().unwrap_or_else(claude_models)
}

fn listed() -> Option<Vec<Model>> {
    match &*STATE.borrow() {
        Probe::Listed(models) => Some(models.clone()),
        Probe::Pending | Probe::Failed => None,
    }
}

/// Every model this build can name for Claude Code: what the CLI listed, then
/// any table row it did not, so a session on a model the CLI has since dropped
/// still resumes and fails in the CLI's own words.
pub fn known() -> Vec<Model> {
    let mut models = listed().unwrap_or_default();
    for row in claude_models() {
        if !models.iter().any(|m| m.id == row.id) {
            models.push(row);
        }
    }
    models
}

/// The model with this id, or a stand-in for a pinned `claude-*` id nothing has
/// listed yet.
///
/// The stand-in is Codex's rule for Codex's reason: the list lives in memory, so
/// after a restart a session on `claude-opus-4-6` would otherwise read as
/// "unknown model" until the probe lands, and for good if it never does. Every
/// pinned id the CLI lists starts `claude-`, which is also what keeps another
/// harness's alias out. No ladder, so that one spawn omits `--effort`; the
/// recorded level is untouched.
pub fn find(id: &ModelId) -> Option<Model> {
    if id.is_unset() {
        return None;
    }

    known().into_iter().find(|m| &m.id == id).or_else(|| {
        // No `/`: that is pi's `provider/model`, and a pi plugin provider named
        // `claude-…` (pi-claude-bridge) otherwise read as Claude Code's, which
        // refused every one of its models as "not a pi model".
        let id_str = id.as_str();
        (id_str.starts_with("claude-") && !id_str.contains('/')).then(|| Model {
            id: id.clone(),
            label: id.to_string(),
            efforts: Vec::new(),
            default_effort: None,
            arg: id.to_string(),
            provider: String::new(),
            accepts_images: true,
            secondary: true,
            supports_fast: false,
            free: None,
        })
    })
}

/// Makes the next [`list`] ask the CLI again.
pub fn forget() {
    PROBED.store(false, Ordering::SeqCst);
}

async fn probe() -> anyhow::Result<Vec<Model>> {
    // The list is the account's, not the project's, so any directory answers.
    let home = std::env::home_dir().unwrap_or_else(|| "/".into());
    let reply = initialize(&home.to_string_lossy()).await?;
    let models = read(&reply);
    anyhow::ensure!(!models.is_empty(), "the CLI listed no models this build could read");
    Ok(models)
}

/// Whether fast mode is retired on the model this id runs as.
///
/// Opus 4.8's was deprecated in v2.1.316 and is removed on 2026-11-30, after
/// which a fast request there fails the turn with no fallback to standard
/// speed. v2.1.316 still lists the row with `supportsFastMode: true`, so the
/// flag alone would keep offering a switch that breaks the session. Matched on
/// the resolved id, so an alias pointed at Opus 4.8 is caught too.
fn fast_retired(resolved: &str) -> bool {
    resolved.contains("opus-4-8")
}

/// One `models` row. Read row by row, so a shape the CLI changes costs that row
/// and not the list.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    value: String,
    display_name: String,
    /// "Opus 5.5 · Best for everyday, complex tasks" — the version's only home
    /// where `display_name` is the bare family.
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    supports_effort: bool,
    #[serde(default)]
    supported_effort_levels: Vec<String>,
    #[serde(default)]
    supports_fast_mode: bool,
    /// The id an alias runs as — `opus` is `claude-opus-5-5` today.
    #[serde(default)]
    resolved_model: Option<String>,
    /// A model the CLI names but will not run here — "update Claude Code to use
    /// it". Untyped since none has been captured; anything but absent, null or
    /// `false` reads as disabled.
    #[serde(default)]
    disabled: Value,
}

/// The row's name with its version.
///
/// A CLI that does not know the account's plan — `claude setup-token`'s
/// `CLAUDE_CODE_OAUTH_TOKEN` in a home with no login cached — names the
/// aliases by family alone ("Opus") and moves the version into `description`
/// ("Opus 5.5 · Best for everyday, complex tasks"), so the picker read "Opus"
/// on a server where the Mac read "Opus 5.5". Taken from the description where
/// it leads with the name, else built from `resolvedModel`.
fn label(row: &Row) -> String {
    let name = row.display_name.trim();
    if name.chars().any(|c| c.is_ascii_digit()) {
        return name.to_string();
    }
    let head = row.description.as_deref().and_then(|d| d.split(" · ").next()).map(str::trim);
    if let Some(head) = head.filter(|h| h.starts_with(name) && h.chars().any(|c| c.is_ascii_digit())) {
        return head.to_string();
    }
    row.resolved_model
        .as_deref()
        .and_then(|resolved| versioned_name(name, resolved))
        .unwrap_or_else(|| name.to_string())
}

/// "Opus 5.5" out of `claude-opus-5-5`, for a row named "Opus". A date stamp
/// is no part of the name, and an id that is not this family's answers `None`.
fn versioned_name(name: &str, resolved: &str) -> Option<String> {
    let (family, version) = resolved.strip_prefix("claude-")?.split_once('-')?;
    if !family.eq_ignore_ascii_case(name) {
        return None;
    }
    let parts: Vec<&str> = version
        .split('-')
        .take_while(|p| !p.is_empty() && p.len() < 8 && p.bytes().all(|b| b.is_ascii_digit()))
        .collect();
    (!parts.is_empty()).then(|| format!("{name} {}", parts.join(".")))
}

/// The reply's `models` folded into the picker's list.
///
/// `default` is left out: it is the CLI's name for its own pick, which Dray
/// makes itself. A row the table names keeps the table's place and shortlist
/// tier, so a fresh install still seeds Fable and Opus. One it has never heard
/// of leads if it is a bare alias — a new family — and sits under "Shortlist
/// models" if it is a pinned id, the shape every previous generation takes.
fn read(reply: &Value) -> Vec<Model> {
    let table = claude_models();
    let rows = reply.get("models").and_then(Value::as_array).cloned().unwrap_or_default();

    let mut models: Vec<Model> = rows
        .into_iter()
        .filter_map(|row| serde_json::from_value::<Row>(row).ok())
        .filter(|row| row.value != "default" && matches!(row.disabled, Value::Null | Value::Bool(false)))
        .map(|row| {
            let known = table.iter().find(|m| m.id.as_str() == row.value);
            let efforts: Vec<Effort> = if row.supports_effort {
                row.supported_effort_levels.iter().filter_map(|e| Effort::from_arg(e)).collect()
            } else {
                Vec::new()
            };
            Model {
                id: ModelId::new(&row.value),
                label: label(&row),
                default_effort: efforts
                    .contains(&Effort::High)
                    .then_some(Effort::High)
                    .or(efforts.last().copied()),
                efforts,
                arg: row.value.clone(),
                provider: String::new(),
                accepts_images: true,
                secondary: known.map_or(row.value.contains('-'), |m| m.secondary),
                supports_fast: row.supports_fast_mode
                    && !fast_retired(row.resolved_model.as_deref().unwrap_or(&row.value)),
                free: None,
            }
        })
        .collect();

    models.sort_by_key(|model| match table.iter().position(|m| m.id == model.id) {
        Some(at) => at as i64,
        None if model.secondary => i64::MAX,
        None => -1,
    });
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    fn captured() -> Vec<Model> {
        let reply: Value =
            serde_json::from_str(include_str!("fixtures/initialize_models.json")).unwrap();
        read(&reply)
    }

    /// v2.1.310 lists 13 rows; `default` is the CLI's own pick and dropped.
    /// The table's rows keep its order and tier, so the shortlist a fresh
    /// install seeds is still Fable and Opus.
    #[test]
    fn reads_the_captured_list_in_the_tables_order() {
        let models = captured();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();

        assert_eq!(models.len(), 12);
        assert!(!ids.contains(&"default"));
        assert_eq!(&ids[..2], ["fable", "opus"]);
        let top: Vec<&str> = models.iter().filter(|m| !m.secondary).map(|m| m.id.as_str()).collect();
        assert_eq!(top, ["fable", "opus"]);
        assert!(models.iter().all(|m| m.arg == m.id.as_str()));
    }

    /// The ladders and fast mode are per model, which is what the table could
    /// not say: Opus 4.6 has no xhigh, Haiku 4.5 has no ladder at all, and
    /// fast mode is Opus 5.5 and Opus 5 alone. The CLI still flags Opus 4.8,
    /// whose fast mode is retired.
    #[test]
    fn ladders_and_fast_mode_follow_each_row() {
        let models = captured();
        let row = |id: &str| models.iter().find(|m| m.id.as_str() == id).unwrap();

        assert_eq!(row("claude-opus-4-6").efforts, vec![Effort::Low, Effort::Medium, Effort::High, Effort::Max]);
        assert!(row("claude-haiku-4-5-20251001").efforts.is_empty());
        assert_eq!(row("claude-haiku-4-5-20251001").default_effort, None);
        assert_eq!(row("opus").default_effort, Some(Effort::High));

        let fast: Vec<&str> = models.iter().filter(|m| m.supports_fast).map(|m| m.id.as_str()).collect();
        assert_eq!(fast, ["opus", "claude-opus-5"]);
        assert!(!claude_models().iter().any(|m| m.supports_fast && fast_retired(m.id.as_str())));
        assert_eq!(row("opus").label, "Opus 5.5");
    }

    /// v2.1.332 under a `setup-token` token in a fresh home names the aliases
    /// by family alone and keeps the version in `description`. The picker
    /// still says which generation it runs.
    #[test]
    fn a_token_logins_bare_names_keep_their_version() {
        let reply: Value =
            serde_json::from_str(include_str!("fixtures/initialize_models_token.json")).unwrap();
        let labels: Vec<(String, String)> =
            read(&reply).into_iter().map(|m| (m.id.to_string(), m.label)).collect();

        assert_eq!(
            labels,
            [
                ("fable".into(), "Fable 5.2".into()),
                ("opus".into(), "Opus 5.5".into()),
                ("sonnet".into(), "Sonnet 5.5".into()),
                ("haiku".into(), "Haiku 5.5".into()),
            ]
        );
    }

    /// With no description to read, the version comes off `resolvedModel`; a
    /// date stamp is dropped and another family's id is not borrowed.
    #[test]
    fn a_bare_name_reads_its_version_off_the_resolved_id() {
        let reply = serde_json::json!({"models": [
            {"value": "opus", "displayName": "Opus", "resolvedModel": "claude-opus-5-5"},
            {"value": "haiku", "displayName": "Haiku", "resolvedModel": "claude-haiku-4-5-20251001"},
            {"value": "sonnet", "displayName": "Sonnet", "resolvedModel": "claude-opus-5-5"},
            {"value": "claude-opus-4-6", "displayName": "Opus 4.6", "description": "Opus 9 · wrong"},
        ]});
        let labels: Vec<String> = read(&reply).into_iter().map(|m| m.label).collect();

        assert_eq!(labels, ["Opus 5.5", "Sonnet", "Haiku 4.5", "Opus 4.6"]);
    }

    /// An alias resolving to Opus 4.8 loses fast mode the way the pinned id
    /// does; one resolving elsewhere keeps the CLI's word.
    #[test]
    fn fast_mode_follows_the_resolved_model() {
        let reply = serde_json::json!({"models": [
            {"value": "opus", "displayName": "Opus 4.8", "resolvedModel": "claude-opus-4-8", "supportsFastMode": true},
            {"value": "claude-opus-5", "displayName": "Opus 5", "resolvedModel": "claude-opus-5", "supportsFastMode": true},
        ]});
        let fast: Vec<bool> = read(&reply).iter().map(|m| m.supports_fast).collect();

        assert_eq!(fast, [false, true]);
    }

    /// A new bare alias is a new family and leads; a disabled row is dropped;
    /// a row whose shape moved costs that row alone.
    #[test]
    fn unknown_rows_lead_or_sink_and_bad_rows_cost_themselves() {
        let reply = serde_json::json!({"models": [
            {"value": "opus", "displayName": "Opus 5.5", "supportsEffort": true, "supportedEffortLevels": ["high"]},
            {"value": "claude-opus-4-1", "displayName": "Opus 4.1"},
            {"value": "mythos", "displayName": "Mythos 1"},
            {"value": "claude-next", "displayName": "Next", "disabled": true},
            {"value": 7},
        ]});
        let ids: Vec<String> = read(&reply).into_iter().map(|m| m.id.to_string()).collect();

        assert_eq!(ids, ["mythos", "opus", "claude-opus-4-1"]);
    }

    /// Before any probe lands — every restart — a saved pinned id still runs,
    /// on Claude Code alone, and a dated id of another shape still does not.
    #[test]
    fn a_pinned_id_resolves_before_the_list_lands() {
        use crate::harness::Harness;
        use crate::models::{find_model, id_for_arg, runs_on};

        let pinned = ModelId::new("claude-opus-4-6");
        assert!(find(&pinned).is_some_and(|m| m.efforts.is_empty() && m.arg == "claude-opus-4-6"));
        assert!(runs_on(&pinned, Harness::ClaudeCode));
        assert!(!runs_on(&pinned, Harness::Codex));
        assert_eq!(id_for_arg("claude-opus-4-6", Harness::ClaudeCode), Some(pinned.clone()));
        assert_eq!(id_for_arg("claude-opus-4-6", Harness::Codex), None);
        assert!(find_model(&ModelId::new("opus-4-1-20250805")).is_none());
    }

    /// A pi plugin provider can be named `claude-…`, and its models are pi's.
    #[test]
    fn a_pi_plugin_provider_named_claude_is_not_claude_codes() {
        use crate::harness::Harness;
        use crate::models::{id_for_arg, runs_on};

        let bridged = ModelId::new("claude-bridge/claude-opus-5-5");
        assert!(find(&bridged).is_none());
        assert!(runs_on(&bridged, Harness::Pi));
        assert!(!runs_on(&bridged, Harness::ClaudeCode));
        assert_eq!(id_for_arg("claude-bridge/claude-opus-5-5", Harness::Pi), Some(bridged));
    }

    /// Hits the real CLI: `cargo test -- --ignored asks_the_real_cli_for_its_models`.
    #[tokio::test]
    #[ignore]
    async fn asks_the_real_cli_for_its_models() {
        let models = probe().await.unwrap();

        assert!(models.iter().any(|m| m.id.as_str() == "opus" && !m.secondary));
        assert!(models.iter().any(|m| m.id.as_str().starts_with("claude-") && m.secondary));
    }
}
