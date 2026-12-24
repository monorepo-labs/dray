//! Servers behind on their own releases (`lib/serverUpdate.ts`,
//! `ServerUpdateLine.tsx` and the state behind `ServerUpdateDialog.tsx`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rune::{El, Tx, col, icon, row, text};
use serde_json::{Value, json};
use ui_base::icons::dray;
use ui_base::kit::{Button, Size, spinner};
use ui_base::{App, Reply, error_text, type_};

use crate::changelog::compare_versions;
use crate::host::{after, host};
use crate::updater::{self, Channel};

/// The CLI release each newer server feature first shipped in, so the app can
/// ask for an update before the reader meets `unknown command`. The notes on
/// each are in `serverUpdate.ts`.
pub mod since {
    pub const SIGN_IN: &str = "0.23.0";
    pub const MOVE_BOT: &str = "0.23.0";
    pub const BOAT: &str = "0.24.0";
    pub const BOT_TASKS: &str = "0.24.0";
    pub const BOAT_RELAY: &str = "0.27.0";
    pub const BOAT_UPKEEP: &str = "0.27.0";
    pub const BOAT_WARM: &str = "0.28.0";
    pub const SANDBOXES: &str = "0.30.0";
    pub const SANDBOX_ACCOUNTS: &str = "0.30.2";
    pub const OMP: &str = "0.35.0";
    pub const AGENT_UPKEEP: &str = "0.35.4";
}

/// This machine's own server.
pub const LOCAL: &str = "local";

/// What these screens read of a server. The `machines` part keeps the real
/// list; until it does, this is its stand-in and holds nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub release: Option<String>,
    pub connected: bool,
    pub restarting: bool,
}

type Then = Arc<dyn Fn(&mut App, &mut Tx) + Send + Sync>;

#[derive(Default)]
struct Servers {
    list: Vec<Server>,
    updating: HashMap<String, Update>,
    behind: Option<Behind>,
    /// Counts rounds of updates, so one's deadline never ends the next.
    round: u64,
}

/// One server's Update button, since it was pressed.
#[derive(Clone, Default)]
struct Update {
    /// The release it ran when Update was pressed; another one back is done.
    from: Option<Option<String>>,
    said: Option<String>,
    then: Option<Then>,
}

impl Update {
    fn done(&self, server: Option<&Server>) -> bool {
        let (Some(from), Some(s)) = (&self.from, server) else {
            return false;
        };
        s.connected && !s.restarting && s.release != *from
    }
}

fn servers(app: &App) -> Option<&Servers> {
    app.part()
}

/// Takes the server list as it now stands, and tells whoever waited on one that
/// is back on a new release.
pub fn set_servers(app: &mut App, list: Vec<Server>, tx: &mut Tx) {
    let held = app.part_mut::<Servers>();
    held.list = list;
    let mut ready = Vec::new();
    for (id, update) in &mut held.updating {
        if update.done(held.list.iter().find(|s| s.id == *id)) {
            ready.extend(update.then.take());
        }
    }
    ready.iter().for_each(|then| then(app, tx));
}

/// `serverName`: This Mac, or what the reader called it.
pub fn server_name(app: &App, id: &str) -> String {
    if id == LOCAL {
        let machine = if cfg!(target_os = "macos") { "Mac" } else { "machine" };
        return format!("This {machine}");
    }
    let known = servers(app).and_then(|s| s.list.iter().find(|s| s.id == id));
    known.map_or_else(|| id.into(), |s| s.name.clone())
}

/// Whether `server` says it runs a release older than `since`. One that has said
/// none, this machine's or a dev build, never is.
pub fn older_than(server: Option<&Server>, since: &str) -> bool {
    let release = server.filter(|s| s.id != LOCAL).and_then(|s| s.release.as_deref());
    release.is_some_and(|r| !r.is_empty() && compare_versions(r, since).is_lt())
}

/// [`older_than`] by id, off the server list.
pub fn server_older_than(app: &App, id: &str, since: &str) -> bool {
    older_than(servers(app).and_then(|s| s.list.iter().find(|s| s.id == id)), since)
}

/// Why a call to a server failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// It answered `unknown command`: it predates the call.
    TooOld(String),
    Said(String),
}

