//! What the reader does to projects and spaces, and the new task's project and
//! branch (`useSessions.ts`).

use std::collections::VecDeque;

use dray_core::projects::Project;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::acts::{Reply, ask};
use crate::path::{self, LOCAL, server_of};
use crate::{Effect, Store, project, read, time};

/// A checkout's branches, as `list_branches` answers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BranchList {
    /// `None` on a detached HEAD, and in a folder that is no repo.
    pub current: Option<String>,
    pub branches: Vec<String>,
    /// Ones only a remote has. A worktree can start on one, a checkout cannot.
    pub remote_branches: Vec<String>,
    /// What a worktree forks from.
    pub default_base: Option<String>,
    /// Uncommitted changes, counted.
    pub dirty: u32,
}

/// The branches of the new task's project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Branches {
    pub list: Option<BranchList>,
    /// Picked over uncommitted work, and waiting on the reader's word for it.
    pub pending: Option<String>,
}

impl Store {
    pub fn land_projects(&mut self, reply: Value) -> Vec<Effect> {
        self.land_projects_of(LOCAL, reply)
    }

    /// One server's projects. The first list picks the new task's project.
    pub fn land_projects_of(&mut self, server: &str, reply: Value) -> Vec<Effect> {
        self.merge_projects(server, reply);
        if server == LOCAL && self.project.is_none() {
            return self.pick_newest(LOCAL);
        }
        Vec::new()
    }

    pub(crate) fn merge_projects(&mut self, server: &str, reply: Value) {
        if let Some(fresh) = read::<Vec<Project>>("the projects", reply) {
            self.raw_projects = project::merge(&self.raw_projects, server, fresh, |p| &p.path);
            self.arrange_projects();
        }
    }

    /// The drawn list again, after a server's answer or a move here.
    pub fn arrange_projects(&mut self) {
        self.projects = project::arrange(&self.raw_projects, &self.project_order);
        self.list_version += 1;
    }

    /// The project a restart would open: the newest stamp, not the front.
    fn pick_newest(&mut self, server: &str) -> Vec<Effect> {
        let held: Vec<Project> = self
            .raw_projects
            .iter()
            .filter(|p| server_of(&p.path) == server)
            .cloned()
            .collect();
        let newest = project::last_selected(&held).map(|p| p.path.clone());
        self.pick(newest)
    }

    /// Moves the pick and reads its branches. The last project's stay drawn
    /// until those land.
    fn pick(&mut self, path: Option<String>) -> Vec<Effect> {
        if self.project == path {
            return Vec::new();
        }
        self.project = path;
        if self.picked_folder().is_none() {
            self.branches.list = None;
        }
        self.read_branches()
    }

    /// A server's list after an attach there, the attached one stamped newest.
    pub fn attached(&mut self, server: &str, list: Value) -> Vec<Effect> {
        self.merge_projects(server, list);
        self.pick_newest(server)
    }

    /// Picks the new task's project. `None` is no project at all.
    pub fn select_project(&mut self, picked: Option<&str>) -> Vec<Effect> {
        // A scratch folder is one task's, so picking where one ran picks No
        // project on its machine. Never stamped: launch opens the last real one.
        if let Some(path) = picked.filter(|p| path::is_projectless(p)) {
            return self.pick(Some(path::no_project_pick(server_of(path))));
        }
        let mut out = self.pick(picked.map(Into::into));
        // A machine without the project yet has nothing to stamp until it clones.
        let Some(path) = picked.filter(|p| path::attach_remote(p).is_none()) else {
            return out;
        };
        // Held here too: this stamp picks a project's machine next time, and
        // the list is only read again on connect.
        let now = time::now_iso();
        for held in self.raw_projects.iter_mut().filter(|p| p.path == path) {
            held.last_selected = now.clone();
        }
        self.arrange_projects();
        out.push(ask(
            server_of(path),
            "set_last_selected_project",
            json!({ "path": path }),
            |_, _| Vec::new(),
        ));
        out
    }

    /// Leaves the last session for an empty composer. A bot opened before its
    /// first chat aimed it at the bot's folder, where a new task would be that chat.
    pub fn new_task(&mut self) -> Vec<Effect> {
        let lost = |p: &String| !path::is_stand_in(p) && !self.projects.iter().any(|held| held.path == *p);
        if self.project.as_ref().is_some_and(lost) {
            let newest = project::last_selected(&self.projects).map(|p| p.path.clone());
            return self.pick(newest);
        }
        Vec::new()
    }

