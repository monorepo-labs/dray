//! What the composer's controls hold: agent, model, effort, stance and fast.
//!
//! A pick made on the new-task composer is the reader's own default. One made
//! inside a task is that task's, held until a send carries it out.
//!
//! The narrowing rules at the bottom belong beside the pickers that draw them;
//! they are here because a send must carry only what its agent can honour.

use std::collections::HashMap;

use dray_core::events::ApprovalPolicy;
use dray_core::harness::Harness;
use dray_core::models::{Effort, Model, ModelId, default_model_for};
use dray_core::store::{SessionIndexItem, SessionStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Store;
use crate::effect::Effect;
use crate::servers::{LOCAL, ServerId, server_of};

pub const PREFS_KEY: &str = "ade.composerPrefs";
/// fx's list per provider, so going back to one shows its models at once.
pub const FX_MODELS_KEY: &str = "ade.fxModels";
/// The last model picked per fx provider.
pub const FX_PICK_KEY: &str = "ade.fxModelPick";

const DEFAULT_EFFORT: Effort = Effort::High;

type Efforts = HashMap<String, Effort>;

/// The reader's own defaults.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComposerPrefs {
    pub harness: Harness,
    pub model_by_harness: HashMap<String, ModelId>,
    pub effort_by_model: Efforts,
    pub permission_mode: ApprovalPolicy,
    pub use_worktree: bool,
    pub fast: bool,
}

impl Default for ComposerPrefs {
    fn default() -> Self {
        ComposerPrefs {
            harness: Harness::ClaudeCode,
            model_by_harness: HashMap::new(),
            effort_by_model: HashMap::new(),
            permission_mode: ApprovalPolicy::Auto,
            use_worktree: false,
            fast: false,
        }
    }
}

/// What a session, a draft or a bot's first chat runs on.
#[derive(Clone, Debug)]
pub struct Pick {
    pub harness: Harness,
    pub model: ModelId,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
}

impl Pick {
    fn of(item: &SessionIndexItem) -> Pick {
        Pick {
            harness: item.harness,
            model: item.model.clone(),
            effort: item.effort,
            permission_mode: item.permission_mode,
            fast: item.fast,
        }
    }
}

/// The controls as they stand. Read `effort` and `fast` through the store,
/// which narrows them to what the model takes.
#[derive(Clone, Debug)]
pub struct Controls {
    pub harness: Harness,
    pub model: ModelId,
    pub permission_mode: ApprovalPolicy,
    /// New tasks start in a worktree. Sticky.
    pub use_worktree: bool,
    efforts: Efforts,
    fast: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Controls {
            harness: Harness::ClaudeCode,
            model: default_model(Harness::ClaudeCode),
            permission_mode: ApprovalPolicy::Auto,
            use_worktree: false,
            efforts: HashMap::new(),
            fast: false,
        }
    }
}

/// A pick made on a task and not sent yet.
#[derive(Clone, Debug, Default)]
pub(crate) struct Unsent {
    harness: Option<Harness>,
    model: Option<(ModelId, Option<Effort>)>,
    efforts: Option<Efforts>,
    permission_mode: Option<ApprovalPolicy>,
    fast: Option<bool>,
    /// Moves with every edit, so a send only retires the pick it carried.
    edits: u64,
}

#[derive(Default)]
pub(crate) struct Picks {
    prefs: ComposerPrefs,
    pub(crate) unsent: HashMap<String, Unsent>,
    edits: u64,
    /// Per session, how often another client moved its model.
    pub(crate) moves: HashMap<String, u64>,
    models: HashMap<(ServerId, Harness), Vec<Model>>,
    asked: Option<(ServerId, Harness)>,
    reads: u64,
    loading: bool,
    fx_models: HashMap<String, Vec<Model>>,
    fx_picks: HashMap<String, ModelId>,
    /// The model a bot with no chat yet opened on, which its agent may not list.
    bot_model: Option<(Harness, ModelId)>,
}