/// `invokeNewer`: a reply to a command older servers lack, with their `unknown
/// command` read as the server needing an update.
pub fn newer(server: &str, reply: Reply) -> Result<Value, Failure> {
    reply.map_err(|e| match error_text(&e) {
        e if e.contains("unknown command") => Failure::TooOld(server.into()),
        e => Failure::Said(e),
    })
}

/// The one line a failure reads as where nothing can be pressed.
pub fn failure_text(app: &App, failure: &Failure) -> String {
    match failure {
        Failure::TooOld(server) => format!("{} needs an update", server_name(app, server)),
        Failure::Said(e) => e.clone(),
    }
}

/// Asks `server` to update itself: `"restarting"`, or `"current"` where its
/// channel has nothing newer.
fn update_server(app: &mut App, server: &str, land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static) {
    let live = async { Err("This build reaches no other server yet".into()) };
    host(app, "update_server", json!({ "server": server }), live, land);
}

fn press_update(app: &mut App, server: &str, then: Option<Then>) {
    let held = app.part_mut::<Servers>();
    let release = held
        .list
        .iter()
        .find(|s| s.id == server)
        .and_then(|s| s.release.clone());
    let started = Update {
        from: Some(release),
        said: None,
        then,
    };
    held.updating.insert(server.into(), started);
    let id = server.to_string();
    update_server(app, server, move |app, reply, _| {
        let said = match reply {
            Ok(answer) if answer != "current" => return,
            Ok(_) => "No newer release yet".into(),
            Err(e) => error_text(&e),
        };
        let said = Some(said);
        let ended = Update {
            said,
            ..Update::default()
        };
        if let Some(update) = app.part_mut::<Servers>().updating.get_mut(&id) {
            *update = ended;
        }
    });
}

/// "<Server> needs an update", with Update on a remote server: it updates in
/// place and the app reconnects to the new release. This machine's updates with
/// the app, so it gets the line alone. `on_updated` runs once the new release is
/// up, so the call that asked can go again.
pub fn server_update_line(app: &App, server: &str, on_updated: Option<Then>) -> El {
    let look = app.look();
    let held = servers(app);
    let info = held.and_then(|h| h.list.iter().find(|s| s.id == server));
    let update = held.and_then(|h| h.updating.get(server)).cloned().unwrap_or_default();
    let (updating, done) = (update.from.is_some(), update.done(info));
    let state = if done { "is up to date" } else { "needs an update" };
    let words = text(format!("{} {state}", server_name(app, server)))
        .font(type_::UI)
        .color(look.c.foreground);
    let mut line = row()
        .min_h(32.0)
        .items_center()
        .gap(8.0)
        .child(words.wrap().grow(1.0).min_w(0.0));
    if server != LOCAL && done {
        line = line.child(icon(&dray::CHECK, 16.0).color(look.var("--accent-add")));
    } else if server != LOCAL {
        let id = server.to_string();
        let label = if updating { "Updating…" } else { "Update" };
        let mut button = Button::new(format!("server-update/{server}"))
            .label(label)
            .size(Size::Sm)
            .disabled(updating || !info.is_some_and(|s| s.connected));
        if updating {
            button = button.leading(spinner(14.0, look.c.button_primary_foreground));
        }
        line = line.child(
            button
                .build(look)
                .on_press(move |app: &mut App| press_update(app, &id, on_updated.clone())),
        );
    }
    let said = update
        .said
        .map(|said| text(said).font(type_::XS).color(look.c.muted_foreground).wrap());
    let id = server.to_string();
    col()
        .key(format!("server-update-line/{server}"))
        .w_full()
        .gap(4.0)
        .child(line)
        .children(said)
        .on_unmount(move |app: &mut App, _: &mut Tx| forget(app, &id))
}

/// The line went, and what it was told goes with it: the server may be asked
/// for a newer release still, and nobody waits on the call that asked.
fn forget(app: &mut App, server: &str) {
    app.part_mut::<Servers>().updating.remove(server);
}

/// A failed call's line: a server too old for it asks for an update, anything
/// else reads as itself.
pub fn failure_line(app: &App, failure: &Failure, on_updated: Option<Then>) -> El {
    match failure {
        Failure::TooOld(server) => server_update_line(app, server, on_updated),
        Failure::Said(e) => text(e.clone()).font(type_::UI).color(app.look().c.destructive).wrap(),
    }
}

/// How long an install waits on servers updating. Each carries on either way;
/// this only bounds how long the reader watches a spinner.
const SERVER_WAIT: Duration = Duration::from_millis(120_000);

