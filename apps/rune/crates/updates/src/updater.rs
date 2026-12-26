//! The app's own updates (`hooks/useUpdater.ts`): when to check, what was
//! found, and what a check or an install the reader asked for came to.
//!
//! The fetching and the installing are `packaging/updater`'s, which answers
//! `check_update` and `install_update` and says how it goes through [`report`].

use std::time::Duration;

use dray_core::store::SessionStatus;
use rune::Tx;
use serde_json::json;
use ui_base::cloud::LOCAL;
use ui_base::store::time::now_millis;
use ui_base::{App, ManualCheck, UpdateStatus, Updater, error_text};

const HOURLY: Duration = Duration::from_secs(60 * 60);
/// Coming back to the window is when an update is most worth finding, but
/// flicking between apps must not turn into a check per switch.
const FOCUS_GAP_MS: i64 = 15 * 60 * 1000;
/// How long "Up to date" stays.
const VERDICT: Duration = Duration::from_millis(4000);
/// The preference the reader's channel is kept under.
pub const CHANNEL: &str = "ade.updateChannel";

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

    /// Stable for any word but Beta's.
    pub fn from_id(id: &str) -> Channel {
        if id == Channel::Beta.id() {
            Channel::Beta
        } else {
            Channel::Stable
        }
    }
}

/// What [`Updater`]'s readers have no use for.
#[derive(Default)]
struct Checks {
    in_flight: bool,
    /// An install is under way.
    installing: bool,
    /// When the last check started, failed ones included: offline, a check per
    /// window switch would only fail again sooner.
    last_check: Option<i64>,
    /// The channel that check asked, and so the one an update on offer is from.
    asked: Option<Channel>,
    /// Counts what [`Updater::manual`] has been, so a verdict's timer clears only its own.
    said: u64,
}

/// Whether regaining focus should check again. `None` is no check yet.
pub fn due_on_focus(last_check: Option<i64>, now: i64) -> bool {
    last_check.is_none_or(|at| now - at > FOCUS_GAP_MS)
}

/// Whether Restart to update must wait: a turn on this machine's own server. The
/// turn alone, never background tasks, since a dev server never ends.
pub fn local_turn_running<'a>(mut sessions: impl Iterator<Item = (SessionStatus, &'a str)>) -> bool {
    sessions.any(|(status, server)| status == SessionStatus::InProgress && server == LOCAL)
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
    Channel::from_id(app.prefs.str(CHANNEL).unwrap_or_default())
}

/// [`local_turn_running`] over every session held.
pub fn blocked(app: &App) -> bool {
    let store = &app.store;
    let sessions = store.sessions.iter().chain(store.settled.iter().flatten());
    local_turn_running(sessions.map(|s| (store.status(s), store.server_of(&s.session_id))))
}

/// The launch check, and one an hour from then on.
pub fn start(app: &mut App) {
    check(app, false);
    hourly(app);
}

fn hourly(app: &App) {
    app.after(HOURLY, |app, _| {
        check(app, false);
        hourly(app);
    });
}

/// The window came back to the reader.
pub fn focused(app: &mut App) {
    if due_on_focus(app.part_mut::<Checks>().last_check, now_millis()) {
        check(app, false);
    }
}

/// What an installer says as it goes.
pub fn report(app: &mut App, status: UpdateStatus) {
    app.part_mut::<Updater>().status = Some(status);
}

fn say(app: &mut App, manual: ManualCheck) {
    app.part_mut::<Updater>().manual = manual;
    let checks = app.part_mut::<Checks>();
    checks.said += 1;
    let said = checks.said;
    if matches!(manual, ManualCheck::UpToDate | ManualCheck::Failed) {
        app.after(VERDICT, move |app, _| {
            if app.part_mut::<Checks>().said == said {
                app.part_mut::<Updater>().manual = ManualCheck::Idle;
            }
        });
    }
}

/// Looks for a newer release. `by_hand` answers either way, as the menu item and
/// Settings' button must; one check runs at a time, and a second is ignored.
pub fn check(app: &mut App, by_hand: bool) {
    let used = channel(app);
    let checks = app.part_mut::<Checks>();
    if std::mem::replace(&mut checks.in_flight, true) {
        return;
    }
    checks.last_check = Some(now_millis());
    if checks.asked.replace(used).is_some_and(|before| before != used) {
        // Leaving Beta with one of its releases ready must not leave that on offer.
        app.part_mut::<Updater>().status = None;
    }
    if by_hand {
        say(app, ManualCheck::Checking);
    }
    let args = json!({ "channel": used.id() });
    app.call("check_update", args, move |app, reply, _| {
        app.part_mut::<Checks>().in_flight = false;
        let updater = app.part_mut::<Updater>();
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

/// Whether an install is under way, so nothing asks about it over the first.
pub fn installing(app: &App) -> bool {
    app.part::<Checks>().is_some_and(|c| c.installing)
}

/// Swaps in the update and starts it. Returns only where that failed. One runs
/// at a time, and a second is ignored.
pub fn install(app: &mut App, _: &mut Tx) {
    if std::mem::replace(&mut app.part_mut::<Checks>().installing, true) {
        return;
    }
    say(app, ManualCheck::Idle);
    let args = json!({ "channel": channel(app).id() });
    app.call("install_update", args, |app, reply, _| {
        app.part_mut::<Checks>().installing = false;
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
    use serde_json::Value;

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

    #[test]
    fn a_channel_left_takes_its_update_with_it() {
        let mut app = answering(&[("check_update", Value::Null)]);
        app.prefs.set(CHANNEL, "beta");
        check(&mut app, false);
        report(&mut app, ready());
        check(&mut app, false);
        assert_eq!(state(&app).status, Some(ready()));
        app.prefs.set(CHANNEL, "stable");
        check(&mut app, false);
        assert_eq!(state(&app).status, None);
    }
}