impl Store {
    /// Takes the values kept between launches, by key.
    pub fn restore_picks(&mut self, kept: impl Fn(&str) -> Option<Value>) {
        fn read<T: serde::de::DeserializeOwned + Default>(value: Option<Value>) -> T {
            value.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
        }
        self.picks.prefs = read(kept(PREFS_KEY));
        self.picks.fx_models = read(kept(FX_MODELS_KEY));
        self.picks.fx_picks = read(kept(FX_PICK_KEY));
        self.default_controls();
    }

    /// The server the composer talks to: the open task's, or the picked project's.
    pub(crate) fn active_server(&self) -> ServerId {
        let open = self.selected.as_deref().and_then(|id| self.session(id));
        let path = open.map(|i| i.cwd.as_str()).or(self.project.as_deref());
        path.map_or(LOCAL, server_of).into()
    }

    /// The models the picker offers now.
    pub fn models(&self) -> &[Model] {
        let (server, harness) = (self.active_server(), self.controls.harness);
        let local_fx = harness == Harness::Fx && server == LOCAL;
        let active = self.picks.models.get(&(server, harness)).map_or(&[][..], Vec::as_slice);
        // A task keeps the provider it was started on, whichever is current.
        let own = local_fx.then(|| self.fx_provider(&self.controls.model)).flatten();
        match own {
            Some(own) if active.first().is_none_or(|m| m.provider != own) => {
                self.picks.fx_models.get(own).map_or(active, Vec::as_slice)
            }
            _ => active,
        }
    }

    pub fn loading_models(&self) -> bool {
        self.picks.loading
    }

    /// What is sent for the model: the reader's pick, else the model's own
    /// default, and `None` for one that takes no effort.
    pub fn effort(&self) -> Option<Effort> {
        let picked = self.controls.efforts.get(self.controls.model.as_str()).copied();
        match self.models().iter().find(|m| m.id == self.controls.model) {
            Some(model) => usable_effort(model, picked),
            None => picked,
        }
    }

    /// The fast pick, off where this agent or model has no fast mode.
    pub fn fast(&self) -> bool {
        self.controls.fast && fast_for(self.controls.harness, self.models(), &self.controls.model)
    }

    /// Picks another agent, on the model last used with it.
    pub fn set_harness(&mut self, harness: Harness) {
        // Not repaired against the list held, which is the last answer and not
        // the current one: the read that follows does that.
        let model = self.remembered_model(harness);
        self.controls.harness = harness;
        self.controls.model = model.clone();
        match self.selected.clone() {
            Some(id) => self.unsent(&id, |p| {
                p.harness = Some(harness);
                p.model = Some((model, None));
            }),
            None => self.remember(|p| p.harness = harness),
        }
        self.sync_models();
    }

    /// Picks a model. No effort leaves the one last used with it alone.
    pub fn set_model(&mut self, model: ModelId, effort: Option<Effort>) {
        let harness = self.controls.harness;
        // Where effort can't move mid-turn, the running level stays: the new
        // model's own would reach the picker and not the prompt behind this turn.
        let busy = self.selected.as_deref().map(|id| self.status_of(id)) == Some(SessionStatus::InProgress);
        let locked = busy && locked_mid_turn(harness, Control::Effort);
        let level = effort.or_else(|| self.effort().filter(|_| locked));
        let provider = self.models().first().map(|m| m.provider.clone());
        self.controls.model = model.clone();
        if let Some(level) = level {
            self.controls.efforts.insert(model.to_string(), level);
        }
        if harness == Harness::Fx
            && !model.is_unset()
            && let Some(provider) = provider.filter(|p| !p.is_empty())
        {
            self.picks.fx_picks.insert(provider, model.clone());
            let picks = json!(self.picks.fx_picks);
            self.ask(Effect::Remember(FX_PICK_KEY, picks));
        }
        let Some(id) = self.selected.clone() else {
            return self.remember(|p| {
                p.model_by_harness.insert(harness.wire_name(), model.clone());
                if let Some(effort) = effort {
                    p.effort_by_model.insert(model.to_string(), effort);
                }
            });
        };
        let efforts = self.controls.efforts.clone();
        self.unsent(&id, |p| {
            p.model = Some((model, level));
            p.efforts = Some(efforts);
        });
    }

