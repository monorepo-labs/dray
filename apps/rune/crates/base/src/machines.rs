//! The app as a client of several servers: whose event this is, what to read
//! from whom, and which rows stand in for a server that is down.

use std::time::{Duration, Instant};

use dray_core::servers::ServerInfo;
use dray_core::store::SessionIndexItem;
use rune::Tx;
use serde_json::Value;
use ui_machines::flags::SESSION_LANDED;
use ui_machines::kept::Kept;
use ui_machines::servers::Servers;
use ui_machines::{Host, LOCAL, MACHINES_READ, Machines, Net, kept};
use ui_store::servers::{Remote, server_of};
use ui_store::{Read, Store};
use ui_wire::{Reply, Wire};

use crate::{App, Part};

/// How long the lists rest before a remote's copy of them is written.
const SAVE_AFTER: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct Saving {
    /// The `list_version` last seen.
    seen: u64,
    /// When the lists will have been still long enough. `None` with no timer out.
    due: Option<Instant>,
}

impl Host for App {
    fn machines(&mut self) -> &mut Machines {
        &mut self.machines
    }

    fn wire(&self) -> &Wire {
        App::wire(self)
    }

    fn call_on(
        &mut self,
        server: Option<&str>,
        cmd: &str,
        args: Value,
        land: impl FnOnce(&mut App, Reply) + Send + 'static,
    ) {
        self.call_to(server, cmd, args, move |app, reply, _| land(app, reply));
    }

    /// Never, in a snapshot.
    fn after(&mut self, wait: Duration, then: impl FnOnce(&mut App) + Send + 'static) {
        if let (Some(net), Some(handle)) = (&self.net, self.handle()) {
            net.after(wait, move || handle.update(move |app, _| then(app)));
        }
    }

    fn hear(&mut self, server: &str, name: &str, payload: Value) {
        let (server, name) = (server.to_string(), name.to_string());
        self.soon(move |app, tx| app.heard_from(&server, &name, payload, tx));
    }

    /// Past [`Action::OpenUrl`], which may open in a task's browser: a sign-in
    /// page belongs in the one the reader is signed in to.
    fn open_url(&mut self, url: &str, failed: impl FnOnce(&mut App, String) + Send + 'static) {
        let url = url.to_string();
        self.soon(move |app, tx| {
            if let Err(e) = tx.open_url(&url) {
                failed(app, format!("{e:?}"));
            }
        });
    }

    fn wake(&mut self, server: &str, done: impl FnOnce(&mut App, Result<(), String>) + Send + 'static) {
        let woken = self.cloud.wake_if_asleep(server);
        self.wait(woken, move |app, woken, _| {
            done(app, woken.map(drop).map_err(|e| e.text))
        });
    }

    fn remember(&mut self, key: &str, value: Value) {
        self.prefs.set(key, value);
    }
}

impl App {
    /// Reads what the last launch kept, then what the connections know.
    pub(crate) fn start_machines(&mut self) {
        let remembered = self.prefs.get(ui_machines::links::REMEMBERED).cloned();
        self.machines.links.recall(remembered.as_ref());
        match self.net.as_ref().map(Net::saved) {
            Some(Some(saved)) => self.name_servers(saved),
            unread => self.store.servers.unsure = unread.is_some(),
        }
        ui_machines::start(self);
        kept::load(self, |app| {
            app.show_kept();
            app.hear(LOCAL, MACHINES_READ, Value::Null);
        });
    }

    /// Takes the saved servers before anything has been heard from one.
    fn name_servers(&mut self, saved: Vec<ServerInfo>) {
        let servers = &mut self.machines.servers;
        (servers.list, servers.listed) = (saved, true);
        self.servers_listed();
    }

    /// Asks every other machine that is connected, whatever it answers: an
    /// older server may not know `cmd`.
    pub fn tell_remotes(&mut self, cmd: &str, args: Value) {
        let servers = &self.machines.servers;
        let up = servers.list.iter().filter(|s| servers.connected(&s.id));
        let up: Vec<String> = up.map(|s| s.id.clone()).collect();
        for server in up {
            self.call_to(Some(&server), cmd, args.clone(), |_, _, _| {});
        }
    }