    fn land_list(&mut self, server: &str, reply: Reply) -> Vec<Effect> {
        match reply {
            Ok(list) => {
                self.merge_projects(server, list);
                Vec::new()
            }
            Err(e) => vec![Effect::Fail(e)],
        }
    }

    /// Takes a project off the list. Its sessions keep their own paths.
    pub fn remove_project(&mut self, path: &str) -> Vec<Effect> {
        let gone = path.to_string();
        let args = json!({ "path": path });
        vec![ask(server_of(path), "remove_project", args, move |store, reply| {
            let landed = reply.is_ok();
            let mut out = store.land_list(server_of(&gone), reply);
            // A pick nothing lists can still be sent in.
            if landed && store.project.as_deref() == Some(&gone) {
                out.extend(store.pick_newest(server_of(&gone)));
            }
            out
        })]
    }

    /// Files a project under a space, or under none, on every machine that has
    /// it. A dropped one is skipped and inherits it.
    pub fn set_project_space(&mut self, path: &str, space: Option<&str>) -> Vec<Effect> {
        let key = project::key_of(&self.projects, path);
        let ours = |p: &&Project| p.path == path || (project::key(p) == key && self.up(server_of(&p.path)));
        let targets = self.projects.iter().filter(ours).map(|p| p.path.clone()).collect();
        self.file_next(targets, space.map(Into::into))
    }

    /// One after another, since each answer is its server's whole list and two
    /// clones on one server would race.
    fn file_next(&mut self, mut targets: VecDeque<String>, space: Option<String>) -> Vec<Effect> {
        let Some(path) = targets.pop_front() else {
            return Vec::new();
        };
        let args = json!({ "path": path, "space": space });
        vec![ask(server_of(&path), "set_project_space", args, {
            let server = server_of(&path).to_string();
            move |store, reply| {
                let mut out = store.land_list(&server, reply);
                out.extend(store.file_next(targets, space));
                out
            }
        })]
    }

    /// Where a bot's tasks in a project start. `None` is the project's own machine.
    pub fn set_project_runs_on(&mut self, path: &str, runs_on: Option<&str>) -> Vec<Effect> {
        let server = server_of(path).to_string();
        let args = json!({ "path": path, "runsOn": runs_on });
        vec![ask(
            &server.clone(),
            "set_project_runs_on",
            args,
            move |store, reply| store.land_list(&server, reply),
        )]
    }

    /// Moves a project `delta` places. The order is kept here, since it may mix
    /// machines; the project's own still takes the move.
    pub fn move_project(&mut self, path: &str, delta: isize) -> Vec<Effect> {
        let (order, step) = project::step(&self.projects, &self.raw_projects, path, delta);
        let mut out = vec![Effect::Keep(project::ORDER_KEY, json!(order))];
        self.project_order = order;
        self.arrange_projects();
        if step != 0 {
            let server = server_of(path).to_string();
            let args = json!({ "path": path, "delta": step });
            out.push(ask(&server.clone(), "move_project", args, move |store, reply| {
                store.land_list(&server, reply)
            }));
        }
        out
    }

    /// Moves every project in one space to another, or out of any, on every
    /// machine. A machine that holds the space and is down refuses it all,
    /// since it would come back carrying the old name.
    pub fn retag_space(&mut self, from: &str, to: Option<&str>) -> Vec<Effect> {
        // As each machine has them: a space borrowed from another checkout is not held there.
        let holds = |id: &str| {
            let ours = |p: &Project| p.space.as_deref() == Some(from) && server_of(&p.path) == id;
            self.raw_projects.iter().any(ours)
        };
        if let Some(down) = self.servers.iter().find(|s| !s.up && holds(&s.id)) {
            let why = format!(
                "{} is disconnected and holds projects in this space. Reconnect it first.",
                down.name
            );
            return vec![Effect::Fail(why), Effect::Done(false)];
        }
        let up = self.servers.iter().filter(|s| s.on && s.up).map(|s| s.id.clone());
        let servers = std::iter::once(LOCAL.to_string()).chain(up).collect();
        self.retag_next(servers, json!({ "from": from, "to": to }), Vec::new())
    }