    pub fn set_permission_mode(&mut self, mode: ApprovalPolicy) {
        self.controls.permission_mode = mode;
        match self.selected.clone() {
            Some(id) => self.unsent(&id, |p| p.permission_mode = Some(mode)),
            None => self.remember(|p| p.permission_mode = mode),
        }
    }

    pub fn set_fast(&mut self, fast: bool) {
        self.controls.fast = fast;
        match self.selected.clone() {
            Some(id) => self.unsent(&id, |p| p.fast = Some(fast)),
            None => self.remember(|p| p.fast = fast),
        }
    }

    /// Whether new tasks start in a worktree: someone who works in them works
    /// in them, so it stays picked.
    pub fn set_use_worktree(&mut self, on: bool) {
        self.controls.use_worktree = on;
        self.remember(|p| p.use_worktree = on);
    }

    /// Whether a control has to wait for the open task's turn to end.
    pub fn locked(&self, control: Control) -> bool {
        self.selected.as_deref().map(|id| self.status_of(id)) == Some(SessionStatus::InProgress)
            && locked_mid_turn(self.controls.harness, control)
    }

    fn unsent(&mut self, id: &str, change: impl FnOnce(&mut Unsent)) {
        self.picks.edits += 1;
        let pick = self.picks.unsent.entry(id.into()).or_default();
        pick.edits = self.picks.edits;
        change(pick);
    }

    /// The edit a send is about to carry, for [`Store::sent_pick`].
    pub(crate) fn unsent_edit(&self, id: &str) -> Option<u64> {
        self.picks.unsent.get(id).map(|p| p.edits)
    }

    /// A send carried its pick, so the index holds it now. Only the levels per
    /// model outlive it, since the index keeps one. A later edit stays.
    pub(crate) fn sent_pick(&mut self, id: &str, edit: Option<u64>) {
        if self.unsent_edit(id) != edit {
            return;
        }
        let efforts = self.picks.unsent.remove(id).and_then(|p| p.efforts);
        if efforts.is_some() {
            self.unsent(id, |p| p.efforts = efforts);
        }
    }

    fn remember(&mut self, change: impl FnOnce(&mut ComposerPrefs)) {
        change(&mut self.picks.prefs);
        let prefs = json!(self.picks.prefs);
        self.ask(Effect::Remember(PREFS_KEY, prefs));
    }

    fn remembered_model(&self, harness: Harness) -> ModelId {
        let kept = self.picks.prefs.model_by_harness.get(&harness.wire_name());
        kept.cloned().unwrap_or_else(|| default_model(harness))
    }

    /// The new-task composer's controls: the reader's own defaults, whatever
    /// session was looked at last.
    pub(crate) fn default_controls(&mut self) {
        self.picks.bot_model = None;
        self.project = self
            .project
            .take()
            .filter(|p| self.keeps_project(p))
            .or_else(|| self.last_project());
        let prefs = self.picks.prefs.clone();
        let remembered = self.remembered_model(prefs.harness);
        let server = self.active_server();
        // Repaired against that agent's own list alone. One not read yet leaves
        // the pick for the read to repair.
        let own = self
            .picks
            .models
            .get(&(server, prefs.harness))
            .map_or(&[][..], Vec::as_slice);
        let model = match prefs.harness {
            Harness::Fx => usable_fx_model(own, remembered, &self.picks.fx_picks),
            harness => usable_model(own, remembered, harness),
        };
        self.controls = Controls {
            harness: prefs.harness,
            model,
            permission_mode: prefs.permission_mode,
            use_worktree: prefs.use_worktree,
            efforts: prefs.effort_by_model,
            fast: prefs.fast,
        };
        self.sync_models();
    }