    /// The list of servers moved: whoever keeps a copy of it is told.
    fn servers_listed(&mut self) {
        self.list_servers();
        self.show_kept();
        let list = &self.machines.servers.list;
        let listed = serde_json::to_value(list).and_then(serde_json::from_value);
        match listed {
            Ok(listed) => self.cloud.set_servers(listed),
            Err(e) => log::error!("the cloud store could not read the servers: {e}"),
        }
        let servers = &self.machines.servers;
        self.store.machines = list.iter().map(|s| (s.id.clone(), servers.name(&s.id))).collect();
        self.store.numbering = list.iter().filter(|s| s.terminal_tabs).map(|s| s.id.clone()).collect();
    }

    /// One message from `server`. The parts read whose it was with
    /// `app.machines.from()`.
    pub fn heard_from(&mut self, server: &str, name: &str, mut payload: Value, tx: &mut Tx) {
        self.take_pieces(tx);
        let listing = server == LOCAL && ["servers_changed", MACHINES_READ].contains(&name);
        if listing {
            // By the list as it was: a server turned off just now still has rows here.
            self.take_share();
        }
        ui_machines::heard(self, server, name, &mut payload);
        if listing {
            self.servers_listed();
        }
        if server == LOCAL && ["network_changed", "local_server_changed", "held_flags_changed"].contains(&name) {
            self.store.list_version += 1;
        }
        if listing || name == "network_changed" {
            let servers = &self.machines.servers;
            let down = servers.list.iter().filter(|s| servers.shown_offline(&s.id));
            let lines = down.filter_map(|s| Some((s.id.clone(), servers.offline_line(&s.id)?)));
            self.store.offline = lines.collect();
        }
        if name == SESSION_LANDED
            && let Some(id) = payload["sessionId"].as_str()
        {
            // The row that landed is newer than the one under the flag.
            self.under.remove(id);
        }
        if let Some(id) = payload["sessionId"].as_str() {
            crate::opens::came(self, id, tx.clock());
        }
        self.cloud.event(server, name, &payload);
        self.chats(|store| store.event_from(server, name, &payload));
        self.each_part(|p, app| p.event_from(server, name, &payload, app, tx));
        self.save_soon();
    }

    fn each_part(&mut self, mut tell: impl FnMut(&dyn Part, &mut App)) {
        for part in self.parts() {
            tell(*part, self);
        }
    }

    /// One of the store's reads, from `server` alone.
    pub fn read_from(&mut self, server: &str, read: Read) {
        self.chats(|store| store.read_from(server, read));
    }

    /// `server`'s projects as a write answered them, which are its own alone.
    pub fn land_projects(&mut self, server: &str, list: Value) {
        self.land(server, Read::Projects, |store| store.land_projects_of(server, list));
    }

    /// `server`'s bots, as a part that waits on the read itself had them.
    pub fn land_bots(&mut self, server: &str, list: Value) {
        self.land(server, Read::Bots, |store| store.land_bots_of(server, list));
    }

    fn land(&mut self, server: &str, read: Read, land: impl FnOnce(&mut Store)) {
        // Taken off the list, or turned off, while the call was out.
        if self.machines.servers.shown(server) {
            self.chats(land);
            self.keep_landed(server, &read);
            self.read_from(server, Read::Previews);
        }
    }