/// Restart to update was pressed with servers behind too, and is asking about them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Behind {
    pub servers: Vec<String>,
    pub updating: bool,
    /// Each server whose update failed, said before the restart takes the
    /// question away.
    pub failed: Vec<String>,
    /// What each one answered, in the order asked.
    answers: Vec<Option<Reply>>,
}

/// The open question, if there is one.
pub fn behind(app: &App) -> Option<&Behind> {
    servers(app)?.behind.as_ref()
}

/// Closes the question without restarting. Nothing closes it mid-update.
pub fn close_behind(app: &mut App) {
    let open = &mut app.part_mut::<Servers>().behind;
    if open.as_ref().is_some_and(|b| !b.updating) {
        *open = None;
    }
}

/// Restart to update, asking first about the servers with a newer release on
/// their own channel. With none it is the install, straight away.
pub fn request_install(app: &mut App) {
    let beta = updater::channel(app) == Channel::Beta;
    // No server but this machine's own until `machines` adds them.
    let none = async { Ok(json!([])) };
    host(
        app,
        "servers_behind",
        json!({ "beta": beta }),
        none,
        |app, reply, tx| {
            let ids: Vec<String> = reply
                .ok()
                .and_then(|r| serde_json::from_value(r).ok())
                .unwrap_or_default();
            if ids.is_empty() {
                return updater::install(app, tx);
            }
            tx.animated();
            app.part_mut::<Servers>().behind = Some(Behind {
                servers: ids,
                ..Behind::default()
            });
        },
    );
}

/// App only, or Restart anyway.
pub fn restart(app: &mut App, tx: &mut Tx) {
    app.part_mut::<Servers>().behind = None;
    updater::install(app, tx);
}

/// Updates every server that is behind, then restarts, unless one failed.
pub fn update_all(app: &mut App) {
    let held = app.part_mut::<Servers>();
    let Some(asked) = held.behind.as_mut() else { return };
    held.round += 1;
    let round = held.round;
    asked.updating = true;
    asked.answers = vec![None; asked.servers.len()];
    for (i, server) in asked.servers.clone().into_iter().enumerate() {
        update_server(app, &server, move |app, reply, tx| {
            let Some(behind) = app.part_mut::<Servers>().behind.as_mut().filter(|b| b.updating) else {
                return;
            };
            behind.answers[i] = Some(reply);
            if behind.answers.iter().all(Option::is_some) {
                settle(app, tx);
            }
        });
    }
    after(app, SERVER_WAIT, move |app, tx| {
        let waiting = behind(app).is_some_and(|b| b.updating);
        if waiting && servers(app).is_some_and(|s| s.round == round) {
            restart(app, tx);
        }
    });
}

