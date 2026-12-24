//! The app's own updates (`hooks/useUpdater.ts`): when to check, what was
//! found, and what a check or an install the reader asked for came to.
//!
//! No Rune build of Dray is published yet, so nothing here downloads or
//! installs: a check only compares versions. Whatever does the installing
//! reports through [`report`], and everything drawn already follows it.

use std::time::Duration;

use dray_core::releases;
use dray_core::store::SessionStatus;
use rune::Tx;
use serde_json::{Value, json};
use ui_base::store::time::now_millis;
use ui_base::{App, Reply, error_text};

use crate::changelog::{APP_VERSION, compare_versions};
use crate::host::{after, host};
use crate::server_update;

const HOURLY: Duration = Duration::from_secs(60 * 60);
/// Coming back to the window is when an update is most worth finding, but
/// flicking between apps must not turn into a check per switch.
const FOCUS_GAP_MS: i64 = 15 * 60 * 1000;
/// How long "Up to date" stays.
const VERDICT: Duration = Duration::from_millis(4000);
const CHANNEL: &str = "ade.updateChannel";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    #[default]
    Stable,
    Beta,
}

impl Channel {
    pub fn id(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        }
    }
}

/// An update on its way or waiting for a restart.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateStatus {
    Downloading { version: String, percent: Option<u8> },
    Ready { version: String, notes: Option<String> },
}

/// What something the reader asked for is doing. A scheduled check has no such
/// state: nobody asked it, so it stays silent unless it found something. The
/// two install failures stay up, since both leave the reader something to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ManualCheck {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Failed,
    InstallFailed,
    RelaunchFailed,
}

/// Read by the sidebar's row and by Settings', which draw the same verdicts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Updater {
    pub status: Option<UpdateStatus>,
    pub manual: ManualCheck,
    in_flight: bool,
    /// When the last check started, failed ones included: offline, a check per
    /// window switch would only fail again sooner.
    last_check: Option<i64>,
    /// Counts what `manual` has been, so a verdict's timer clears only its own.
    said: u64,
}

/// What a failed install has to say. The first names a swap that did not
/// complete, so the button beside it is the cure; the second an update that
/// landed and did not come up.
pub fn update_failure(manual: ManualCheck) -> Option<&'static str> {
    match manual {
        ManualCheck::InstallFailed => Some("Couldn't install the update."),
        ManualCheck::RelaunchFailed => Some("Update installed. Quit and open Dray again."),
        _ => None,
    }
}

/// Whether regaining focus should check again. `None` is no check yet.
pub fn due_on_focus(last_check: Option<i64>, now: i64) -> bool {
    last_check.is_none_or(|at| now - at > FOCUS_GAP_MS)
}

/// Whether Restart to update must wait: a turn on this machine's own server. The
/// turn alone, never background tasks, since a dev server never ends.
pub fn local_turn_running<'a>(mut sessions: impl Iterator<Item = (SessionStatus, &'a str)>) -> bool {
    sessions.any(|(status, server)| status == SessionStatus::InProgress && server == server_update::LOCAL)
}

/// What a failed check leaves on screen: a download cut off part way goes, an
/// update already downloaded stays on offer.
pub fn after_failed_check(status: Option<UpdateStatus>) -> Option<UpdateStatus> {
    status.filter(|s| !matches!(s, UpdateStatus::Downloading { .. }))
}

/// The updater as the screens read it.
pub fn state(app: &App) -> Updater {
    app.part::<Updater>().cloned().unwrap_or_default()
}

pub fn channel(app: &App) -> Channel {
    match app.prefs.str(CHANNEL) {
        Some("beta") => Channel::Beta,
        _ => Channel::Stable,
    }
}

/// Moves to `channel` and checks it at once, or once the check in flight lands.
pub fn set_channel(app: &mut App, channel: Channel) {
    app.prefs.set(CHANNEL, channel.id());
    check(app, false);
}

/// [`local_turn_running`] over every session held. All of them are on this
/// machine's server until the `machines` part adds others.
pub fn blocked(app: &App) -> bool {
    let store = &app.store;
    let sessions = store.sessions.iter().chain(store.settled.iter().flatten());
    local_turn_running(sessions.map(|s| (store.status_of(&s.session_id), server_update::LOCAL)))
}

/// The launch check, and one an hour from then on.
pub fn start(app: &mut App) {
    check(app, false);
    hourly(app);
}

fn hourly(app: &App) {
    after(app, HOURLY, |app, _| {
        check(app, false);
        hourly(app);
    });
}

/// The window came back to the reader.
pub fn focused(app: &mut App) {
    if due_on_focus(app.part_mut::<Updater>().last_check, now_millis()) {
        check(app, false);
    }
}

/// What an installer says as it goes.
pub fn report(app: &mut App, status: UpdateStatus) {
    app.part_mut::<Updater>().status = Some(status);
}

fn say(app: &mut App, manual: ManualCheck) {
    let updater = app.part_mut::<Updater>();
    updater.manual = manual;
    updater.said += 1;
    let said = updater.said;
    if matches!(manual, ManualCheck::UpToDate | ManualCheck::Failed) {
        after(app, VERDICT, move |app, _| {
            let updater = app.part_mut::<Updater>();
            if updater.said == said {
                updater.manual = ManualCheck::Idle;
            }
        });
    }
}