    /// `server` answered `read`, so its copy of that is the store's now.
    pub(crate) fn keep_landed(&mut self, server: &str, read: &Read) {
        let App { store, machines, .. } = self;
        let kept = &mut machines.kept;
        let bots = || store.bots.iter().filter(|b| server_of(&b.path) == server);
        match read {
            _ if server == LOCAL => {}
            Read::Sessions => kept.sessions_landed(server, false, &store.rows_of(server, false)),
            Read::Settled => kept.sessions_landed(server, true, &store.rows_of(server, true)),
            Read::Projects => {
                let mine = store.given_projects().iter().filter(|p| server_of(&p.path) == server);
                kept.projects_landed(server, &mine.cloned().collect::<Vec<_>>());
            }
            Read::Bots => kept.bots_landed(server, &bots().cloned().collect::<Vec<_>>()),
            Read::Previews => {
                for chat in bots().filter_map(|b| store.bot_session(b)) {
                    if let Some(preview) = store.previews.get(&chat.session_id) {
                        kept.preview_landed(server, &chat.session_id, preview.clone());
                    }
                }
            }
            Read::Agents | Read::Transcript(_) => return,
        }
        // The side opens with this machine's answer, and the copies of those down
        // stand in beside it.
        if server == LOCAL && *read == Read::Settled {
            show_settled(store, &machines.servers, kept);
            store.list_version += 1;
        }
        self.save_soon();
    }

    /// Tells the store which servers there are, and which of them answer.
    fn list_servers(&mut self) {
        let Machines { servers, kept, .. } = &self.machines;
        let remote = |(at, s): (usize, &ServerInfo)| {
            let connected = servers.connected(&s.id);
            let kept = kept.sessions(&s.id, false).filter(|_| !connected).cloned();
            let (name, cloud, off) = (servers.name(&s.id), s.cloud, !s.on);
            let remote = Remote {
                name,
                saved: s.name.clone(),
                connected,
                cloud,
                at,
                off,
                kept,
            };
            (s.id.clone(), remote)
        };
        let remotes = servers.list.iter().enumerate().map(remote).collect();
        self.store.set_remotes(remotes);
    }

    /// Files a task on `server`, where no list says so: a bot's hidden one.
    pub fn note_session(&mut self, id: &str, server: &str) {
        self.wire().note_session(id, server);
        self.store.servers.note(id, server);
    }

    /// Copies the sandbox plugins' names off the cloud store, which reads them.
    pub(crate) fn name_plugins(&mut self) {
        let plugins = self.cloud.sandbox_plugins();
        let names = plugins.iter().map(|p| (p.plugin.id.clone(), p.plugin.name.clone()));
        self.machines.servers.plugins = names.collect();
    }

    fn take_share(&mut self) {
        let Machines { kept, servers, .. } = &mut self.machines;
        kept.take_share(servers, &self.store.sessions, self.store.given_projects());
    }

    /// Takes the rows of a server turned off away, and stands the kept ones in
    /// for each that is down.
    fn show_kept(&mut self) {
        let App { store, machines, .. } = self;
        let (servers, kept) = (&machines.servers, &machines.kept);
        if let Some(next) = kept::with_kept(&store.sessions, servers, |id| kept.sessions(id, false), |i| &i.cwd) {
            store.sessions = next;
        }
        show_settled(store, servers, kept);
        if let Some(next) = kept::with_kept(store.given_projects(), servers, |id| kept.projects(id), |p| &p.path) {
            store.set_projects(next);
        }
        for server in servers.unreachable() {
            store.stand_in_bots(&server, kept.bots(&server).map_or(&[], Vec::as_slice));
        }
        store.rebuild_bots();
        // A click on a kept row opens it on its own server.
        for row in &store.sessions {
            store.servers.note(&row.session_id, server_of(&row.cwd));
        }
        for (chat, preview) in servers.list.iter().filter_map(|s| kept.previews(&s.id)).flatten() {
            store.previews.entry(chat.clone()).or_insert_with(|| preview.clone());
        }
        // Every row reads whether its server answers.
        store.list_version += 1;
    }

    /// Writes the remotes' copies once the lists have been still for a second.
    pub(crate) fn save_soon(&mut self) {
        if self.saving.seen == self.store.list_version || self.machines.servers.list.is_empty() {
            return;
        }
        self.saving.seen = self.store.list_version;
        self.take_share();
        if self.saving.due.replace(Instant::now() + SAVE_AFTER).is_none() {
            self.save_when_still(SAVE_AFTER);
        }
    }

    /// Says a task's pull request or a server's login moved, which are kept too.
    pub fn save_kept(&mut self) {
        self.saving.seen = u64::MAX;
        self.save_soon();
    }

