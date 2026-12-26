//! The state behind `ServerUpdateDialog.tsx`: servers behind on their own
//! releases. The list itself is `ui_base::cloud`'s.

use std::time::Duration;

use rune::Tx;
use serde_json::json;
use ui_base::App;
use ui_base::cloud::Error;

use crate::updater::{self, Channel};

#[derive(Default)]
struct Servers {
    behind: Option<Behind>,
    /// Counts rounds of updates, so one's deadline never ends the next.
    round: u64,
}

fn servers(app: &App) -> Option<&Servers> {
    app.part()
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
    if updater::installing(app) {
        return;
    }
    let beta = updater::channel(app) == Channel::Beta;
    app.call("servers_behind", json!({ "beta": beta }), |app, reply, tx| {
        if updater::installing(app) {
            return;
        }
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
    });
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
            answered(app, round, i, reply, tx);
        });
    }
    app.after(SERVER_WAIT, move |app, tx| {
        let waiting = behind(app).is_some_and(|b| b.updating);
        if waiting && servers(app).is_some_and(|s| s.round == round) {
            restart(app, tx);
        }
    });
}

/// The `i`th server of `round` answered. One slower than the deadline can answer
/// into a later round, whose servers are others.
fn answered(app: &mut App, round: u64, i: usize, reply: Result<String, Error>, tx: &mut Tx) {
    let held = app.part_mut::<Servers>();
    if held.round != round {
        return;
    }
    let Some(behind) = held.behind.as_mut().filter(|b| b.updating) else {
        return;
    };
    behind.answers[i] = Some(reply);
    if behind.answers.iter().all(Option::is_some) {
        settle(app, tx);
    }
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
    use ui_base::ManualCheck;
    use ui_base::cloud::Server;

    use super::*;

    #[test]
    fn with_no_server_behind_restart_installs_straight_away() {
        for answers in [vec![("servers_behind", json!([]))], vec![]] {
            let mut app = App::bare();
            app.answers(&answers);
            request_install(&mut app);
            assert_eq!(behind(&app), None);
            assert_eq!(updater::state(&app).manual, ManualCheck::InstallFailed);
            assert!(!updater::installing(&app), "a failed one can be tried again");
        }
    }

    #[test]
    fn a_second_restart_asks_nothing_over_an_install_under_way() {
        let mut app = App::bare();
        app.replies(&[
            ("servers_behind", Ok(json!(["vps"]))),
            ("install_update", ui_base::snapshot::WAITING),
        ]);
        request_install(&mut app);
        assert!(behind(&app).is_some());
        restart(&mut app, &mut Tx::default());
        assert!(updater::installing(&app));
        request_install(&mut app);
        assert_eq!(behind(&app), None);
    }

    #[test]
    fn a_server_that_could_not_update_is_named_before_the_restart() {
        let mut app = App::bare();
        app.answers(&[("servers_behind", json!(["vps", "ci"]))]);
        app.cloud.set_servers(vec![Server {
            id: "vps".into(),
            name: "VPS".into(),
            ..Server::default()
        }]);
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

    #[test]
    fn an_answer_later_than_the_deadline_counts_for_no_later_round() {
        let mut app = App::bare();
        *app.part_mut::<Servers>() = Servers {
            behind: Some(Behind {
                servers: vec!["ci".into()],
                updating: true,
                answers: vec![None],
                ..Behind::default()
            }),
            round: 2,
        };
        let tx = &mut Tx::default();
        answered(&mut app, 1, 0, Ok("restarting".into()), tx);
        answered(&mut app, 1, 1, Ok("restarting".into()), tx);
        assert_eq!(behind(&app).unwrap().answers, [None]);
        answered(&mut app, 2, 0, Ok("restarting".into()), tx);
        assert_eq!(behind(&app), None);
    }
}
