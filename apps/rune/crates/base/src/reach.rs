use std::sync::Arc;

use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::{BoxFuture, ready};
use rune::AppHandle;
use serde_json::Value;
use ui_cloud::{Cloud, Host, LOCAL, Runner};
use ui_wire::{Reply, Wire};

use crate::{App, FailedCall, Prefs};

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
    /// This Mac's server is the only one there is until `crates/machines` holds
    /// the others. A snapshot answers for any of them.
    fn call(&self, server: &str, cmd: &str, args: Value, done: Box<dyn FnOnce(Reply) + Send>) {
        let remote = server != LOCAL;
        let (handle, sent, with) = (self.handle.clone(), cmd.to_string(), args.clone());
        // These go round `App::call`, which is what tells the parts otherwise.
        let done = move |reply: Reply| {
            if let (Err(error), Some(handle)) = (&reply, handle) {
                let error = error.clone();
                handle.update(move |app, _| {
                    app.call_failed(&FailedCall {
                        cmd: &sent,
                        args: &with,
                        remote,
                        error: &error,
                    });
                });
            }
            done(reply);
        };
        if remote && matches!(self.wire, Wire::Live(_)) {
            return done(Err(format!("{server} is not connected").into()));
        }
        self.wire.call(cmd, args, done);
    }

    fn changed(&self) {
        if let Some(handle) = &self.handle {
            handle.update(|_, _| {});
        }
    }

    fn save(&self, key: &str, value: Value) {
        if let Some(handle) = &self.handle {
            let key = key.to_string();
            handle.update(move |app, _| app.prefs.set(&key, value));
        }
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
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use ui_cloud::Channel;

    use super::*;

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
