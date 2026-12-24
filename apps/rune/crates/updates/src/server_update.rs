//! Servers behind on their own releases (`ServerUpdateLine.tsx` and the state
//! behind `ServerUpdateDialog.tsx`). The list itself is `ui_base::cloud`'s.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rune::{El, Tx, col, icon, row, text};
use serde_json::json;
use ui_base::cloud::{Error, LOCAL, Server, ServerStatus};
use ui_base::icons::dray;
use ui_base::kit::{Button, Size, spinner};
use ui_base::{App, type_};

use crate::host::{after, host};
use crate::updater::{self, Channel};

type Then = Arc<dyn Fn(&mut App, &mut Tx) + Send + Sync>;

#[derive(Default)]
struct Servers {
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
        s.status == ServerStatus::Connected && !s.restarting && s.release != *from
    }
}

fn servers(app: &App) -> Option<&Servers> {
    app.part()
}

fn press_update(app: &mut App, server: &str, then: Option<Then>) {
    let release = app.cloud.server(server).and_then(|s| s.release);
    let started = Update {
        from: Some(release),
        said: None,
        then,
    };
    app.part_mut::<Servers>().updating.insert(server.into(), started);
    let id = server.to_string();
    app.wait(app.cloud.update_server(server), move |app, reply, _| {
        let said = match reply {
            Ok(answer) if answer != "current" => return,
            Ok(_) => "No newer release yet".into(),
            Err(e) => e.text,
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
    let info = app.cloud.server(server);
    let update = servers(app).and_then(|h| h.updating.get(server));
    let update = update.cloned().unwrap_or_default();
    let (updating, done) = (update.from.is_some(), update.done(info.as_ref()));
    let state = if done { "is up to date" } else { "needs an update" };
    let words = text(format!("{} {state}", app.cloud.server_name(server)))
        .font(type_::UI)
        .color(look.c.foreground);
    let mut line = row()
        .min_h(32.0)
        .items_center()
        .gap(8.0)
        .child(words.wrap().grow(1.0).min_w(0.0));
    if server != LOCAL && done {
        let id = server.to_string();
        let check = icon(&dray::CHECK, 16.0).color(look.var("--accent-add"));
        line = line.child(check.on_mount(move |app: &mut App, tx: &mut Tx| updated(app, &id, tx)));
    } else if server != LOCAL {
        let id = server.to_string();
        let label = if updating { "Updating…" } else { "Update" };
        let mut button = Button::new(format!("server-update/{server}"))
            .label(label)
            .size(Size::Sm)
            .disabled(updating || !app.cloud.server_connected(server));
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

/// `server` is back on a new release, so whoever waited on it goes on. Once.
fn updated(app: &mut App, server: &str, tx: &mut Tx) {
    let update = app.part_mut::<Servers>().updating.get_mut(server);
    if let Some(then) = update.and_then(|u| u.then.take()) {
        then(app, tx);
    }
}

/// The line went, and what it was told goes with it: the server may be asked
/// for a newer release still, and nobody waits on the call that asked.
fn forget(app: &mut App, server: &str) {
    app.part_mut::<Servers>().updating.remove(server);
}

/// A failed call's line: a server too old for it asks for an update, anything
/// else reads as itself.
pub fn failure_line(app: &App, failure: &Error, on_updated: Option<Then>) -> El {
    match &failure.too_old {
        Some(server) => server_update_line(app, server, on_updated),
        None => text(failure.text.clone())
            .font(type_::UI)
            .color(app.look().c.destructive)
            .wrap(),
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
    answers: Vec<Option<Result<String, Error>>>,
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
        app.wait(app.cloud.update_server(&server), move |app, reply, tx| {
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
            Some(format!("{}: {e}", app.cloud.server_name(id)))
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
            status: ServerStatus::Connected,
            ..Server::default()
        }
    }

    #[test]
    fn a_line_shown_again_starts_over() {
        let mut app = App::bare();
        app.answers(&[("update_server", json!("restarting"))]);
        app.cloud.set_servers(vec![vps(Some("0.22.0"))]);
        press_update(&mut app, "vps", None);
        assert!(servers(&app).unwrap().updating["vps"].from.is_some());
        forget(&mut app, "vps");
        assert!(servers(&app).unwrap().updating.is_empty());
    }

    #[test]
    fn an_update_is_done_once_the_server_is_back_on_another_release() {
        #[derive(Default)]
        struct Again(u32);
        let mut app = App::bare();
        let tx = &mut Tx::default();
        app.answers(&[("update_server", json!("restarting"))]);
        app.cloud.set_servers(vec![vps(Some("0.30.0"))]);
        press_update(&mut app, "vps", Some(Arc::new(|app, _| app.part_mut::<Again>().0 += 1)));

        let away = Server {
            status: ServerStatus::Disconnected,
            ..vps(Some("0.31.0"))
        };
        let done = |app: &App| servers(app).unwrap().updating["vps"].done(app.cloud.server("vps").as_ref());
        app.cloud.set_servers(vec![away]);
        assert!(!done(&app));
        app.cloud.set_servers(vec![vps(Some("0.31.0"))]);
        assert!(done(&app));
        updated(&mut app, "vps", tx);
        updated(&mut app, "vps", tx);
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
        app.cloud.set_servers(vec![vps(None)]);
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
