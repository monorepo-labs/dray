//! A sandbox that sleeps: waking it, its time left, and prompts kept while it wakes.

use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{BoatPhase, Cloud, Error, LOCAL, Server};

/// Off while readers find them noisy; `true` brings the sidebar's card back.
pub const BOAT_STOP_WARNINGS: bool = false;

/// How long before auto-stop the warning comes.
pub const WARN_MINUTES: u32 = 10;

/// Extend's stepper: 30-minute steps, up to boat's 30-day cap.
pub const EXTEND_STEP: u32 = 30;
pub const MAX_EXTEND_MINUTES: u32 = 30 * 24 * 60;

/// What auto-extend gives a sandbox about to stop mid-turn.
pub const AUTO_EXTEND_MINUTES: u32 = 30;

const PREFS: &str = "ade.boat";
const HELD: &str = "ade.boatHeld";

/// A sandbox with nothing to send to: stopped, or on its way back.
pub fn boat_asleep(server: &Server) -> bool {
    server.boat.as_ref().is_some_and(|b| b.phase != BoatPhase::Running)
}

/// "2h", "2h 30m", "30m".
pub fn duration_label(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

/// "03:12" left before `stops_at`, counted from `now` in milliseconds.
pub fn countdown(stops_at: &str, now: i64) -> String {
    let seconds = (crate::account::millis(stops_at).unwrap_or(now) - now).max(0) / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// One store for Settings, the card and the auto-extend check, so a switch
/// turned off in one is off in all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoatPrefs {
    /// Where Extend's stepper starts: the last length extended by.
    pub minutes: u32,
    /// Extend a busy sandbox on its own as it is about to stop. Off until asked.
    pub auto: bool,
    /// The one-time card offering `auto` has been answered or shown.
    pub offered: bool,
}

impl Default for BoatPrefs {
    fn default() -> Self {
        BoatPrefs {
            minutes: 120,
            auto: false,
            offered: false,
        }
    }
}

/// A prompt whose sandbox is still waking, and the composer it was typed in:
/// a session's, or the new task's for `None`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldPrompt {
    pub id: String,
    pub key: Option<String>,
    pub message: String,
}

/// `message` put back in a composer that may hold something by now.
pub fn join_draft(there: &str, message: &str) -> String {
    match there {
        "" => message.into(),
        there => format!("{there}\n\n{message}"),
    }
}

impl Cloud {
    pub fn boat_asleep_by_id(&self, id: &str) -> bool {
        self.server(id).as_ref().is_some_and(boat_asleep)
    }

    /// Asleep as a send reads it: a sandbox stopped or on its way back, or a
    /// cloud machine with no connection, since the listing that would say
    /// stopped can be 30s behind.
    pub fn asleep_by_id(&self, id: &str) -> bool {
        self.boat_asleep_by_id(id) || (self.is_cloud(id) && !self.server_connected(id))
    }