    pub(crate) fn last_project(&self) -> Option<String> {
        let last = self
            .projects
            .iter()
            .max_by(|a, b| a.last_selected.cmp(&b.last_selected))?;
        Some(last.path.clone())
    }

    /// A bot's folder aims the composer at that bot alone.
    fn keeps_project(&self, path: &str) -> bool {
        crate::place::is_stand_in(path) || self.projects.iter().any(|p| p.path == path)
    }

    /// An open task's controls: what it runs on, under what is picked and unsent.
    pub(crate) fn restore_controls(&mut self, item: &SessionIndexItem) {
        let mut pick = Pick::of(item);
        let unsent = self.picks.unsent.get(&item.session_id).cloned().unwrap_or_default();
        pick.harness = unsent.harness.unwrap_or(pick.harness);
        if let Some((model, effort)) = unsent.model {
            (pick.model, pick.effort) = (model, effort);
        }
        pick.permission_mode = unsent.permission_mode.unwrap_or(pick.permission_mode);
        pick.fast = unsent.fast.unwrap_or(pick.fast);
        self.restore_pick(pick, unsent.efforts);
    }

    /// The index stores one level, so it seeds that model's alone and the rest
    /// are the reader's defaults.
    fn restore_pick(&mut self, pick: Pick, efforts: Option<Efforts>) {
        let model = match pick.model.is_unset() {
            true => default_model(pick.harness),
            false => pick.model,
        };
        let mut efforts = efforts.unwrap_or_else(|| self.picks.prefs.effort_by_model.clone());
        if let Some(effort) = pick.effort {
            efforts.insert(model.to_string(), effort);
        }
        self.controls = Controls {
            harness: pick.harness,
            model,
            permission_mode: pick.permission_mode,
            use_worktree: self.controls.use_worktree,
            efforts,
            fast: pick.fast,
        };
        self.sync_models();
    }

    /// A new task on a saved draft's picks. Opening one leaves the reader's
    /// defaults alone.
    pub fn restore_draft(&mut self, project: &str, pick: Pick, use_worktree: bool) {
        self.project = Some(project.into());
        self.restore_pick(pick, None);
        self.controls.use_worktree = use_worktree;
    }

