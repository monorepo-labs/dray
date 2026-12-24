use std::fmt;
use std::future::Future;
use std::sync::LazyLock;
use std::task::{Context, Waker};
use std::time::Duration;

use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ui_wire::{Reply, error_text};

use crate::{Cloud, Unsent};

/// What the store needs of the app around it.
pub trait Host: Send + Sync {
    /// Sends `cmd` to `server`, as React's `invoke(cmd, args, server)` does: a
    /// `dray://<server>` path in `args` is sent as that server spells it, and
    /// one in the reply comes back qualified. `done` may
    /// run on any thread, or before this returns.
    fn call(&self, server: &str, cmd: &str, args: Value, done: Box<dyn FnOnce(Reply) + Send>);

    /// Something the store holds moved: draw again.
    fn changed(&self);

    /// Keeps a pick for the next launch. It must not call the store back.
    fn save(&self, key: &str, value: Value);

    /// [`Host::save`], answered once it is in the file, or with why it is not.
    fn save_now(&self, key: &str, value: Value) -> BoxFuture<'static, Result<(), String>> {
        self.save(key, value);
        futures::future::ready(Ok(())).boxed()
    }

    /// Opens a page in the reader's own browser, or says why it could not.
    fn open_url(&self, url: &str) -> BoxFuture<'static, Result<(), String>>;

    /// Takes what is half written to `session` out of its composer.
    fn take_unsent(&self, session: &str) -> BoxFuture<'static, Unsent> {
        let _ = session;
        futures::future::ready(Unsent::default()).boxed()
    }

    /// Puts it in `session`'s composer, ahead of anything written there.
    fn put_unsent(&self, session: &str, unsent: Unsent) {
        let _ = (session, unsent);
    }
}

/// A call or a step that failed, as its one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub text: String,
    /// The server that predates the call, where that is why.
    pub too_old: Option<String>,
}

impl Error {
    pub(crate) fn new(text: impl Into<String>) -> Error {
        Error {
            text: text.into(),
            too_old: None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Error {}

/// Runs what the store waits on.
#[derive(Clone, Debug)]
pub enum Runner {
    Tokio(tokio::runtime::Handle),
    /// A snapshot's. Work runs at once, as far as its host answers at once, and
    /// is dropped at its first real wait.
    Still,
}

impl Runner {
    /// Threads of the store's own, for the running app.
    pub fn live() -> Runner {
        static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("cloud")
                // Not the clock alone: a part may wait on a program or a file.
                .enable_all()
                .build()
                .expect("could not start the cloud store's runtime")
        });
        Runner::Tokio(RUNTIME.handle().clone())
    }

    pub fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        match self {
            Runner::Tokio(handle) => drop(handle.spawn(work)),
            Runner::Still => drop(work.boxed().poll_unpin(&mut Context::from_waker(Waker::noop()))),
        }
    }

    /// `None` never ends: nothing moves in a still picture.
    pub(crate) async fn sleep(&self, time: Duration) {
        match self {
            Runner::Tokio(_) => tokio::time::sleep(time).await,
            Runner::Still => std::future::pending().await,
        }
    }
}

impl Cloud {
    /// Sends `cmd` now, whether or not the reply is waited on.
    pub fn invoke<T: DeserializeOwned>(
        &self,
        server: &str,
        cmd: &str,
        args: Value,
    ) -> impl Future<Output = Result<T, Error>> + Send + 'static {
        let (send, reply) = oneshot::channel();
        self.host()
            .call(server, cmd, args, Box::new(move |reply| drop(send.send(reply))));
        let cmd = cmd.to_string();
        async move {
            match reply.await {
                Ok(Ok(value)) => serde_json::from_value(value).map_err(|e| {
                    log::warn!("could not read what `{cmd}` answered: {e}");
                    Error::new(format!("could not read what `{cmd}` answered"))
                }),
                Ok(Err(e)) => Err(Error::new(error_text(&e))),
                Err(_) => Err(Error::new("the connection closed")),
            }
        }
    }

    /// [`Cloud::invoke`] for a call whose reply, or failure, changes nothing.
    pub(crate) fn tell(&self, server: &str, cmd: &str, args: Value) {
        drop(self.invoke::<Value>(server, cmd, args));
    }

    /// `invoke` for a command older servers lack: their `unknown command`
    /// comes back as one that needs an update.
    pub(crate) fn invoke_newer<T: DeserializeOwned>(
        &self,
        server: &str,
        cmd: &str,
        args: Value,
    ) -> impl Future<Output = Result<T, Error>> + Send + 'static {
        let sent = self.invoke(server, cmd, args);
        let (cloud, server) = (self.clone(), server.to_string());
        async move {
            sent.await.map_err(|e| match crate::is_unknown_command(&e) {
                true => cloud.too_old(&server),
                false => e,
            })
        }
    }

    pub(crate) fn run(&self, work: impl Future<Output = ()> + Send + 'static) {
        self.0.runner.spawn(work);
    }

    pub(crate) async fn sleep(&self, time: Duration) {
        self.0.runner.sleep(time).await;
    }
}
