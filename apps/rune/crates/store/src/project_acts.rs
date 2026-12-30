//! What the reader does to projects and spaces, and the project a new task
//! starts in (`useSessions.ts`).

use std::collections::VecDeque;

use dray_core::projects::Project;
use serde_json::{Value, json};

use crate::effect::{Effect, Reply, Then};
use crate::servers::{LOCAL, server_of};
use crate::{Store, place, project, rows, time};

impl Store {
    /// One server's projects, in the place of the ones it last gave.
    pub fn land_projects_of(&mut self, server: &str, reply: Value) {
        if let Some(fresh) = rows::<Project>("the projects", reply) {
            self.set_projects_of(server, fresh);
        }
    }

    /// Every server's projects as they gave them, before the reader's order and
    /// the space one borrows from its sibling.
    pub fn given_projects(&self) -> &[Project] {
        &self.raw_projects
    }

    /// All of them at once: a server's kept ones standing in, or one's gone.
    pub fn set_projects(&mut self, given: Vec<Project>) {
        self.raw_projects = given;
        self.arrange_projects();
    }

    pub(crate) fn set_projects_of(&mut self, server: &str, fresh: Vec<Project>) {
        let place = |id: &str| self.servers.remotes.get(id).map(|r| r.at);
        self.raw_projects = project::merge(&self.raw_projects, server, fresh, |p| &p.path, place);
        self.arrange_projects();
    }

    /// Takes the order the reader dragged the projects into.
    pub fn order_projects(&mut self, order: Vec<String>) {
        self.project_order = order;
        self.arrange_projects();
    }

    fn arrange_projects(&mut self) {
        self.projects = project::arrange(&self.raw_projects, &self.project_order);
        self.list_version += 1;
    }

    /// The project a restart would open: the newest stamp, not the front.
    pub(crate) fn pick_newest(&mut self, server: &str) {
        let held = self.raw_projects.iter().filter(|p| server_of(&p.path) == server);
        let held: Vec<Project> = held.cloned().collect();
        self.set_project(project::last_selected(&held).map(|p| p.path.clone()));
    }

    /// A server's list after an attach there, the attached one stamped newest.
    pub fn attached(&mut self, server: &str, list: Value) {
        self.land_projects_of(server, list);
        self.pick_newest(server);
    }

    /// Picks the new task's project. `None` is no project at all.
    pub fn select_project(&mut self, picked: Option<&str>) {
        // A scratch folder is one task's, so picking where one ran picks No
        // project on its machine. Never stamped: launch opens the last real one.
        if let Some(path) = picked.filter(|p| place::is_projectless(p)) {
            return self.set_project(Some(place::no_project_pick(server_of(path))));
        }
        self.set_project(picked.map(Into::into));
        // A bot's first chat runs in its folder, and a machine without the
        // project yet has nothing to stamp until it clones.
        let real = |p: &&str| place::attach_remote(p).is_none() && self.bot_at(p).is_none();
        if let Some(path) = picked.filter(real) {
            self.stamp_project(path);
        }
    }

    /// Marks a project as the last one picked, here and on its server. Here too,
    /// since it picks a project's machine next time and the list is only read
    /// again on connect.
    pub(crate) fn stamp_project(&mut self, path: &str) {
        let now = time::rfc3339(self.now);
        for held in self.raw_projects.iter_mut().filter(|p| p.path == path) {
            held.last_selected = now.clone();
        }
        self.arrange_projects();
        // Lost, it costs one stale pick at the next launch.
        self.call_server(
            server_of(path).into(),
            "set_last_selected_project",
            json!({ "path": path }),
            |_, _| {},
        );
    }

    fn projects_back(&mut self, server: &str, reply: Reply) -> bool {
        let went = reply.is_ok();
        match reply {
            Ok(list) => self.land_projects_of(server, list),
            Err(e) => self.say(e),
        }
        went
    }

    /// Takes a project off the list. Its sessions keep their own paths.
    pub fn remove_project(&mut self, path: &str, then: Then) {
        let (gone, server) = (path.to_string(), server_of(path).to_string());
        let args = json!({ "path": path });
        self.call_server(server.clone(), "remove_project", args, move |store, reply| {
            let went = store.projects_back(&server, reply);
            // A pick nothing lists can still be sent in.
            if went && store.project.as_deref() == Some(&gone) {
                store.pick_newest(&server);
            }
            then(store, went);
        });
    }