    /// Resumes it, and answers once its server is up. Every caller shares one
    /// resume, so pressing it during a send runs no second.
    pub fn resume_boat(&self, id: &str) -> BoxFuture<'static, Result<(), Error>> {
        self.invoke(LOCAL, "resume_boat", json!({ "id": id })).boxed()
    }

    /// Resumes it for the reader to look at, then tells its server so: woken
    /// with nothing running, a cloud machine's idle time would still count from
    /// before it slept and the control plane would pause it at its next
    /// heartbeat. A server from before `note_woken` refuses it, which changes
    /// nothing. `brief` asks for five minutes up rather than the plane's usual
    /// ten, unless something happens there meanwhile.
    pub fn resume_to_look(&self, id: &str, brief: bool) -> BoxFuture<'static, Result<(), Error>> {
        let resumed = self.resume_boat(id);
        let (cloud, id) = (self.clone(), id.to_string());
        async move {
            resumed.await?;
            let noted = cloud.invoke::<serde_json::Value>(&id, "note_woken", json!({ "brief": brief }));
            let _ = noted.await;
            Ok(())
        }
        .boxed()
    }

    /// Wakes `id` where it is asleep and answers once its server is up, so an
    /// action on it can simply wait on this. Answers whether it had to.
    pub fn wake_if_asleep(&self, id: &str) -> BoxFuture<'static, Result<bool, Error>> {
        if !self.asleep_by_id(id) {
            return futures::future::ready(Ok(false)).boxed();
        }
        self.resume_boat(id).map(|woken| woken.map(|()| true)).boxed()
    }

    /// `boat extend`: `minutes` from now, and every later resume's length. It
    /// sets the time left, never adds to it.
    pub fn extend_boat(&self, id: &str, minutes: u32) -> BoxFuture<'static, Result<(), Error>> {
        self.invoke(LOCAL, "extend_boat", json!({ "id": id, "minutes": minutes }))
            .boxed()
    }

    pub fn boat_prefs(&self) -> BoatPrefs {
        self.saved(PREFS).unwrap_or_default()
    }

    pub fn set_boat_prefs(&self, change: impl FnOnce(&mut BoatPrefs)) {
        let mut prefs = self.boat_prefs();
        change(&mut prefs);
        self.save(PREFS, prefs);
        self.changed();
    }

    /// Keeps a prompt on disk while its sandbox wakes, which takes minutes: the
    /// send is in memory until then, and a quit would lose it. Answers the id
    /// [`Cloud::let_go`] takes.
    pub fn hold_through_resume(&self, key: Option<&str>, message: &str) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let mut held = self.held_through_resume();
        held.push(HeldPrompt {
            id: id.clone(),
            key: key.map(str::to_string),
            message: message.into(),
        });
        self.save(HELD, held);
        self.changed();
        id
    }

    /// The send reached its server, or failed: its prompt needs no keeping.
    pub fn let_go(&self, id: &str) {
        let mut held = self.held_through_resume();
        held.retain(|h| h.id != id);
        self.save(HELD, held);
        self.changed();
    }

    /// What is held, for drawing while the transcript it goes to cannot load.
    pub fn held_through_resume(&self) -> Vec<HeldPrompt> {
        self.saved(HELD).unwrap_or_default()
    }

    /// Takes what a quit interrupted, for its composer to have back as text
    /// ([`join_draft`]). Never sent on its own: nothing says how long ago that
    /// was, or whether it reached the server.
    pub fn take_held(&self) -> Vec<HeldPrompt> {
        let held = self.held_through_resume();
        if !held.is_empty() {
            self.save(HELD, Vec::<HeldPrompt>::new());
            self.changed();
        }
        held
    }

    /// What `read` makes of the server list once it answers, or its last word
    /// after `time`.
    pub(crate) async fn once_servers<T>(&self, read: impl Fn(&Cloud) -> Option<T>, time: Duration) -> Option<T> {
        let mut moved = self.0.servers_moved.subscribe();
        let answers = async {
            while read(self).is_none() {
                if moved.changed().await.is_err() {
                    return;
                }
            }
        };
        futures::future::select(std::pin::pin!(answers), std::pin::pin!(self.sleep(time))).await;
        read(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, server};

    #[test]
    fn lengths_and_countdowns_read_as_the_card_says_them() {
        assert_eq!([0, 30, 120, 150].map(duration_label), ["0m", "30m", "2h", "2h 30m"]);
        let now = crate::account::millis("2026-01-01T12:00:00Z").unwrap();
        assert_eq!(countdown("2026-01-01T12:03:12Z", now), "03:12");
        assert_eq!(countdown("2026-01-01T11:00:00Z", now), "00:00");
        assert_eq!(countdown("2026-01-01T14:05:00Z", now), "125:00");
    }

    #[test]
    fn a_dropped_cloud_machine_sleeps_and_a_dropped_server_is_only_offline() {
        let cloud = Fake::new().cloud();
        cloud.set_servers(vec![
            server("vps", json!({ "status": "disconnected" })),
            server("task", json!({ "status": "disconnected", "cloud": true })),
            server("box", json!({ "boat": { "phase": "stopped" } })),
            server("up", json!({ "boat": { "phase": "running" } })),
        ]);
        let asleep = |id| cloud.asleep_by_id(id);
        assert!(!asleep("vps") && asleep("task") && asleep("box") && !asleep("up"));
        assert!(!asleep(LOCAL) && !asleep("gone"));
        assert!(!cloud.boat_asleep_by_id("task"));
    }

    #[tokio::test]
    async fn only_a_sleeping_machine_is_woken() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        cloud.set_servers(vec![server("box", json!({ "boat": { "phase": "stopped" } }))]);
        fake.on("resume_boat", |_, _| Ok(json!(null)));
        assert_eq!(cloud.wake_if_asleep(LOCAL).await, Ok(false));
        assert_eq!(cloud.wake_if_asleep("box").await, Ok(true));
        assert_eq!(fake.calls("resume_boat"), [(LOCAL.into(), json!({ "id": "box" }))]);
        // A server from before `note_woken` refuses it, which changes nothing.
        assert_eq!(cloud.resume_to_look("box", true).await, Ok(()));
        assert_eq!(fake.calls("note_woken"), [("box".into(), json!({ "brief": true }))]);
    }

    #[test]
    fn a_prompt_outlives_a_quit_until_its_send_lands() {
        let fake = Fake::new();
        let cloud = fake.cloud();
        let first = cloud.hold_through_resume(Some("s"), "one");
        cloud.hold_through_resume(None, "two");
        cloud.let_go(&first);
        let next = fake.cloud();
        assert_eq!(next.take_held().iter().map(|h| &h.message).collect::<Vec<_>>(), ["two"]);
        assert!(next.take_held().is_empty() && fake.cloud().take_held().is_empty());
        assert_eq!(join_draft("", "two"), "two");
        assert_eq!(join_draft("typed since", "two"), "typed since\n\ntwo");
    }

    #[test]
    fn prefs_missing_a_field_take_its_default() {
        let fake = Fake::new();
        fake.keep("ade.boat", json!({ "auto": true }));
        let cloud = fake.cloud();
        let read = |auto, offered| BoatPrefs {
            minutes: 120,
            auto,
            offered,
        };
        assert_eq!(cloud.boat_prefs(), read(true, false));
        cloud.set_boat_prefs(|p| p.offered = true);
        assert_eq!(fake.cloud().boat_prefs(), read(true, true));
    }
}