    /// The empty composer aimed at a bot with no chat yet, on the pick it was
    /// made with. Off fast mode, as the server starts it.
    pub fn new_bot_chat(&mut self, bot: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot).cloned() else {
            return;
        };
        self.project = Some(bot.path);
        if let Some(first) = bot.first_pick {
            let (harness, model) = (first.harness, first.model);
            self.picks.bot_model = Some((harness, model.clone()));
            let pick = Pick {
                harness,
                model,
                effort: first.effort,
                permission_mode: self.picks.prefs.permission_mode,
                fast: false,
            };
            self.restore_pick(pick, None);
        }
    }

    /// Another client moved a task's model. A pick held for it here would carry
    /// the old one back out, so it goes.
    pub(crate) fn follow_model(&mut self, item: &SessionIndexItem) {
        let id = &item.session_id;
        *self.picks.moves.entry(id.clone()).or_default() += 1;
        if let Some(pick) = self.picks.unsent.get_mut(id) {
            (pick.harness, pick.model, pick.efforts) = (None, None, None);
        }
        if self.selected.as_deref() == Some(id) {
            self.restore_controls(item);
        }
    }

    /// The same for a bot's stance.
    pub(crate) fn follow_permission(&mut self, item: &SessionIndexItem) {
        if let Some(pick) = self.picks.unsent.get_mut(&item.session_id) {
            pick.permission_mode = None;
        }
        if self.selected.as_deref() == Some(&item.session_id) {
            self.controls.permission_mode = item.permission_mode;
        }
    }

    /// Reads the agent's models where the agent or its machine changed.
    pub(crate) fn sync_models(&mut self) {
        let wants = (self.active_server(), self.controls.harness);
        if self.picks.asked.as_ref() != Some(&wants) {
            self.load_models();
        }
    }

    /// Reads the current agent's models again.
    pub fn load_models(&mut self) {
        let (server, harness) = (self.active_server(), self.controls.harness);
        self.picks.asked = Some((server.clone(), harness));
        self.picks.reads += 1;
        self.picks.loading = true;
        let read = self.picks.reads;
        let args = json!({ "harness": harness.wire_name() });
        self.call_server(server.clone(), "list_models", args, move |store, reply| {
            // pi's read starts a child, so an older answer can land on the next agent.
            if store.picks.reads != read {
                return;
            }
            store.picks.loading = false;
            match reply.and_then(|r| serde_json::from_value(r).map_err(|e| e.to_string())) {
                Ok(list) => store.land_models(server, harness, list),
                Err(e) => {
                    log::warn!("could not read {}'s models: {e}", harness.wire_name());
                    // A list the link lost is asked for when it is back.
                    store.picks.asked = None;
                }
            }
        });
    }

    fn land_models(&mut self, server: ServerId, harness: Harness, list: Vec<Model>) {
        let local_fx = harness == Harness::Fx && server == LOCAL;
        if let Some(provider) = list
            .first()
            .map(|m| m.provider.clone())
            .filter(|p| local_fx && !p.is_empty())
        {
            self.picks.fx_models.insert(provider, list.clone());
            let kept = json!(self.picks.fx_models);
            self.ask(Effect::Remember(FX_MODELS_KEY, kept));
        }
        let current = self.controls.model.clone();
        // A model started on that the list lacks is still what the task runs.
        let open = self.selected.as_deref().and_then(|id| self.session(id));
        let started = match open {
            Some(item) => Some((item.harness, item.model.clone())),
            None => self.picks.bot_model.clone(),
        };
        let runs = started.is_some_and(|(on, model)| on == harness && !model.is_unset() && model == current);
        self.controls.model = if local_fx {
            match self.fx_provider(&current) {
                Some(_) => current,
                None => usable_fx_model(&list, current, &self.picks.fx_picks),
            }
        } else if runs {
            current
        } else {
            usable_model(&list, current, harness)
        };
        self.picks.models.insert((server, harness), list);
    }

    /// Drops what the agents cached and reads again: a provider signed in to
    /// since launch is the one somebody would now try to use.
    pub fn refresh_models(&mut self) {
        let server = self.active_server();
        self.call_server(server, "refresh_models", json!({}), |store, _| store.load_models());
    }

    /// Shows an fx provider's models as last seen, before its fresh read lands.
    pub fn seed_fx_models(&mut self, provider: &str) {
        if self.active_server() != LOCAL {
            return;
        }
        let cached = self.picks.fx_models.get(provider).filter(|l| !l.is_empty()).cloned();
        self.controls.model = match &cached {
            Some(list) => usable_fx_model(list, self.controls.model.clone(), &self.picks.fx_picks),
            None => self.picks.fx_picks.get(provider).cloned().unwrap_or_default(),
        };
        if let Some(list) = cached {
            self.picks.models.insert((LOCAL.into(), Harness::Fx), list);
        }
    }

    fn fx_provider(&self, model: &ModelId) -> Option<&str> {
        if model.is_unset() {
            return None;
        }
        let mut lists = self.picks.fx_models.iter();
        lists
            .find(|(_, list)| list.iter().any(|m| m.id == *model))
            .map(|(p, _)| p.as_str())
    }
}

/// A control some agents take mid-turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Model,
    Effort,
    Stance,
    Fast,
}

