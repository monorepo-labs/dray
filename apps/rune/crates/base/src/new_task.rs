//! A task started from a button, on the picks the last one had
//! (`lib/issueStart.ts`: `lastTaskPicks`, `usablePicks`).

use dray_core::harness::Harness;
use dray_core::models::{Effort, Model, ModelId, default_model_for};
use dray_core::projects::Project;
use rune::Tx;
use serde_json::{Value, json};
use ui_machines::LOCAL;
use ui_store::place::{qualify, server_of};
use ui_wire::error_text;

use crate::{App, ModelPick, new_id};

/// What a task runs on: a new task's picks.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskPicks {
    pub on: ModelPick,
    pub permission_mode: String,
    pub use_worktree: bool,
}

/// The picks a new task last started on, never the selected session's (`lastTaskPicks`).
pub fn last_task_picks(app: &App) -> TaskPicks {
    let stored = app.prefs.get("ade.composerPrefs").cloned().unwrap_or_default();
    let harness = serde_json::from_value(stored["harness"].clone()).unwrap_or(Harness::ClaudeCode);
    let model = stored["modelByHarness"][harness.wire_name()].as_str();
    let model = model.map_or_else(|| default_model(harness), model_id);
    let effort = model_name(&model).and_then(|m| serde_json::from_value(stored["effortByModel"][m].clone()).ok());
    TaskPicks {
        permission_mode: stance(harness, stored["permissionMode"].as_str().unwrap_or("auto")).into(),
        use_worktree: stored["useWorktree"].as_bool().unwrap_or(false),
        on: ModelPick {
            harness,
            model,
            effort,
            fast: stored["fast"].as_bool().unwrap_or(false),
        },
    }
}

/// Where a repo's task can run (`PrMachines`).
pub struct Machines {
    /// Its checkouts, then a stand-in on each machine without one.
    pub places: Vec<Project>,
    /// The stand-ins' paths: a start there clones the repo first.
    pub clones: Vec<String>,
    /// Where it runs unless the reader picks another, empty for nowhere.
    pub initial: String,
}

impl Machines {
    /// The reader's own pick while it is still offered, else `initial`.
    pub fn pick<'a>(&'a self, picked: Option<&'a str>) -> &'a str {
        let offered = picked.filter(|path| self.places.iter().any(|p| p.path == *path));
        offered.unwrap_or(&self.initial)
    }
}

/// The machines a task for `repo`, as git spells its remote, can run on: every
/// checkout of it or one `also` names, then a stand-in on each machine that is
/// up and has none (`repoMachines`). Never a task's own machine.
pub fn repo_machines(
    app: &App,
    repo: &str,
    also: impl Fn(&Project) -> bool,
    initial: impl FnOnce(&[Project], &[Project]) -> Option<String>,
) -> Machines {
    let servers = &app.machines.servers;
    let ours = |p: &&Project| p.remote.as_deref() == Some(repo) || also(p);
    let real = app.store.projects.iter().filter(ours);
    let real: Vec<Project> = real.filter(|p| !servers.cloud(server_of(&p.path))).cloned().collect();
    let up = servers.list.iter().map(|s| s.id.as_str());
    let up = up.filter(|id| *id != LOCAL && servers.connected(id) && !servers.cloud(id));
    let without = std::iter::once(LOCAL)
        .chain(up)
        .filter(|id| !real.iter().any(|p| server_of(&p.path) == *id));
    let name = repo.rsplit('/').next().unwrap_or(repo);
    let clones: Vec<Project> = without
        .filter_map(|server| {
            let path = qualify(&format!("/~/dray/{name}"), server);
            serde_json::from_value(json!({ "path": path, "name": name, "remote": repo, "lastSelected": "" })).ok()
        })
        .collect();
    let initial = initial(&real, &clones).unwrap_or_default();
    Machines {
        clones: clones.iter().map(|p| p.path.clone()).collect(),
        places: real.into_iter().chain(clones).collect(),
        initial,
    }
}

