use std::sync::Arc;

use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::{BoxFuture, ready};
use rune::AppHandle;
use serde_json::Value;
use ui_cloud::{Cloud, Host, Runner, Unsent};
use ui_wire::{LOCAL, Reply, Wire};

use crate::{App, Prefs};

/// What the cloud store reaches the rest of the app through.
pub(crate) struct Reach {
    wire: Wire,
    /// `None` in a snapshot, where nothing is saved and no page opens.
    handle: Option<AppHandle<App>>,
}

impl Reach {
    pub(crate) fn host(wire: &Wire, handle: Option<AppHandle<App>>) -> Arc<dyn Host> {
        Arc::new(Reach {
            wire: wire.clone(),
            handle,
        })
    }

    pub(crate) fn cloud(wire: &Wire, handle: Option<AppHandle<App>>, runner: Runner, prefs: &Prefs) -> Cloud {
        Cloud::new(Reach::host(wire, handle), runner, prefs.all().clone())
    }
}

impl Host for Reach {
    /// A snapshot that says nothing of other machines answers for them too.
    fn call(&self, server: &str, cmd: &str, args: Value, done: Box<dyn FnOnce(Reply) + Send>) {
        let split = self.handle.is_some() || self.wire.reaches_others();
        let server = if split { server } else { LOCAL };
        self.wire.call_to(Some(server), cmd, args, done);
    }

    fn changed(&self) {
        if let Some(handle) = &self.handle {
            handle.update(|app, _| app.name_plugins());
        }
    }

    fn save(&self, key: &str, value: Value) {
        if let Some(handle) = &self.handle {
            let key = key.to_string();
            handle.update(move |app, _| app.prefs.set(&key, value));
        }
    }

    fn save_now(&self, key: &str, value: Value) -> BoxFuture<'static, Result<(), String>> {
        let Some(handle) = &self.handle else {
            return ready(Ok(())).boxed();
        };
        let (send, saved) = oneshot::channel();
        let key = key.to_string();
        handle.update(move |app, _| drop(send.send(app.prefs.try_set(&key, value).map_err(|e| e.to_string()))));
        saved
            .map(|r| r.unwrap_or_else(|_| Err("Dray is closing".into())))
            .boxed()
    }

    fn open_url(&self, url: &str) -> BoxFuture<'static, Result<(), String>> {
        let Some(handle) = &self.handle else {
            return ready(Ok(())).boxed();
        };
        let (send, opened) = oneshot::channel();
        let url = url.to_string();
        handle.update(move |_, tx| drop(send.send(tx.open_url(&url).map_err(|e| format!("{e:?}")))));
        opened
            .map(|r| r.unwrap_or_else(|_| Err("Dray is closing".into())))
            .boxed()
    }

    fn take_unsent(&self, session: &str) -> BoxFuture<'static, Unsent> {
        let Some(handle) = &self.handle else {
            return ready(Unsent::default()).boxed();
        };
        let (send, taken) = oneshot::channel();
        let session = session.to_string();
        handle.update(move |app, tx| drop(send.send(app.take_unsent(&session, tx))));
        taken.map(Result::unwrap_or_default).boxed()
    }

    fn put_unsent(&self, session: &str, unsent: Unsent) {
        if let Some(handle) = &self.handle {
            let session = session.to_string();
            handle.update(move |app, tx| app.put_unsent(&session, unsent, tx));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use ui_cloud::Channel;

    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_part_can_wait_on_a_program() {
        let (send, answer) = std::sync::mpsc::channel();
        Runner::live().spawn(async move {
            // Asks the login shell where the command is.
            let _ = dray_core::binpath::shell_dray().await;
            let _ = send.send(());
        });
        // The runtime drops the sender where it can't start one, however long this waits.
        assert_eq!(answer.recv(), Ok(()));
    }

    #[test]
    fn a_snapshots_accounts_are_there_as_soon_as_they_are_wanted() {
        let mut app = App::bare();
        app.answers(&[
            (
                "sandbox_accounts",
                json!([{ "id": "boat", "provider": "boat", "account": { "connected": true, "org": "Dray" } }]),
            ),
            ("sandbox_plugins", json!([])),
            ("boat_sizes", json!({ "sizes": [], "picked": "large" })),
            ("latest_dray", json!("0.36.0")),
        ]);
        app.cloud.want_sandboxes();
        assert_eq!(app.cloud.sandboxes()[0].account.org.as_deref(), Some("Dray"));
        assert_eq!(app.cloud.boat_sizes("boat").unwrap().picked, "large");

        app.wait(app.cloud.latest_dray(Channel::Stable), |app, latest, _| {
            app.prefs.set("test.latest", latest.unwrap_or_default());
        });
        assert_eq!(app.prefs.str("test.latest"), Some("0.36.0"));
    }
}