fn locked_mid_turn(harness: Harness, control: Control) -> bool {
    use Control::*;
    let live: &[Control] = match harness {
        Harness::ClaudeCode => &[Model, Stance, Fast],
        Harness::Grok => &[Model, Effort, Fast],
        Harness::Pi | Harness::Omp | Harness::OpenCode | Harness::Antigravity => &[Model, Effort],
        Harness::Fx => &[Model, Effort, Stance, Fast],
        _ => &[],
    };
    !live.contains(&control)
}

fn default_model(harness: Harness) -> ModelId {
    default_model_for(harness).unwrap_or_default()
}

/// A model the list has: the pick, else the agent's default. An agent that
/// names none picks for itself, so nothing is chosen for it.
fn usable_model(list: &[Model], picked: ModelId, harness: Harness) -> ModelId {
    let has = |id: &ModelId| list.iter().any(|m| m.id == *id);
    let fallback = default_model(harness);
    if list.is_empty() || has(&picked) {
        picked
    } else if fallback.is_unset() || has(&fallback) {
        fallback
    } else {
        list[0].id.clone()
    }
}

fn usable_fx_model(list: &[Model], picked: ModelId, picks: &HashMap<String, ModelId>) -> ModelId {
    let has = |id: &ModelId| list.iter().any(|m| m.id == *id);
    if list.is_empty() || has(&picked) {
        return picked;
    }
    picks
        .get(&list[0].provider)
        .filter(|id| has(id))
        .cloned()
        .unwrap_or_default()
}

fn usable_effort(model: &Model, picked: Option<Effort>) -> Option<Effort> {
    let wanted = [picked, model.default_effort, Some(DEFAULT_EFFORT)];
    let mut wanted = wanted.into_iter().flatten();
    wanted
        .find(|e| model.efforts.contains(e))
        .or(model.efforts.last().copied())
}

fn fast_for(harness: Harness, list: &[Model], model: &ModelId) -> bool {
    use Harness::*;
    let offers = matches!(harness, ClaudeCode | Codex | Fx | Grok);
    let model = list.iter().find(|m| m.id == *model);
    offers && model.map_or(harness == Fx, |m| m.supports_fast)
}

