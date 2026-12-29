//! What an ACP agent offers a session: its models, thinking levels and modes,
//! read off `session/new`'s answer and every update to it.
//!
//! Two spellings exist on the wire. `configOptions` is current ACP: each a
//! select with a `category` (`model`, `thought_level`, `mode`), moved with
//! `session/set_config_option`. The older `models` and `modes` blocks move with
//! `session/set_model` and `session/set_mode`. An agent may send both, as omp
//! does; the config option wins.
//!
//! The picker needs a list before any session exists, so the first read probes
//! a throwaway session, and every live session's answer replaces it.

use crate::events::ApprovalPolicy;
use crate::models::{Effort, Model, ModelId};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub value: String,
    pub name: String,
}

/// How one setting moves.
#[derive(Debug, Clone, PartialEq)]
pub enum Setter {
    /// `session/set_config_option` with this `configId`.
    Config(String),
    /// The older dedicated method.
    Method,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub setter: Setter,
    pub choices: Vec<Choice>,
    pub current: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offered {
    pub model: Option<Setting>,
    pub level: Option<Setting>,
    pub mode: Option<Setting>,
}

/// The newest answer per agent id.
static OFFERED: LazyLock<Mutex<HashMap<String, Offered>>> = LazyLock::new(Default::default);

/// Reads every setting a reply lists. `None` for a block it does not carry,
/// so a partial update leaves the rest alone.
pub fn read(reply: &Value) -> Offered {
    let mut offered = Offered::default();
    if let Some(models) = reply.get("models") {
        offered.model = legacy(models, "availableModels", "modelId", "currentModelId");
    }
    if let Some(modes) = reply.get("modes") {
        offered.mode = legacy(modes, "availableModes", "id", "currentModeId");
    }
    for option in reply.get("configOptions").and_then(Value::as_array).into_iter().flatten() {
        let id = option.get("id").and_then(Value::as_str).unwrap_or_default();
        let category = option.get("category").and_then(Value::as_str).unwrap_or(id);
        let slot = match category {
            "model" => &mut offered.model,
            "thought_level" => &mut offered.level,
            "mode" => &mut offered.mode,
            _ => continue,
        };
        let mut choices = Vec::new();
        flatten(option.get("options"), &mut choices);
        *slot = Some(Setting {
            setter: Setter::Config(id.to_string()),
            choices,
            current: option.get("currentValue").and_then(Value::as_str).map(str::to_string),
        });
    }
    offered
}

/// Select options, with ACP's groups (`{group, name, options}`) opened up.
fn flatten(options: Option<&Value>, into: &mut Vec<Choice>) {
    for option in options.and_then(Value::as_array).into_iter().flatten() {
        if let Some(value) = option.get("value").and_then(Value::as_str) {
            let name = option.get("name").and_then(Value::as_str).unwrap_or(value);
            into.push(Choice {
                value: value.to_string(),
                name: name.to_string(),
            });
        } else if option.get("options").is_some() {
            flatten(option.get("options"), into);
        }
    }
}

fn legacy(block: &Value, list: &str, key: &str, current: &str) -> Option<Setting> {
    let choices: Vec<Choice> = block
        .get(list)?
        .as_array()?
        .iter()
        .filter_map(|m| {
            let value = m.get(key)?.as_str()?;
            let name = m.get("name").and_then(Value::as_str).unwrap_or(value);
            Some(Choice {
                value: value.to_string(),
                name: name.to_string(),
            })
        })
        .collect();
    Some(Setting {
        setter: Setter::Method,
        choices,
        current: block.get(current).and_then(Value::as_str).map(str::to_string),
    })
}

impl Offered {
    /// The same choices with no current value, for a session yet to say its own.
    pub fn choices_only(mut self) -> Offered {
        for setting in [&mut self.model, &mut self.level, &mut self.mode].into_iter().flatten() {
            setting.current = None;
        }
        self
    }
}

/// Lays `update`'s blocks over `into`'s, leaving the blocks it lacks alone.
pub fn merge(into: &mut Offered, update: Offered) {
    if update.model.is_some() {
        into.model = update.model;
    }
    if update.level.is_some() {
        into.level = update.level;
    }
    if update.mode.is_some() {
        into.mode = update.mode;
    }
}

/// Records what a session was just told, over what the agent offered before.
/// The first answer seen also fixes which mode is the agent's own default.
pub fn remember(id: &str, update: Offered) {
    if let Some(current) = update.mode.as_ref().and_then(|m| m.current.clone()) {
        DEFAULT_MODE.lock().unwrap().entry(id.to_string()).or_insert(current);
    }
    merge(OFFERED.lock().unwrap().entry(id.to_string()).or_default(), update);
}

/// The mode a fresh session opened on, the agent's own default, which is
/// what Ask runs in where no mode is named for it.
static DEFAULT_MODE: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

pub fn known(id: &str) -> Option<Offered> {
    OFFERED.lock().unwrap().get(id).cloned()
}

pub fn forget(id: &str) {
    OFFERED.lock().unwrap().remove(id);
}

/// What the agent offers, probing a throwaway session where nothing is known.
pub async fn offered(id: &str) -> Option<Offered> {
    if let Some(known) = known(id) {
        return Some(known);
    }
    match super::driver::probe(id).await {
        Ok(offered) => {
            remember(id, offered);
            known(id)
        }
        Err(err) => {
            eprintln!("[acp agent {id} probe] {err:#}");
            None
        }
    }
}

/// The picker's rows: one per model the agent lists, its levels the ladder.
pub fn models(offered: &Offered) -> Vec<Model> {
    let efforts = levels(offered);
    let default_effort = offered
        .level
        .as_ref()
        .and_then(|l| l.current.as_deref())
        .and_then(Effort::from_arg)
        .filter(|e| efforts.contains(e));
    let Some(model) = &offered.model else { return Vec::new() };
    model
        .choices
        .iter()
        .map(|choice| Model {
            id: ModelId::new(&choice.value),
            label: label_of(&choice.name),
            efforts: efforts.clone(),
            default_effort,
            arg: choice.value.clone(),
            // `gateway/vendor/model` ids group under their vendor, the part a
            // reader picks between.
            provider: provider_of(&choice.value),
            accepts_images: true,
            secondary: false,
            supports_fast: false,
            free: None,
        })
        .collect()
}

/// The row `id` names on agent `agent`, or one taken as written: the agent is
/// the judge of what it runs, and a model it added since the probe still spawns.
pub async fn find(agent: &str, id: &ModelId) -> Option<Model> {
    if id.is_unset() {
        return None;
    }
    let listed = match offered(agent).await {
        Some(o) => models(&o).into_iter().find(|m| &m.id == id),
        None => None,
    };
    Some(listed.unwrap_or_else(|| Model {
        id: id.clone(),
        label: id.as_str().to_string(),
        efforts: Vec::new(),
        default_effort: None,
        arg: id.as_str().to_string(),
        provider: provider_of(id.as_str()),
        accepts_images: true,
        secondary: false,
        supports_fast: false,
        free: None,
    }))
}

/// pi-acp names a model `provider/Name`; the provider is already its group.
fn label_of(name: &str) -> String {
    match name.rsplit_once('/') {
        Some((_, last)) if !last.trim().is_empty() => last.trim().to_string(),
        _ => name.to_string(),
    }
}

fn provider_of(value: &str) -> String {
    let parts: Vec<&str> = value.split('/').collect();
    match parts.len() {
        0 | 1 => String::new(),
        2 => parts[0].to_string(),
        n => parts[n - 2].to_string(),
    }
}

/// Dray's effort rungs the agent's level option offers, in Dray's order.
pub fn levels(offered: &Offered) -> Vec<Effort> {
    let Some(level) = &offered.level else { return Vec::new() };
    const LADDER: [Effort; 6] = [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max, Effort::Ultra];
    LADDER
        .into_iter()
        .filter(|rung| level.choices.iter().any(|c| c.value == rung.as_arg()))
        .collect()
}

/// The stances this agent can honour. Ask and Bypass always: Ask is the
/// agent's own default, Bypass is Dray answering every ask itself. Plan and
/// Auto only where the agent names a mode for them.
pub fn stances(offered: &Offered) -> Vec<ApprovalPolicy> {
    let mut out = vec![ApprovalPolicy::Manual];
    for stance in [ApprovalPolicy::Auto, ApprovalPolicy::Plan] {
        if named_mode(offered, stance).is_some() {
            out.push(stance);
        }
    }
    out.push(ApprovalPolicy::BypassPermissions);
    out
}

/// The agent's mode for a stance, by the words agents use for each.
fn named_mode(offered: &Offered, stance: ApprovalPolicy) -> Option<String> {
    let mode = offered.mode.as_ref()?;
    let words: &[&str] = match stance {
        ApprovalPolicy::Plan => &["plan"],
        ApprovalPolicy::Auto | ApprovalPolicy::DontAsk => &["auto", "accept"],
        ApprovalPolicy::BypassPermissions => &["bypass", "yolo", "full-access", "full_access", "dangerous"],
        ApprovalPolicy::Manual => &["default", "ask", "manual", "normal"],
    };
    let hit = |c: &Choice| {
        let id = c.value.to_ascii_lowercase();
        let name = c.name.to_ascii_lowercase();
        words.iter().any(|w| id.contains(w) || name.contains(w))
    };
    let found = mode.choices.iter().find(|c| hit(c));
    // "Auto" must not land on a plan mode named "auto plan".
    let found = match stance {
        ApprovalPolicy::Plan => found,
        _ => found.filter(|c| !c.value.to_ascii_lowercase().contains("plan")),
    };
    found.map(|c| c.value.clone())
}

/// The mode to set for a stance, where one should be set at all.
pub fn mode_for(id: &str, offered: &Offered, stance: ApprovalPolicy) -> Option<String> {
    let mode = offered.mode.as_ref()?;
    let default = || {
        DEFAULT_MODE
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .or_else(|| named_mode(offered, ApprovalPolicy::Manual))
            .or_else(|| mode.choices.first().map(|c| c.value.clone()))
    };
    match stance {
        ApprovalPolicy::Manual => default(),
        ApprovalPolicy::Plan | ApprovalPolicy::Auto | ApprovalPolicy::DontAsk => {
            named_mode(offered, stance).or_else(default)
        }
        ApprovalPolicy::BypassPermissions => named_mode(offered, stance)
            .or_else(|| named_mode(offered, ApprovalPolicy::Auto))
            .or_else(default),
    }
}

/// Whether the agent's reported mode is not the one `stance` maps to. An agent
/// reporting no current mode never counts, or every send would set it again.
pub fn drifted(id: &str, offered: &Offered, stance: ApprovalPolicy) -> bool {
    let current = offered.mode.as_ref().and_then(|mode| mode.current.as_deref());
    match (current, mode_for(id, offered, stance)) {
        (Some(current), Some(wanted)) => current != wanted,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn omp() -> Offered {
        let reply: Value = serde_json::from_str(include_str!("fixtures/omp_session_new.json")).unwrap();
        read(&reply)
    }

    #[test]
    fn omps_session_reads_as_models_levels_and_modes() {
        let offered = omp();
        let model = offered.model.as_ref().unwrap();
        assert_eq!(model.setter, Setter::Config("model".into()));
        assert_eq!(model.current.as_deref(), Some("vercel-ai-gateway/anthropic/claude-opus-5"));
        assert_eq!(model.choices.len(), 5);
        assert_eq!(offered.level.as_ref().unwrap().setter, Setter::Config("thinking".into()));
        assert_eq!(
            levels(&offered),
            [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max]
        );
        let rows = models(&offered);
        let lite = rows.iter().find(|m| m.arg.ends_with("gemini-2.5-flash-lite")).unwrap();
        assert_eq!(lite.provider, "google");
        assert_eq!(lite.default_effort, Some(Effort::High));
    }

    #[test]
    fn omps_modes_give_ask_plan_and_bypass() {
        let offered = omp();
        assert_eq!(
            stances(&offered),
            [ApprovalPolicy::Manual, ApprovalPolicy::Plan, ApprovalPolicy::BypassPermissions]
        );
        assert_eq!(mode_for("omp-test", &offered, ApprovalPolicy::Plan).as_deref(), Some("plan"));
        assert_eq!(mode_for("omp-test", &offered, ApprovalPolicy::Manual).as_deref(), Some("default"));
        assert_eq!(
            mode_for("omp-test", &offered, ApprovalPolicy::BypassPermissions).as_deref(),
            Some("default")
        );
    }

    #[test]
    fn a_mode_the_agent_left_reads_as_drifted() {
        let mut offered = omp();
        offered.mode.as_mut().unwrap().current = Some("plan".into());
        assert!(!drifted("omp-test", &offered, ApprovalPolicy::Plan));
        offered.mode.as_mut().unwrap().current = Some("default".into());
        assert!(drifted("omp-test", &offered, ApprovalPolicy::Plan));
        offered.mode.as_mut().unwrap().current = None;
        assert!(!drifted("omp-test", &offered, ApprovalPolicy::Plan));
    }

    #[test]
    fn the_older_blocks_still_read() {
        let reply = serde_json::json!({
            "models": {"availableModels": [{"modelId": "a", "name": "A"}], "currentModelId": "a"},
            "modes": {"availableModes": [{"id": "ask", "name": "Ask"}, {"id": "acceptEdits", "name": "Accept edits"}], "currentModeId": "ask"}
        });
        let offered = read(&reply);
        assert_eq!(offered.model.as_ref().unwrap().setter, Setter::Method);
        assert!(stances(&offered).contains(&ApprovalPolicy::Auto));
        assert_eq!(mode_for("legacy-test", &offered, ApprovalPolicy::Auto).as_deref(), Some("acceptEdits"));
    }

    #[test]
    fn a_provider_prefixed_name_drops_its_provider() {
        assert_eq!(label_of("vercel-ai-gateway/Gemini 2.5 Flash Lite"), "Gemini 2.5 Flash Lite");
        assert_eq!(label_of("Gemini 2.5 Flash Lite"), "Gemini 2.5 Flash Lite");
    }
}