fn model_id(id: &str) -> ModelId {
    serde_json::from_value(json!(id)).expect("a model id is any string")
}

/// A model's id as text, or `None` where the agent's own settings pick one.
pub fn model_name(id: &ModelId) -> Option<String> {
    let id = serde_json::to_value(id).ok()?;
    id.as_str().filter(|id| !id.is_empty()).map(str::to_string)
}

/// Empty where the agent's own settings say.
fn default_model(harness: Harness) -> ModelId {
    default_model_for(harness).unwrap_or_else(|| model_id(""))
}

/// The stance an agent runs when handed one it does not honour (`stanceFor`).
fn stance(harness: Harness, mode: &str) -> &str {
    match (harness.wire_name().as_str(), mode) {
        ("codex" | "fx" | "grok", "plan") => "manual",
        ("codex" | "fx" | "opencode" | "antigravity", "dontAsk") => "auto",
        ("grok" | "omp", "dontAsk") | ("pi", _) => "bypassPermissions",
        // An added agent asks for every card or for none, until its own are known.
        (added, mode) if added.starts_with("acp:") && mode != "bypassPermissions" => "manual",
        _ => mode,
    }
}

/// `pick` mended against what the agent lists: a remembered model it has
/// dropped would start nothing (`usablePicks`).
pub fn usable_pick(pick: ModelPick, models: &[Model]) -> ModelPick {
    let find = |id: &ModelId| models.iter().find(|m| m.id == *id);
    let fallback = default_model(pick.harness);
    let runs = find(&pick.model).or_else(|| {
        model_name(&fallback)?;
        find(&fallback).or(models.first())
    });
    let Some(runs) = runs else { return pick };
    let wanted = [pick.effort, runs.default_effort, Some(Effort::High)];
    let effort = wanted.into_iter().flatten().find(|e| runs.efforts.contains(e));
    ModelPick {
        model: runs.id.clone(),
        effort: effort.or(runs.efforts.last().copied()),
        ..pick
    }
}

fn device() -> Option<&'static str> {
    match std::env::consts::OS {
        "macos" => Some("mac"),
        os @ ("windows" | "linux") => Some(os),
        _ => None,
    }
}

/// The list `list_models` answered, empty where it could not.
pub fn models_of(list: Option<Value>) -> Vec<Model> {
    list.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// What `send_msg` is told to start a task, all but its `sessionId`. `on` is the
/// pick once it is mended.
pub fn new_task_args(picks: &TaskPicks, on: &ModelPick, cwd: &str, prompt: String) -> Value {
    json!({
        "prompt": prompt,
        "attachmentPaths": [],
        "harness": on.harness, "model": on.model, "effort": on.effort,
        "permissionMode": picks.permission_mode, "fast": on.fast,
        "cwd": cwd, "branch": null, "useWorktree": picks.use_worktree,
        "worktreeName": null, "baseRef": null, "isNewSession": true,
        "device": device(), "sentAt": chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
    })
}

impl App {
    /// Starts a task in the project at `cwd` on the last one's picks. Lands on its id.
    pub fn start_task(
        &mut self,
        cwd: String,
        prompt: String,
        land: impl FnOnce(&mut App, Result<String, String>, &mut Tx) + Send + 'static,
    ) {
        let picks = last_task_picks(self);
        let harness = json!({ "harness": picks.on.harness });
        self.call("list_models", harness, move |app, reply, _| {
            let on = usable_pick(picks.on.clone(), &models_of(reply.ok()));
            let mut args = new_task_args(&picks, &on, &cwd, prompt);
            let session = new_id();
            args["sessionId"] = json!(session);
            app.call("send_msg", args, move |app, reply, tx| {
                land(app, reply.map(|_| session).map_err(|e| error_text(&e)), tx);
            });
        });
    }
}