/// The stance a task really runs on, given the one picked: what its agent can't
/// honour falls to what the agent does instead, never to a wish on record.
pub(crate) fn stance_for(harness: Harness, mode: ApprovalPolicy, starts: bool) -> ApprovalPolicy {
    use ApprovalPolicy::*;
    match (harness, mode) {
        // A task moved here from a read-only one must not come out able to write.
        (Harness::Pi, Plan) if !starts => Plan,
        (Harness::Pi, _) => BypassPermissions,
        (Harness::Codex | Harness::Fx | Harness::Grok, Plan) => Manual,
        (Harness::Codex | Harness::Fx | Harness::OpenCode | Harness::Antigravity, DontAsk) => Auto,
        (Harness::Omp | Harness::Grok, DontAsk) => BypassPermissions,
        (Harness::Acp(_), Plan | Auto | DontAsk) => Manual,
        _ => mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::session_json;
    use crate::seen::Looking;

    fn models(of: &[(&str, &[&str], bool)]) -> Vec<Model> {
        let model = |(id, efforts, fast): &(&str, &[&str], bool)| {
            json!({
                "id": id, "label": id, "arg": id, "efforts": efforts, "defaultEffort": null,
                "supportsFast": fast, "provider": "", "description": "",
            })
        };
        let list = of.iter().map(model).collect();
        serde_json::from_value(Value::Array(list)).expect("models")
    }

    fn store() -> Store {
        let mut store = Store::default();
        let at = "2026-01-01T00:00:00Z";
        let more = json!({ "model": "haiku", "effort": "low", "permissionMode": "plan" });
        store.land_sessions(json!([session_json("s", "One", at, more)]));
        let list = models(&[
            ("opus", &["low", "high"], true),
            ("haiku", &["low", "medium", "high"], false),
        ]);
        store.land_models(LOCAL.into(), Harness::ClaudeCode, list);
        store
    }

    fn at(session: Option<&str>) -> Looking {
        Looking {
            session: session.map(str::to_string),
            away: false,
        }
    }

    #[test]
    fn a_pick_inside_a_task_leaves_the_next_tasks_defaults_alone() {
        let mut store = store();
        store.look(at(Some("s")), 1);
        assert_eq!(store.controls.model.as_str(), "haiku");
        assert_eq!(store.effort(), Some(Effort::Low));
        assert_eq!(store.controls.permission_mode, ApprovalPolicy::Plan);
        store.set_model(ModelId::new("opus"), Some(Effort::Low));
        store.set_permission_mode(ApprovalPolicy::Manual);
        store.look(at(None), 2);
        assert_eq!(store.controls.model.as_str(), "opus", "the default");
        assert_eq!(store.effort(), Some(Effort::High));
        assert_eq!(store.controls.permission_mode, ApprovalPolicy::Auto);
        store.look(at(Some("s")), 3);
        assert_eq!(store.controls.model.as_str(), "opus", "the unsent pick is still held");
        assert_eq!(store.effort(), Some(Effort::Low));
    }

    #[test]
    fn a_model_moved_elsewhere_takes_an_unsent_picks_place() {
        let mut store = store();
        store.look(at(Some("s")), 1);
        store.set_model(ModelId::new("opus"), None);
        store.set_fast(true);
        assert!(store.fast());
        let moved = session_json("s", "One", "2026-01-01T00:00:00Z", json!({ "model": "haiku" }));
        store.event("session_model_changed", &moved);
        assert_eq!(store.controls.model.as_str(), "haiku");
        assert!(!store.fast(), "haiku has no fast mode");
        assert!(store.controls.fast, "the pick stands for a model that has one");
    }

    #[test]
    fn a_new_task_starts_on_what_the_new_task_composer_last_picked() {
        let mut store = store();
        store.set_model(ModelId::new("haiku"), Some(Effort::Medium));
        let kept: HashMap<&str, Value> = store
            .take_effects()
            .into_iter()
            .filter_map(|e| match e {
                Effect::Remember(key, value) => Some((key, value)),
                _ => None,
            })
            .collect();
        let mut next = Store::default();
        next.restore_picks(|key| kept.get(key).cloned());
        assert_eq!(next.controls.model.as_str(), "haiku");
        assert_eq!(next.effort(), Some(Effort::Medium));
    }

    #[test]
    fn a_pick_the_list_lacks_falls_to_the_agents_default() {
        let list = models(&[("opus", &[], false), ("haiku", &[], false)]);
        let usable = |picked, harness| usable_model(&list, ModelId::new(picked), harness).to_string();
        assert_eq!(usable("haiku", Harness::ClaudeCode), "haiku");
        assert_eq!(usable("gone", Harness::ClaudeCode), "opus");
        assert_eq!(
            usable("gone", Harness::Codex),
            "opus",
            "the list's first, its default missing too"
        );
        assert_eq!(usable("gone", Harness::Pi), "", "pi picks for itself");
        assert_eq!(
            usable_model(&[], ModelId::new("gone"), Harness::Pi).as_str(),
            "gone",
            "nothing read yet"
        );
    }

    #[test]
    fn a_stance_an_agent_lacks_falls_to_what_it_does() {
        use ApprovalPolicy::*;
        assert_eq!(stance_for(Harness::ClaudeCode, Plan, true), Plan);
        assert_eq!(stance_for(Harness::Codex, Plan, true), Manual);
        assert_eq!(stance_for(Harness::Codex, DontAsk, true), Auto);
        assert_eq!(stance_for(Harness::Pi, Plan, true), BypassPermissions);
        assert_eq!(stance_for(Harness::Pi, Plan, false), Plan);
        assert_eq!(stance_for(Harness::Grok, DontAsk, true), BypassPermissions);
        assert_eq!(stance_for(Harness::Acp("x"), Auto, true), Manual);
    }
}