fn settle(app: &mut App, tx: &mut Tx) {
    let Some(asked) = behind(app).cloned() else { return };
    let failed: Vec<_> = asked
        .servers
        .iter()
        .zip(&asked.answers)
        .filter_map(|(id, answer)| {
            let e = answer.as_ref()?.as_ref().err()?;
            Some(format!("{}: {}", server_name(app, id), error_text(e)))
        })
        .collect();
    if failed.is_empty() {
        return restart(app, tx);
    }
    if let Some(behind) = &mut app.part_mut::<Servers>().behind {
        behind.updating = false;
        behind.failed = failed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::ManualCheck;

    fn vps(release: Option<&str>) -> Server {
        Server {
            id: "vps".into(),
            name: "VPS".into(),
            release: release.map(str::to_string),
            connected: true,
            restarting: false,
        }
    }

    #[test]
    fn holds_a_server_to_the_release_a_feature_shipped_in() {
        let old = |r| older_than(Some(&vps(Some(r))), since::BOAT);
        assert!(old("0.22.1"));
        assert!(!old("0.24.0"));
        assert!(!old("0.25.0-beta.1"));
        assert!(old("0.24.0-beta.2"));
    }

    #[test]
    fn refuses_providers_to_the_release_that_shipped_without_them() {
        assert!(older_than(Some(&vps(Some("0.29.0"))), since::SANDBOXES));
        assert!(!older_than(Some(&vps(Some("0.30.0"))), since::SANDBOXES));
    }

    #[test]
    fn never_asks_a_server_that_has_said_no_release() {
        assert!(!older_than(Some(&vps(None)), since::BOAT));
        let local = Server {
            id: LOCAL.into(),
            ..vps(Some("0.1.0"))
        };
        assert!(!older_than(Some(&local), since::BOAT));
        assert!(!older_than(None, since::BOAT));
    }

    #[test]
    fn reads_unknown_command_as_the_server_needing_an_update() {
        let mut app = App::bare();
        set_servers(&mut app, vec![vps(None)], &mut Tx::default());
        let failure = newer("vps", Err("unknown command boat_connect".into())).unwrap_err();
        assert_eq!(failure, Failure::TooOld("vps".into()));
        assert_eq!(failure_text(&app, &failure), "VPS needs an update");
    }

    #[test]
    fn a_line_shown_again_starts_over() {
        let mut app = App::bare();
        app.answers(&[("update_server", json!("restarting"))]);
        set_servers(&mut app, vec![vps(Some("0.22.0"))], &mut Tx::default());
        press_update(&mut app, "vps", None);
        assert!(servers(&app).unwrap().updating["vps"].from.is_some());
        forget(&mut app, "vps");
        assert!(servers(&app).unwrap().updating.is_empty());
    }

    #[test]
    fn passes_any_other_failure_through() {
        let failure = newer("vps", Err("Boat refused the key".into())).unwrap_err();
        assert_eq!(failure, Failure::Said("Boat refused the key".into()));
    }

    #[test]
    fn an_update_is_done_once_the_server_is_back_on_another_release() {
        #[derive(Default)]
        struct Again(u32);
        let mut app = App::bare();
        let tx = &mut Tx::default();
        app.answers(&[("update_server", json!("restarting"))]);
        set_servers(&mut app, vec![vps(Some("0.30.0"))], tx);
        press_update(&mut app, "vps", Some(Arc::new(|app, _| app.part_mut::<Again>().0 += 1)));

        let away = Server {
            connected: false,
            ..vps(Some("0.31.0"))
        };
        set_servers(&mut app, vec![away], tx);
        assert_eq!(app.part_mut::<Again>().0, 0);
        set_servers(&mut app, vec![vps(Some("0.31.0"))], tx);
        set_servers(&mut app, vec![vps(Some("0.31.0"))], tx);
        assert_eq!(app.part_mut::<Again>().0, 1, "once per update");
    }

    #[test]
    fn a_server_with_nothing_newer_says_so() {
        let mut app = App::bare();
        app.answers(&[("update_server", json!("current"))]);
        press_update(&mut app, "vps", None);
        let update = &servers(&app).unwrap().updating["vps"];
        assert_eq!(update.said.as_deref(), Some("No newer release yet"));
        assert!(update.from.is_none());
    }

    #[test]
    fn with_no_server_behind_restart_installs_straight_away() {
        for answers in [vec![("servers_behind", json!([]))], vec![]] {
            let mut app = App::bare();
            app.answers(&answers);
            request_install(&mut app);
            assert_eq!(behind(&app), None);
            assert_eq!(updater::state(&app).manual, ManualCheck::InstallFailed);
        }
    }

    #[test]
    fn a_server_that_could_not_update_is_named_before_the_restart() {
        let mut app = App::bare();
        app.answers(&[("servers_behind", json!(["vps", "ci"]))]);
        set_servers(&mut app, vec![vps(None)], &mut Tx::default());
        request_install(&mut app);
        assert_eq!(behind(&app).unwrap().servers, ["vps", "ci"]);
        update_all(&mut app);
        let asked = behind(&app).unwrap();
        assert!(!asked.updating);
        assert_eq!(asked.failed[0], "VPS: no fixture for `update_server`");
        assert_eq!(updater::state(&app).manual, ManualCheck::Idle, "not restarted yet");
        restart(&mut app, &mut Tx::default());
        assert_eq!(behind(&app), None);
        assert_eq!(updater::state(&app).manual, ManualCheck::InstallFailed);
    }

    #[test]
    fn servers_that_all_updated_go_on_to_the_restart() {
        let mut app = App::bare();
        app.answers(&[
            ("servers_behind", json!(["vps", "ci"])),
            ("update_server", json!("restarting")),
        ]);
        request_install(&mut app);
        update_all(&mut app);
        assert_eq!(behind(&app), None);
        assert_eq!(updater::state(&app).manual, ManualCheck::InstallFailed);
    }
}