    /// Files a project under a space, or under none, on every machine that has
    /// it. A dropped one is skipped and inherits it.
    pub fn set_project_space(&mut self, path: &str, space: Option<&str>) {
        let key = project::key_of(&self.projects, path);
        let ours = |p: &&Project| p.path == path || (project::key(p) == key && self.servers.up(server_of(&p.path)));
        let targets = self.projects.iter().filter(ours).map(|p| p.path.clone()).collect();
        self.file_next(targets, space.map(Into::into));
    }

    /// One after another, since each answer is its server's whole list and two
    /// clones on one server would race.
    fn file_next(&mut self, mut targets: VecDeque<String>, space: Option<String>) {
        let Some(path) = targets.pop_front() else { return };
        let server = server_of(&path).to_string();
        let args = json!({ "path": path, "space": space });
        self.call_server(server.clone(), "set_project_space", args, move |store, reply| {
            store.projects_back(&server, reply);
            store.file_next(targets, space);
        });
    }

    /// Where a bot's tasks in a project start. `None` is the project's own machine.
    pub fn set_project_runs_on(&mut self, path: &str, runs_on: Option<&str>) {
        let server = server_of(path).to_string();
        let args = json!({ "path": path, "runsOn": runs_on });
        self.call_server(server.clone(), "set_project_runs_on", args, move |store, reply| {
            store.projects_back(&server, reply);
        });
    }

    /// Moves a project `delta` places. The order is kept here, since it may mix
    /// machines; the project's own still takes the move.
    pub fn move_project(&mut self, path: &str, delta: isize, then: Then) {
        let (order, step) = project::step(&self.projects, &self.raw_projects, path, delta);
        self.ask(Effect::Remember(project::ORDER_KEY, json!(order)));
        self.order_projects(order);
        if step == 0 {
            return then(self, true);
        }
        let server = server_of(path).to_string();
        let args = json!({ "path": path, "delta": step });
        self.call_server(server.clone(), "move_project", args, move |store, reply| {
            let went = store.projects_back(&server, reply);
            then(store, went);
        });
    }

    /// The servers with a project or a bot filed under `space`, as each one has
    /// it: a space borrowed from another machine's checkout is not held.
    pub fn space_holders(&self, space: &str) -> Vec<&str> {
        let projects = self.raw_projects.iter().filter(|p| p.space.as_deref() == Some(space));
        let bots = self.bots.iter().filter(|b| crate::space::of_bot(b) == Some(space));
        let paths = projects.map(|p| &p.path).chain(bots.map(|b| &b.path));
        paths.map(|path| server_of(path)).collect()
    }

    /// Moves every project and bot in one space to another, or out of any, on
    /// every machine. A machine that holds the space and is down refuses it all,
    /// since it would come back carrying the old name.
    pub fn retag_space(&mut self, from: &str, to: Option<&str>, then: Then) {
        let holders = self.space_holders(from);
        let down = self.servers.remotes.iter();
        let down = down.filter(|(id, r)| !r.connected && holders.contains(&id.as_str()));
        if let Some(name) = down.map(|(_, r)| r.name.as_str()).min() {
            self.say(format!(
                "{name} is disconnected and holds projects or bots in this space. Reconnect it first."
            ));
            return then(self, false);
        }
        let up = self.servers.on().into_iter().filter(|s| self.servers.up(s));
        let servers = std::iter::once(LOCAL.to_string()).chain(up).collect();
        self.retagging = true;
        self.retag_next(servers, json!({ "from": from, "to": to }), Vec::new(), then);
    }

    fn retag_next(&mut self, mut servers: VecDeque<String>, args: Value, mut failed: Vec<String>, then: Then) {
        let Some(server) = servers.pop_front() else {
            if !failed.is_empty() {
                self.say(format!("Could not update the space on {}", failed.join("; ")));
            }
            self.retagging = false;
            return then(self, failed.is_empty());
        };
        self.call_server(server.clone(), "retag_space", args.clone(), move |store, reply| {
            match reply {
                Ok(list) => {
                    store.land_projects_of(&server, list);
                    let from = args["from"].as_str().unwrap_or_default();
                    store.retag_bots_of(&server, from, args["to"].as_str());
                }
                Err(e) => failed.push(format!("{}: {e}", store.server_name(&server))),
            }
            store.retag_next(servers, args, failed, then);
        });
    }
}

#[cfg(test)]
mod tests;