    fn retag_next(&mut self, mut servers: VecDeque<String>, args: Value, mut failed: Vec<String>) -> Vec<Effect> {
        let Some(server) = servers.pop_front() else {
            if failed.is_empty() {
                return vec![Effect::Done(true)];
            }
            let why = format!("Could not update the space on {}", failed.join("; "));
            return vec![Effect::Fail(why), Effect::Done(false)];
        };
        vec![ask(
            &server.clone(),
            "retag_space",
            args.clone(),
            move |store, reply| {
                match reply {
                    Ok(list) => store.merge_projects(&server, list),
                    Err(e) => failed.push(format!("{}: {e}", store.name_of(&server))),
                }
                store.retag_next(servers, args, failed)
            },
        )]
    }

    fn name_of<'a>(&'a self, server: &'a str) -> &'a str {
        let other = self.server(server).map(|s| s.name.as_str());
        other.unwrap_or(match server {
            LOCAL if cfg!(target_os = "macos") => "This Mac",
            LOCAL => "This machine",
            id => id,
        })
    }

    /// The picked project, where it names a folder to read.
    fn picked_folder(&self) -> Option<String> {
        self.project.clone().filter(|p| !path::is_stand_in(p))
    }

    /// Reads the picked project's branches, and says why it cannot.
    pub fn read_branches(&mut self) -> Vec<Effect> {
        self.ask_branches(|store, list| match list {
            Ok(list) => {
                store.branches.list = Some(list);
                Vec::new()
            }
            // Cleared, or the picker offers the last project's for this one.
            Err(e) => {
                store.branches.list = None;
                vec![Effect::Fail(e)]
            }
        })
    }

    /// Reads them again as the worktree picker opens. A failure keeps what is held.
    pub fn refresh_branches(&mut self) -> Vec<Effect> {
        self.ask_branches(|store, list| {
            if let Ok(list) = list {
                store.branches.list = Some(list);
            }
            Vec::new()
        })
    }

    /// An answer for a project since left is dropped.
    fn ask_branches(
        &mut self,
        then: impl FnOnce(&mut Store, Result<BranchList, String>) -> Vec<Effect> + Send + 'static,
    ) -> Vec<Effect> {
        let Some(cwd) = self.picked_folder() else {
            return Vec::new();
        };
        let args = json!({ "cwd": cwd });
        vec![ask(
            server_of(&cwd.clone()),
            "list_branches",
            args,
            move |store, reply| {
                if store.project.as_ref() != Some(&cwd) {
                    return Vec::new();
                }
                then(store, branch_list(reply))
            },
        )]
    }

    /// Checks `branch` out, or leaves it pending where there is work it would
    /// carry along. Counted now: the list held is as old as the project pick.
    pub fn select_branch(&mut self, branch: &str) -> Vec<Effect> {
        let current = self.branches.list.as_ref().and_then(|l| l.current.as_deref());
        if current == Some(branch) {
            return Vec::new();
        }
        let branch = branch.to_string();
        self.ask_branches(move |store, list| match list {
            Ok(list) => {
                let dirty = list.dirty > 0;
                store.branches.list = Some(list);
                if dirty {
                    store.branches.pending = Some(branch);
                    return Vec::new();
                }
                store.checkout(&branch, false)
            }
            Err(e) => vec![Effect::Fail(e)],
        })
    }

    /// Moves the working tree now, so by send time the repo is where the task
    /// expects it. Git refuses over changes in the way, and names the files.
    pub fn checkout(&mut self, branch: &str, stash: bool) -> Vec<Effect> {
        let Some(cwd) = self.picked_folder() else {
            return Vec::new();
        };
        let args = json!({ "cwd": cwd, "branch": branch, "stash": stash });
        vec![ask(server_of(&cwd), "checkout_branch", args, |store, reply| {
            store.branches.pending = None;
            match branch_list(reply) {
                Ok(list) => store.branches.list = Some(list),
                Err(e) => return vec![Effect::Fail(e)],
            }
            Vec::new()
        })]
    }
}

fn branch_list(reply: Reply) -> Result<BranchList, String> {
    serde_json::from_value(reply?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
