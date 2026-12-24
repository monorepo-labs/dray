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
use crate::agents::Added;
use crate::effect::Effect;
use crate::servers::{LOCAL, ServerId, server_of};

pub const PREFS_KEY: &str = "ade.composerPrefs";
/// fx's list per provider, so going back to one shows its models at once.
pub const FX_MODELS_KEY: &str = "ade.fxModels";
/// The last model picked per fx provider.
pub const FX_PICK_KEY: &str = "ade.fxModelPick";

/// The stances a menu offers, top down: the most used one nearest its trigger.
pub const STANCES: [(ApprovalPolicy, &str); 4] = [
    (ApprovalPolicy::BypassPermissions, "Bypass permissions"),
    (ApprovalPolicy::Manual, "Ask every time"),
    (ApprovalPolicy::Plan, "Plan"),
    (ApprovalPolicy::Auto, "Auto"),
];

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
#[derive(Clone, Debug, PartialEq)]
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

/// A pick made on a task and not sent yet, its agent aside: that is in
/// [`Store::picked`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Unsent {
    model: Option<ModelId>,
    effort: Option<Option<Effort>>,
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
    /// What each server says of its added agents. Ids are picked per machine,
    /// and one agent's modes differ by version.
    acp: Vec<(ServerId, HashMap<Harness, Added>)>,
}

impl Store {
    /// Takes the values kept between launches, by key.
    pub fn restore_picks(&mut self, kept: impl Fn(&str) -> Option<Value>) {
        fn read<T: serde::de::DeserializeOwned + Default>(value: Option<Value>) -> T {
            value.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
        }
        self.picks.prefs = prefs_of(kept(PREFS_KEY));
        self.picks.fx_models = read(kept(FX_MODELS_KEY));
        self.picks.fx_picks = read(kept(FX_PICK_KEY));
        self.default_controls();
    }