    fn gather(&mut self) {
        // Out of the app, so the parts can read the rest of it.
        let mut kept = std::mem::take(&mut self.machines.kept);
        let app = &*self;
        let parts = app.parts();
        for server in &app.machines.servers.list {
            if let Some(login) = parts.iter().find_map(|p| p.login_of(&server.id, app)) {
                kept.logins.insert(server.id.clone(), login.into());
            }
        }
        let seen: kept::PrOf = &|item| parts.iter().find_map(|p| p.seen_pr(item, app));
        kept.gather(&app.machines.servers, seen, &|i| app.store.status(i));
        self.machines.kept = kept;
    }

    fn save_when_still(&mut self, wait: Duration) {
        self.after(wait, |app| {
            let left = app.saving.due.map(|d| d.saturating_duration_since(Instant::now()));
            if let Some(left) = left.filter(|l| !l.is_zero()) {
                return app.save_when_still(left);
            }
            app.saving.due = None;
            app.gather();
            kept::write_all(app);
        });
    }
}

/// The settled side's part of [`App::show_kept`], once that side is open.
fn show_settled(store: &mut Store, servers: &Servers, kept: &Kept) {
    if let Some(settled) = &store.settled
        && let Some(mut next) = kept::with_kept(settled, servers, |id| kept.sessions(id, true), |i| &i.cwd)
    {
        // One unsettled since its settled side was last read.
        next.retain(|i| !holds(&store.sessions, i));
        for row in &next {
            store.servers.note(&row.session_id, server_of(&row.cwd));
        }
        store.settled = Some(next);
    }
}