/// Looks for a newer release. `by_hand` answers either way, as the menu item and
/// Settings' button must; one check runs at a time, and a second is ignored.
pub fn check(app: &mut App, by_hand: bool) {
    let used = channel(app);
    let updater = app.part_mut::<Updater>();
    if std::mem::replace(&mut updater.in_flight, true) {
        return;
    }
    updater.last_check = Some(now_millis());
    if by_hand {
        say(app, ManualCheck::Checking);
    }
    let args = json!({ "channel": used.id() });
    host(app, "check_update", args, newest(used), move |app, reply, _| {
        let updater = app.part_mut::<Updater>();
        updater.in_flight = false;
        let verdict = match reply {
            Ok(_) if updater.status.is_some() => ManualCheck::Idle,
            Ok(_) => ManualCheck::UpToDate,
            Err(e) => {
                log::warn!("update check: {}", error_text(&e));
                updater.status = after_failed_check(updater.status.take());
                ManualCheck::Failed
            }
        };
        if by_hand {
            say(app, verdict);
        }
        // A channel picked while this was out was refused above, and what just
        // landed answers for the other one.
        if channel(app) != used {
            check(app, false);
        }
    });
}

/// An error where a newer release is out: this build can't fetch it, and "Up to
/// date" would be untrue.
async fn newest(channel: Channel) -> Reply {
    let (releases, failed) = releases::read().await;
    match (releases.newest(channel == Channel::Beta, true), failed) {
        (None, Some(e)) => Err(e.into()),
        (Some(out), _) if compare_versions(&out.to_string(), &APP_VERSION).is_gt() => {
            Err(format!("Dray {out} is out, and this build can't update itself").into())
        }
        _ => Ok(Value::Null),
    }
}

/// Swaps in the update and starts it. Returns only where that failed.
pub fn install(app: &mut App, _: &mut Tx) {
    say(app, ManualCheck::Idle);
    let failed = async { Err(json!({ "stage": "install", "message": "This build can't update itself" })) };
    host(app, "install_update", json!({}), failed, |app, reply, _| {
        let Err(e) = reply else { return };
        log::warn!("update install: {}", error_text(&e));
        // Off the error's own tag, never its words. An unshaped one reads as the
        // safe half: claiming a swap that never happened costs a pointless quit.
        say(
            app,
            match e["stage"].as_str() {
                Some("relaunch") => ManualCheck::RelaunchFailed,
                _ => ManualCheck::InstallFailed,
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60 * 1000;

    #[test]
    fn focus_checks_when_nothing_has_checked_yet() {
        assert!(due_on_focus(None, 0));
    }

    #[test]
    fn focus_waits_out_the_first_15_minutes_after_a_check() {
        assert!(!due_on_focus(Some(0), MIN));
        assert!(!due_on_focus(Some(0), 15 * MIN));
    }

    #[test]
    fn focus_checks_once_more_than_15_minutes_have_passed() {
        assert!(due_on_focus(Some(0), 15 * MIN + 1));
    }

    fn downloading() -> UpdateStatus {
        UpdateStatus::Downloading {
            version: "0.53.0".into(),
            percent: Some(43),
        }
    }

    fn ready() -> UpdateStatus {
        UpdateStatus::Ready {
            version: "0.53.0".into(),
            notes: None,
        }
    }

    #[test]
    fn a_failed_check_takes_down_the_bar_of_a_download_that_was_cut_off() {
        assert_eq!(after_failed_check(Some(downloading())), None);
    }

    #[test]
    fn a_failed_check_keeps_an_update_already_downloaded() {
        assert_eq!(after_failed_check(Some(ready())), Some(ready()));
        assert_eq!(after_failed_check(None), None);
    }

    #[test]
    fn waits_on_a_turn_running_on_this_machine() {
        let sessions = [(SessionStatus::InProgress, "local"), (SessionStatus::Idle, "vps")];
        assert!(local_turn_running(sessions.into_iter()));
    }

    #[test]
    fn never_waits_on_a_turn_on_a_remote_server_or_sandbox() {
        let sessions = [
            (SessionStatus::InProgress, "vps"),
            (SessionStatus::InProgress, "boat:sbx"),
            (SessionStatus::Completed, "local"),
        ];
        assert!(!local_turn_running(sessions.into_iter()));
    }

    fn answering(answers: &[(&str, Value)]) -> App {
        let mut app = App::bare();
        app.answers(answers);
        app
    }

    #[test]
    fn a_scheduled_check_says_nothing_whatever_came_of_it() {
        for answers in [vec![("check_update", Value::Null)], vec![]] {
            let mut app = answering(&answers);
            check(&mut app, false);
            assert_eq!(state(&app).manual, ManualCheck::Idle);
        }
    }

    #[test]
    fn a_check_by_hand_is_answered_either_way() {
        let mut app = answering(&[("check_update", Value::Null)]);
        check(&mut app, true);
        assert_eq!(state(&app).manual, ManualCheck::UpToDate);
        report(&mut app, ready());
        check(&mut app, true);
        assert_eq!(state(&app).manual, ManualCheck::Idle, "the offer is the answer");

        let mut app = answering(&[]);
        check(&mut app, true);
        assert_eq!(state(&app).manual, ManualCheck::Failed);
    }

    #[test]
    fn an_install_says_which_half_failed() {
        let mut app = answering(&[]);
        install(&mut app, &mut Tx::default());
        assert_eq!(state(&app).manual, ManualCheck::InstallFailed);
        install(&mut app, &mut Tx::default());
        assert_eq!(state(&app).manual, ManualCheck::InstallFailed);
    }

    #[test]
    fn a_turn_running_holds_the_restart() {
        let mut app = App::bare();
        assert!(!blocked(&app));
        ui_base::fixture::world(&mut app);
        assert!(blocked(&app));
    }
}