    /// The server the composer talks to: the open task's, or the picked project's.
    pub fn active_server(&self) -> ServerId {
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

    /// This Mac's name for the picked model, for while its own server has listed none.
    pub fn local_model_name(&self) -> Option<&str> {
        let list = self.picks.models.get(&(LOCAL.into(), self.controls.harness))?;
        let row = list.iter().find(|m| m.id == self.controls.model)?;
        Some(&row.label)
    }

    pub fn loading_models(&self) -> bool {
        self.picks.loading
    }

    /// What is sent for the model: the reader's pick, else the model's own
    /// default, and `None` for one that takes no effort.
    pub fn effort(&self) -> Option<Effort> {
        let picked = self.controls.efforts.get(self.controls.model.as_str()).copied();
        match self.model() {
            Some(model) => usable_effort(model, picked),
            None => picked,
        }
    }

    /// The fast pick, off where this agent or model has no fast mode.
    pub fn fast(&self) -> bool {
        self.controls.fast && offers_fast(self.controls.harness, self.model())
    }

    /// The fast pick as it was asked for, whatever the model has.
    pub fn fast_picked(&self) -> bool {
        self.controls.fast
    }

    /// The picked model's own row, where the list has it.
    pub fn model(&self) -> Option<&Model> {
        self.models().iter().find(|m| m.id == self.controls.model)
    }

    /// Whether the picked model can be handed an image. One nobody listed is
    /// taken to.
    pub fn takes_images(&self) -> bool {
        self.model().is_none_or(|m| m.accepts_images)
    }

    /// The controls as a warm agent or a saved draft takes them: the stance as
    /// picked, the rest narrowed to the model.
    pub fn pick(&self) -> Pick {
        Pick {
            harness: self.controls.harness,
            model: self.controls.model.clone(),
            effort: self.effort(),
            permission_mode: self.controls.permission_mode,
            fast: self.fast(),
        }
    }

    /// Aims the new task at a project, or at a stand-in from [`crate::place`].
    pub fn set_project(&mut self, project: Option<String>) {
        self.project = project;
        self.sync_models();
    }

    /// Picks another agent, on the model last used with it.
    pub fn set_harness(&mut self, harness: Harness) {
        // Not repaired against the list held, which is the last answer and not
        // the current one: the read that follows does that.
        let model = self.remembered_model(harness);
        self.controls.harness = harness;
        self.controls.model = model.clone();
        match self.selected.clone() {
            Some(id) => {
                self.picked.insert(id.clone(), harness);
                // The recorded level belongs to the agent it leaves.
                self.unsent(&id, |p| (p.model, p.effort) = (Some(model), Some(None)));
            }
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
            (p.model, p.effort) = (Some(model), Some(level));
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
        self.picked.remove(id);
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
        // No project at all is a pick too: a space may hold none.
        if self.project.as_deref().is_some_and(|p| !self.keeps_project(p)) {
            self.project = self.last_project();
        }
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
        crate::project::last_selected(&self.projects).map(|p| p.path.clone())
    }

    /// A bot's folder aims the composer at that bot alone.
    fn keeps_project(&self, path: &str) -> bool {
        crate::place::is_stand_in(path) || self.projects.iter().any(|p| p.path == path)
    }

    /// An open task's controls: what it runs on, under what is picked and unsent.
    pub(crate) fn restore_controls(&mut self, item: &SessionIndexItem) {
        let mut pick = Pick::of(item);
        let unsent = self.picks.unsent.get(&item.session_id).cloned().unwrap_or_default();
        pick.harness = self.picked.get(&item.session_id).copied().unwrap_or(pick.harness);
        pick.model = unsent.model.unwrap_or(pick.model);
        pick.effort = unsent.effort.unwrap_or(pick.effort);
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
    pub fn restore_draft(&mut self, project: Option<String>, pick: Pick, use_worktree: bool) {
        self.project = project;
        self.restore_pick(pick, None);
        self.controls.use_worktree = use_worktree;
    }

    /// The empty composer aimed at a bot with no chat yet, on the pick it was
    /// made with. Off fast mode, as the server starts it. Going to the new-task
    /// page after this would aim it back at a project.
    pub fn new_bot_chat(&mut self, bot: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot).cloned() else {
            return;
        };
        self.new_task();
        self.ask(Effect::Select(None));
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
        self.picked.remove(id);
        if let Some(pick) = self.picks.unsent.get_mut(id) {
            (pick.model, pick.effort, pick.efforts) = (None, None, None);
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
        self.controls.model = match runs && !local_fx {
            true => current,
            false => self.listed(&list, current, harness, &server),
        };
        self.picks.models.insert((server, harness), list);
    }

    /// What `picked` comes to on a server whose agent lists `list`.
    fn listed(&self, list: &[Model], picked: ModelId, harness: Harness, server: &str) -> ModelId {
        // fx lists one provider at a time, and another's model stands.
        match harness == Harness::Fx && server == LOCAL {
            true if self.fx_provider(&picked).is_some() => picked,
            true => usable_fx_model(list, picked, &self.picks.fx_picks),
            false => usable_model(list, picked, harness),
        }
    }

    /// `controls` as near as an agent that lists `list` on `server` can run
    /// them. For a start on a server the composer isn't aimed at; the caller's
    /// copy, since the composer may move on while the list is read.
    pub fn pick_on(&self, controls: &Controls, server: &str, list: &[Model]) -> Pick {
        let model = self.listed(list, controls.model.clone(), controls.harness, server);
        let row = list.iter().find(|m| m.id == model);
        let level = controls.efforts.get(model.as_str()).copied();
        Pick {
            harness: controls.harness,
            effort: row.map_or(level, |row| usable_effort(row, level)),
            permission_mode: controls.permission_mode,
            fast: controls.fast && offers_fast(controls.harness, row),
            model,
        }
    }

    /// Takes in what a server's `agent_availability` says of its added agents,
    /// in place of its last word.
    pub fn note_acp_agents(&mut self, server: &str, answer: &Value) {
        let added = |agent: &Value| {
            let harness = serde_json::from_value(agent["harness"].clone()).ok()?;
            let acp = agent["acp"].as_object()?;
            let text = |v: &Value| v.as_str().map(String::from);
            let said = Added {
                label: text(&agent["label"]),
                icon: acp.get("icon").and_then(text),
                stances: acp.get("stances").and_then(|s| serde_json::from_value(s.clone()).ok()),
            };
            Some((harness, said))
        };
        let said = answer.as_array().into_iter().flatten().filter_map(added).collect();
        match self.picks.acp.iter_mut().find(|(id, _)| id == server) {
            Some((_, held)) => *held = said,
            None => self.picks.acp.push((server.into(), said)),
        }
    }

    /// An added agent's name and icon, by whichever server says them first
    /// (`acpInfo`): one added on another machine alone is known here too.
    pub fn added_agent(&self, harness: Harness) -> Option<&Added> {
        self.picks.acp.iter().find_map(|(_, a)| a.get(&harness))
    }

    /// The stance a task really runs on, given the one picked: what its agent
    /// can't honour falls to what the agent does instead, never to a wish on record.
    pub fn stance_for(&self, harness: Harness, mode: ApprovalPolicy, starts: bool, server: &str) -> ApprovalPolicy {
        if !matches!(harness, Harness::Acp(_)) {
            return stance_for(harness, mode, starts);
        }
        // A machine a task was just carried to has said nothing yet, so any will do.
        let said = &self.picks.acp;
        let own = said
            .iter()
            .find(|(id, _)| id == server)
            .and_then(|(_, a)| a.get(&harness)?.stances.as_ref());
        let modes = own.or_else(|| said.iter().find_map(|(_, a)| a.get(&harness)?.stances.as_ref()));
        // Until its modes are known, Dray asks for every card or answers each itself.
        let ungated = mode == ApprovalPolicy::BypassPermissions;
        match modes.map_or(ungated, |m| m.contains(&mode)) {
            true => mode,
            false => ApprovalPolicy::Manual,
        }
    }

    /// The stances `harness` can be told on `server`, as its menu lists them.
    pub fn stances(&self, harness: Harness, server: &str) -> Vec<(ApprovalPolicy, &'static str)> {
        let honours = |mode| self.stance_for(harness, mode, true, server) == mode;
        STANCES.into_iter().filter(|(mode, _)| honours(*mode)).collect()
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

/// The defaults kept, each on its own: one this build can't read costs that
/// one alone.
fn prefs_of(kept: Option<Value>) -> ComposerPrefs {
    let Some(Value::Object(mut kept)) = kept else {
        return ComposerPrefs::default();
    };
    kept.retain(|key, value| serde_json::from_value::<ComposerPrefs>(json!({ key: value })).is_ok());
    serde_json::from_value(Value::Object(kept)).unwrap_or_default()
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

/// Whether there is a fast mode to switch on. With no model known fx alone
/// still offers one: its own settings pick, and it says so where that has none.
pub fn offers_fast(harness: Harness, model: Option<&Model>) -> bool {
    use Harness::*;
    let offers = matches!(harness, ClaudeCode | Codex | Fx | Grok);
    offers && model.map_or(harness == Fx, |m| m.supports_fast)
}

/// [`Store::stance_for`] for the agents Dray knows itself.
fn stance_for(harness: Harness, mode: ApprovalPolicy, starts: bool) -> ApprovalPolicy {
    use ApprovalPolicy::*;
    match (harness, mode) {
        // A task moved here from a read-only one must not come out able to write.
        (Harness::Pi, Plan) if !starts => Plan,
        (Harness::Pi, _) => BypassPermissions,
        (Harness::Codex | Harness::Fx | Harness::Grok, Plan) => Manual,
        (Harness::Codex | Harness::Fx | Harness::OpenCode | Harness::Antigravity, DontAsk) => Auto,
        (Harness::Omp | Harness::Grok, DontAsk) => BypassPermissions,
        _ => mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, session_json};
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
            ..Looking::default()
        }
    }

    #[test]
    fn one_default_that_cannot_be_read_costs_itself_alone() {
        let kept =
            json!({ "effortByModel": { "opus": "from the future" }, "permissionMode": "plan", "useWorktree": true });
        let prefs = prefs_of(Some(kept));
        assert!(prefs.effort_by_model.is_empty());
        assert_eq!(
            (prefs.permission_mode, prefs.use_worktree),
            (ApprovalPolicy::Plan, true)
        );
    }

    #[test]
    fn models_a_dropped_server_never_gave_are_read_when_it_is_back() {
        let mut store = store();
        let there = json!({ "cwd": crate::place::qualify("/x", "box") });
        store.land_sessions(json!([session_json("far", "Far", "2026-01-01T00:00:00Z", there)]));
        store.look(at(Some("far")), 1);
        let asks = |store: &mut Store| {
            let mut calls = Asked::all(store);
            calls.retain(|c| c.cmd == "list_models");
            calls
        };
        let first = asks(&mut store).pop().expect("read as the task opens");
        first.fails(&mut store, "box is not connected");
        store.event_from("den", "live_state", &json!({}));
        assert!(asks(&mut store).is_empty(), "not for another server");
        store.event_from("box", "live_state", &json!({}));
        let again = asks(&mut store).pop().expect("read again");
        again.answers(&mut store, json!(models(&[("haiku", &["low"], false)])));
        assert!(store.picks.models.contains_key(&("box".into(), Harness::ClaudeCode)));
        store.event_from("box", "live_state", &json!({}));
        assert!(asks(&mut store).is_empty(), "held now");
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
        use Harness::*;
        let all = [Plan, Manual, Auto, DontAsk, BypassPermissions];
        let runs = |harness, starts| all.map(|mode| stance_for(harness, mode, starts));
        assert_eq!(runs(ClaudeCode, true), all);
        for harness in [Codex, Fx] {
            assert_eq!(runs(harness, true), [Manual, Manual, Auto, Auto, BypassPermissions]);
        }
        let grok = [Manual, Manual, Auto, BypassPermissions, BypassPermissions];
        assert_eq!(runs(Grok, true), grok, "never wider than the plan it inherited");
        for harness in [OpenCode, Antigravity] {
            assert_eq!(runs(harness, true), [Plan, Manual, Auto, Auto, BypassPermissions]);
        }
        assert_eq!(
            runs(Omp, true),
            [Plan, Manual, Auto, BypassPermissions, BypassPermissions]
        );
        assert_eq!(runs(Pi, true), [BypassPermissions; 5]);
        assert_eq!(
            stance_for(Pi, Plan, false),
            Plan,
            "one moved here from a read-only task"
        );
        assert_eq!(stance_for(Pi, Auto, false), BypassPermissions);
        assert_eq!(stance_for(Codex, Plan, false), Manual);
    }

    #[test]
    fn moving_agent_inside_a_task_leaves_its_level_behind() {
        let mut store = store();
        store.look(at(Some("s")), 1);
        store.set_harness(Harness::Codex);
        store.look(at(None), 2);
        store.look(at(Some("s")), 3);
        assert_eq!(store.controls.harness, Harness::Codex);
        assert_ne!(store.effort(), Some(Effort::Low), "the level of the agent it left");
    }

    #[test]
    fn an_open_tasks_model_outlives_a_read_that_leaves_it_out() {
        let partial = || models(&[("gpt", &[], false)]);
        let land = |store: &mut Store| store.land_models(LOCAL.into(), Harness::Omp, partial());
        let mut store = store();
        let more = json!({ "harness": "omp", "model": "flash" });
        store.land_sessions(json!([session_json("o", "O", "2026-01-01T00:00:00Z", more)]));
        store.look(at(Some("o")), 1);
        land(&mut store);
        assert_eq!(store.controls.model.as_str(), "flash");
        store.set_model(ModelId::new("opus"), None);
        land(&mut store);
        assert!(store.controls.model.is_unset(), "a pick that is not the task's own");
    }

    #[test]
    fn each_agent_opens_on_the_model_last_used_with_it() {
        let mut store = store();
        store.set_model(ModelId::new("haiku"), None);
        store.set_harness(Harness::Codex);
        assert_eq!(store.controls.model, default_model(Harness::Codex));
        store.set_harness(Harness::ClaudeCode);
        assert_eq!(store.controls.model.as_str(), "haiku");
    }

    #[test]
    fn an_unset_model_gives_way_only_where_the_agent_has_a_default() {
        let list = models(&[("fable", &[], false), ("opus", &[], false)]);
        let usable = |harness| usable_model(&list, ModelId::default(), harness).to_string();
        assert_eq!(usable(Harness::ClaudeCode), "opus");
        assert_eq!(usable(Harness::Pi), "");
    }

    /// Models of one fx provider.
    fn served(provider: &str, ids: &[&str]) -> Vec<Model> {
        let mut list = models(&ids.iter().map(|id| (*id, &[][..], false)).collect::<Vec<_>>());
        list.iter_mut().for_each(|m| m.provider = provider.into());
        list
    }

    fn fx_picks(of: &[(&str, &str)]) -> HashMap<String, ModelId> {
        of.iter().map(|(p, id)| (p.to_string(), ModelId::new(*id))).collect()
    }

    #[test]
    fn an_fx_pick_falls_to_its_providers_last_and_never_to_the_lists_first() {
        let list = served("gateway", &["fable", "gpt"]);
        let usable = |list: &[Model], picked, picks| usable_fx_model(list, ModelId::new(picked), &picks).to_string();
        assert_eq!(usable(&list, "gpt", fx_picks(&[])), "gpt");
        assert_eq!(usable(&list, "sol", fx_picks(&[("gateway", "fable")])), "fable");
        assert_eq!(
            usable(&list, "sol", fx_picks(&[("gateway", "grok")])),
            "",
            "no longer served"
        );
        assert_eq!(usable(&list, "sol", fx_picks(&[])), "");
        assert_eq!(
            usable(&[], "sol", fx_picks(&[("gateway", "x")])),
            "sol",
            "nothing read yet"
        );
    }

    /// On fx's codex provider, gateway's list seen before.
    fn on_fx() -> Store {
        let mut store = Store::default();
        store.set_harness(Harness::Fx);
        for (provider, id) in [("gateway", "fable"), ("codex", "sol")] {
            store.land_models(LOCAL.into(), Harness::Fx, served(provider, &[id]));
        }
        store
    }

    #[test]
    fn an_fx_task_draws_its_own_providers_models_whichever_is_current() {
        let mut store = on_fx();
        let shown = |store: &mut Store, model: &str| {
            store.controls.model = ModelId::new(model);
            store.models()[0].id.to_string()
        };
        assert_eq!(shown(&mut store, "fable"), "fable");
        assert_eq!(shown(&mut store, "sol"), "sol");
        assert_eq!(shown(&mut store, "nobody"), "sol");
        assert_eq!(shown(&mut store, ""), "sol");
    }

    #[test]
    fn an_fx_list_landing_repairs_only_a_pick_no_provider_names() {
        let mut store = on_fx();
        store.picks.fx_picks = fx_picks(&[("codex", "sol")]);
        for (picked, left) in [("fable", "fable"), ("", "sol"), ("stale", "sol")] {
            store.controls.model = ModelId::new(picked);
            store.land_models(LOCAL.into(), Harness::Fx, served("codex", &["sol"]));
            assert_eq!(store.controls.model.as_str(), left, "{picked:?}");
        }
    }

    #[test]
    fn moving_fx_provider_leaves_the_old_ones_model_even_with_nothing_cached() {
        let mut store = on_fx();
        store.picks.fx_picks = fx_picks(&[("gateway", "fable"), ("grok", "grok-5")]);
        for (provider, picked) in [("gateway", "fable"), ("grok", "grok-5"), ("new", "")] {
            store.controls.model = ModelId::new("sol");
            store.seed_fx_models(provider);
            assert_eq!(store.controls.model.as_str(), picked, "{provider}");
        }
    }

    #[test]
    fn a_pick_for_another_server_is_mended_against_its_own_list() {
        let mut store = store();
        store.set_model(ModelId::new("haiku"), None);
        store.set_model(ModelId::new("opus"), Some(Effort::Low));
        store.set_fast(true);
        let on = |store: &Store, list: &[Model]| {
            let pick = store.pick_on(&store.controls, "vps", list);
            (pick.model.to_string(), pick.effort, pick.fast)
        };
        let all = ["low", "high"];
        let there = models(&[("haiku", &[], false), ("opus", &all, true)]);
        assert_eq!(on(&store, &there), ("opus".into(), Some(Effort::Low), true));
        assert_eq!(
            on(&store, &[]),
            ("opus".into(), Some(Effort::Low), false),
            "it would not say"
        );
        store.set_model(ModelId::new("gone"), None);
        assert_eq!(
            on(&store, &there),
            ("opus".into(), Some(Effort::Low), true),
            "at opus's own level"
        );
        assert_eq!(on(&store, &there[..1]), ("haiku".into(), None, false));

        let mut store = on_fx();
        store.controls.model = ModelId::new("fable");
        let here = served("codex", &["sol"]);
        assert_eq!(
            store.pick_on(&store.controls, LOCAL, &here).model.as_str(),
            "fable",
            "another provider's"
        );
        assert!(
            store.pick_on(&store.controls, "vps", &here).model.is_unset(),
            "which these say nothing of there"
        );
    }

    #[test]
    fn a_level_the_model_lacks_falls_to_its_own_default_then_its_top() {
        let usable = |efforts: &[&str], default: Option<Effort>, picked| {
            let mut model = models(&[("m", efforts, false)]).remove(0);
            model.default_effort = default;
            usable_effort(&model, Some(picked))
        };
        let all = ["low", "medium", "high", "xhigh", "max"];
        assert_eq!(usable(&all, None, Effort::High), Some(Effort::High));
        assert_eq!(usable(&all, None, Effort::Ultra), Some(Effort::High));
        assert_eq!(usable(&["low", "medium"], None, Effort::Ultra), Some(Effort::Medium));
        assert_eq!(usable(&all, Some(Effort::Low), Effort::Ultra), Some(Effort::Low));
        assert_eq!(usable(&[], None, Effort::High), None);
    }

    #[test]
    fn fast_goes_out_only_where_the_model_has_it() {
        let list = models(&[("opus", &[], true), ("haiku", &[], false)]);
        let fast = |harness, list: &[Model], id: &str| offers_fast(harness, list.iter().find(|m| m.id.as_str() == id));
        assert!(fast(Harness::ClaudeCode, &list, "opus"));
        assert!(!fast(Harness::ClaudeCode, &list, "haiku"));
        assert!(!fast(Harness::Pi, &list, "opus"));
        assert!(!fast(Harness::ClaudeCode, &[], "opus"), "nothing read yet");
        assert!(fast(Harness::Fx, &[], ""), "fx picks for itself, fast mode and all");
        assert!(!fast(Harness::Codex, &[], ""));
    }

    #[test]
    fn an_added_agent_runs_only_the_stances_its_server_named() {
        use ApprovalPolicy::*;
        let agent = Harness::Acp("x");
        let said = |stances: Value| json!([{ "harness": "claude_code", "acp": null }, { "harness": "acp:x", "acp": { "stances": stances } }]);
        let mut store = Store::default();
        for (mode, runs) in [
            (Auto, Manual),
            (Plan, Manual),
            (Manual, Manual),
            (BypassPermissions, BypassPermissions),
        ] {
            assert_eq!(store.stance_for(agent, mode, true, LOCAL), runs, "nothing said yet");
        }
        store.note_acp_agents("box", &said(json!(["manual", "auto"])));
        assert_eq!(
            store.stance_for(agent, Auto, true, LOCAL),
            Auto,
            "another machine's word"
        );
        assert_eq!(store.stance_for(agent, BypassPermissions, true, LOCAL), Manual);
        store.note_acp_agents(LOCAL, &said(json!(["manual", "plan"])));
        assert_eq!(
            store.stance_for(agent, Auto, true, LOCAL),
            Manual,
            "its own comes first"
        );
        assert_eq!(store.stance_for(agent, Plan, true, LOCAL), Plan);
        store.note_acp_agents(LOCAL, &json!([]));
        assert_eq!(store.stance_for(agent, Auto, true, LOCAL), Auto);
    }

    #[test]
    fn an_added_agent_is_named_by_any_server_that_has_it() {
        let agent = Harness::Acp("goose");
        let mut store = Store::default();
        assert!(store.added_agent(agent).is_none());
        let said = json!([{ "harness": "acp:goose", "label": "Goose", "acp": { "icon": "data:x", "stances": null } }]);
        store.note_acp_agents(LOCAL, &json!([]));
        store.note_acp_agents("box", &said);
        let goose = store.added_agent(agent).unwrap();
        assert_eq!(
            (goose.label.as_deref(), goose.icon.as_deref()),
            (Some("Goose"), Some("data:x"))
        );
        store.note_acp_agents("box", &json!([]));
        assert!(store.added_agent(agent).is_none());
    }

    #[test]
    fn no_project_stays_picked_until_the_list_is_read_again() {
        let project = |path: &str, at: &str| json!({ "path": path, "name": "p", "space": null, "lastSelected": at });
        let list = json!([project("/old", "1"), project("/new", "2")]);
        let mut store = Store::default();
        store.land_projects(list.clone());
        assert_eq!(store.project.as_deref(), Some("/new"));
        store.project = None;
        store.new_task();
        store.event("projects_changed", &list);
        assert_eq!(store.project, None);
        store.project = Some("/detached".into());
        store.new_task();
        assert_eq!(store.project.as_deref(), Some("/new"));
    }

    #[test]
    fn a_bot_with_no_chat_yet_opens_on_an_empty_composer_aimed_at_it() {
        let mut store = store();
        let first = json!({ "harness": "claude_code", "model": "haiku", "effort": "low" });
        store.land_bots(json!([{
            "id": "b", "name": "Bot", "path": "/bots/b", "created": "2026-01-01T00:00:00Z", "firstPick": first,
        }]));
        store.look(at(Some("s")), 1);
        store.error = Some("left behind".into());
        store.take_effects();
        store.new_bot_chat("b");
        assert_eq!((store.selected(), store.error.as_deref()), (None, None));
        assert_eq!(store.project.as_deref(), Some("/bots/b"));
        assert_eq!(store.controls.model.as_str(), "haiku");
        assert!(store.take_effects().iter().any(|e| matches!(e, Effect::Select(None))));
    }
}