fn holds(rows: &[SessionIndexItem], item: &SessionIndexItem) -> bool {
    rows.iter().any(|r| r.session_id == item.session_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use ui_machines::fixture::server_json;
    use ui_store::fixture::{event_json, session_json};
    use ui_wire::{Address, Done, Remotes};

    const AT: &str = "2026-01-01T00:00:00Z";

    /// The servers that are not this machine's, all answering alike.
    #[derive(Clone, Default)]
    struct Far(Arc<Mutex<HashMap<&'static str, Value>>>);

    impl Remotes for Far {
        fn call(&self, _: &str, _: u64, cmd: &str, _: Value, done: Done) {
            let answer = self.0.lock().unwrap().get(cmd).cloned();
            let refused = answer.as_ref().and_then(|a| a.as_str()?.strip_prefix('!'));
            done(match refused {
                Some(why) => Err(why.into()),
                None => answer.ok_or_else(|| format!("no answer to {cmd}").into()),
            })
        }
        fn cancel(&self, _: &str, _: u64) {}
        fn address(&self, _: &str) -> Result<Address, String> {
            Err("no files here".into())
        }
    }

    /// This machine and `box` each hold one session, one project and one bot.
    fn app() -> (App, Far) {
        let mut app = App::bare();
        app.answers(&answers("here"));
        let far = Far::default();
        far.0.lock().unwrap().extend(answers("box"));
        App::wire(&app).reach(Arc::new(far.clone()));
        app.hear(LOCAL, "live_state", json!({}));
        (app, far)
    }

    fn answers(at: &str) -> [(&'static str, Value); 5] {
        let cwd = format!("/{at}/repo");
        let row = session_json(at, at, AT, json!({ "cwd": cwd, "projectPath": cwd }));
        let bot = json!({ "id": at, "name": at, "path": format!("/{at}/bot"), "created": AT });
        [
            ("list_session_index_items", json!([row])),
            (
                "list_projects",
                json!([{ "path": cwd, "name": at, "lastSelected": AT }]),
            ),
            ("list_bots", json!([bot])),
            ("server_caches", json!({})),
            ("get_session_by_id", Value::Null),
        ]
    }

    fn servers(app: &mut App, more: Value) {
        app.hear(LOCAL, "servers_changed", json!([server_json("box", more)]));
    }

    fn drawn(app: &App) -> Vec<&str> {
        let rows = app.store.sessions.iter().map(|i| i.cwd.as_str());
        let projects = app.store.projects.iter().map(|p| p.path.as_str());
        rows.chain(projects)
            .chain(app.store.bots.iter().map(|b| b.path.as_str()))
            .collect()
    }

    /// What a part keeps on this device for a task, such as its browser profile
    /// and the sign-ins in it, is deleted once no list names the task.
    struct Sweeper;

    #[derive(Default)]
    struct Swept(Option<Vec<(String, bool)>>);

    impl Part for Sweeper {
        fn id(&self) -> &'static str {
            "sweeper"
        }

        fn landed(&self, read: &Read, app: &mut App, _: &mut Tx) {
            if *read == Read::Sessions && app.part_mut::<Swept>().0.is_none() {
                let remotes = app.store.servers.remotes.iter();
                let named = remotes.map(|(id, r)| (id.clone(), r.kept.is_some())).collect();
                app.part_mut::<Swept>().0 = Some(named);
            }
        }
    }

    #[test]
    fn a_saved_server_is_named_before_the_first_list_of_tasks_lands() {
        let mut app = App::with_parts(&[&Sweeper]);
        app.answers(&answers("here"));
        let saved = json!([server_json("box", json!({ "status": "connecting" }))]);
        app.name_servers(serde_json::from_value(saved).unwrap());
        app.hear(LOCAL, "live_state", json!({}));
        // Named, with nothing known of its tasks: they may not be taken for gone.
        assert_eq!(app.part_mut::<Swept>().0, Some(vec![("box".to_string(), false)]));
    }

    #[test]
    fn one_row_this_build_cant_read_costs_only_itself() {
        let (mut app, far) = app();
        servers(&mut app, json!({}));
        let row = |id: &str, more| session_json(id, id, AT, more);
        let list = json!([row("new", json!({ "status": "dreaming" })), row("ok", json!({}))]);
        far.0.lock().unwrap().insert("list_session_index_items", list);
        app.hear("box", "live_state", json!({}));
        assert!(app.store.session("ok").is_some());
        assert!(app.store.session("new").is_none());
    }

    #[test]
    fn bots_sit_where_the_reader_put_them_then_as_their_servers_are_listed() {
        let (mut app, _) = app();
        app.hear(
            LOCAL,
            "servers_changed",
            json!([server_json("a", json!({})), server_json("b", json!({}))]),
        );
        let bot = |id: &str, order: Option<i64>| json!({ "id": id, "name": id, "path": format!("/{id}"), "created": AT, "order": order });
        app.land_bots(
            "b",
            json!([qualified("b", bot("b", None)), qualified("b", bot("placed", Some(0)))]),
        );
        app.land_bots("a", json!([qualified("a", bot("a", None))]));
        let ids: Vec<_> = app.store.bots.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["placed", "here", "a", "b"]);
    }

    fn qualified(server: &str, mut bot: Value) -> Value {
        bot["path"] = json!(format!("dray://{server}{}", bot["path"].as_str().unwrap()));
        bot
    }

    #[test]
    fn a_failed_read_keeps_a_down_servers_bots_and_empties_an_older_ones() {
        let (mut app, far) = app();
        servers(&mut app, json!({}));
        app.hear("box", "live_state", json!({}));
        far.0
            .lock()
            .unwrap()
            .insert("list_bots", json!("!box is not connected"));
        app.read(Read::Bots);
        assert_eq!(app.store.bots.len(), 2);
        far.0
            .lock()
            .unwrap()
            .insert("list_bots", json!("!unknown command: list_bots"));
        app.read(Read::Bots);
        assert_eq!(app.store.bots.len(), 1);
    }

    #[test]
    fn a_remotes_settled_rows_wait_for_this_machines() {
        let (mut app, _) = app();
        servers(&mut app, json!({}));
        app.read_from("box", Read::Settled);
        assert!(app.store.settled.is_none());
        app.read_from(LOCAL, Read::Settled);
        assert_eq!(app.store.settled.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn a_task_unsettled_since_is_not_in_both_lists() {
        let (mut app, _) = app();
        app.store.settled = Some(Vec::new());
        servers(&mut app, json!({}));
        app.hear("box", "live_state", json!({}));
        assert!(
            app.store.session("box").is_some(),
            "in both answers, so live wins below"
        );
        app.store.settled = None;
        servers(&mut app, json!({ "status": "disconnected" }));
        app.read(Read::Settled);
        assert!(app.store.settled.iter().flatten().all(|i| i.session_id != "box"));
    }

    const HERE: [&str; 3] = ["/here/repo", "/here/repo", "/here/bot"];
    const BOTH: [&str; 6] = [
        "/here/repo",
        "dray://box/box/repo",
        "/here/repo",
        "dray://box/box/repo",
        "/here/bot",
        "dray://box/box/bot",
    ];

    #[test]
    fn a_servers_rows_join_stay_while_it_is_down_and_leave_when_it_is_turned_off() {
        let (mut app, _) = app();
        assert_eq!(drawn(&app), HERE);
        servers(&mut app, json!({}));
        app.hear("box", "live_state", json!({}));
        assert_eq!(drawn(&app), BOTH);
        assert_eq!(App::wire(&app).server_of_session("box"), "box");
        assert!(app.machines.servers.connected("box"));

        servers(&mut app, json!({ "status": "disconnected" }));
        assert_eq!(drawn(&app), BOTH);
        servers(&mut app, json!({ "status": "disconnected", "on": false }));
        assert_eq!(drawn(&app), HERE);
        // On again and still down: what it last said stands in.
        servers(&mut app, json!({ "status": "disconnected" }));
        assert_eq!(drawn(&app), BOTH);
        app.hear(LOCAL, "servers_changed", json!([]));
        assert_eq!(drawn(&app), HERE);
    }

    #[test]
    fn a_row_changed_since_the_last_read_is_kept_as_changed() {
        let (mut app, _) = app();
        servers(&mut app, json!({}));
        app.hear("box", "live_state", json!({}));
        app.hear(
            "box",
            "session_title",
            json!({ "sessionId": "box", "title": "Renamed", "titleLocked": true }),
        );
        servers(&mut app, json!({ "status": "disconnected", "on": false }));
        servers(&mut app, json!({ "status": "disconnected" }));
        assert_eq!(app.store.session("box").unwrap().title, "Renamed");
    }

    #[test]
    fn this_machines_word_on_a_session_clears_an_older_note() {
        let (mut app, _) = app();
        for event in ["session_changed", "live_state"] {
            App::wire(&app).note_session("here", "box");
            let row = session_json("here", "here", AT, json!({ "cwd": "/here/repo" }));
            let payload = match event {
                "live_state" => json!({ "queued": [{ "sessionId": "here", "queued": [] }] }),
                _ => row,
            };
            app.hear(LOCAL, event, payload);
            assert_eq!(App::wire(&app).server_of_session("here"), LOCAL, "{event}");
        }
    }

    #[test]
    fn one_server_reconnecting_leaves_the_others_cards_up() {
        let (mut app, _) = app();
        servers(&mut app, json!({}));
        app.hear("box", "live_state", json!({}));
        let ask = |s: &str| {
            let ask = json!({ "type": "questions_asked", "requestId": s, "toolUseId": "u", "questions": [] });
            event_json(s, s, 0, ask)
        };
        app.hear(LOCAL, "agent_event", ask("here"));
        app.hear("box", "agent_event", ask("box"));
        app.hear("box", "live_state", json!({ "asks": [], "tasks": [], "queued": [] }));
        assert!(app.store.asking("here"));
        assert!(!app.store.asking("box"));
    }

    #[test]
    fn a_down_servers_settled_rows_are_there_when_that_side_is_opened() {
        let (mut app, _) = app();
        app.store.settled = Some(Vec::new());
        servers(&mut app, json!({}));
        app.hear("box", "live_state", json!({}));
        app.store.settled = None;
        servers(&mut app, json!({ "status": "disconnected" }));
        app.store.sessions.clear();
        app.read(Read::Settled);
        let settled: Vec<_> = app.store.settled.iter().flatten().map(|i| i.cwd.as_str()).collect();
        assert_eq!(settled, ["/here/repo", "dray://box/box/repo"]);
    }
}
