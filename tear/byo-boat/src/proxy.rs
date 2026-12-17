//! Sits between the app and the provider fake: every provider call the app
//! makes passes here (the app's `DRAY_*_API` variables name this address), so
//! a test can take the provider away — a dropped connection, as a network
//! that went away looks to reqwest — or hold a call to stop its caller
//! there, and can tell when a pass of calls is over.

use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Faults {
    /// Calls left before the provider becomes unreachable; `Some(0)` is down.
    pass: Option<usize>,
    /// Calls left before the next one is held until [`Proxy::release`].
    hold: Option<usize>,
    /// Holds the first call naming this sandbox after its wake (a resume,
    /// start or connect) went through; `true` once that wake has passed.
    hold_after_wake: Option<(String, bool)>,
    /// What a released call does: goes on to the provider, or is dropped.
    release_passes: bool,
    /// Calls naming one of these pass untouched and uncounted.
    exempt: Vec<String>,
    /// The test reading state: every call passes, uncounted.
    observing: bool,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub path: String,
    /// None while in flight; Some(false) when the test dropped it.
    pub done: Option<bool>,
}

struct Inner {
    upstream: Mutex<String>,
    faults: Mutex<Faults>,
    log: Mutex<Vec<Call>>,
    held: tokio::sync::Notify,
    release: tokio::sync::Notify,
}

#[derive(Clone)]
pub struct Proxy {
    inner: Arc<Inner>,
}

type Body = http_body_util::Full<Bytes>;

impl Proxy {
    /// On a listener bound before the runtime, so the app's address
    /// variables can be set while the process has one thread.
    pub async fn start(listener: std::net::TcpListener) -> Proxy {
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let inner = Arc::new(Inner {
            upstream: Mutex::new(String::new()),
            faults: Mutex::new(Faults::default()),
            log: Mutex::new(Vec::new()),
            held: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        });
        let served = inner.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { return };
                let inner = served.clone();
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(move |req| {
                        let inner = inner.clone();
                        async move { handle(&inner, req).await }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Proxy { inner }
    }

    /// A fresh trial: the given fake behind, everything reachable, log empty.
    pub fn reset(&self, upstream: &str) {
        *self.inner.upstream.lock().unwrap() = upstream.to_string();
        *self.inner.faults.lock().unwrap() = Faults::default();
        self.inner.log.lock().unwrap().clear();
    }

    pub fn exempt(&self, what: &str) {
        self.inner.faults.lock().unwrap().exempt.push(what.to_string());
    }

    /// The provider unreachable after `after` more calls (0: at once).
    pub fn outage(&self, after: usize) {
        self.inner.faults.lock().unwrap().pass = Some(after);
    }

    pub fn restore(&self) {
        self.inner.faults.lock().unwrap().pass = None;
    }

    pub fn down(&self) -> bool {
        self.inner.faults.lock().unwrap().pass == Some(0)
    }

    /// Holds the call after `after` more have passed, until [`release`];
    /// released, it is dropped, as the server that made it is gone.
    pub fn hold_after(&self, after: usize) {
        let mut f = self.inner.faults.lock().unwrap();
        f.hold = Some(after);
        f.release_passes = false;
    }

    /// Holds the first call naming `sandbox` once its wake has gone through,
    /// until [`release`]; released, it goes on to the provider.
    pub fn hold_after_wake(&self, sandbox: &str) {
        let mut f = self.inner.faults.lock().unwrap();
        f.hold_after_wake = Some((sandbox.to_string(), false));
        f.release_passes = true;
    }

    /// Resolves once a call is held. Take it before the call can happen.
    pub fn held(&self) -> tokio::sync::futures::Notified<'_> {
        self.inner.held.notified()
    }

    pub fn release(&self) {
        let mut f = self.inner.faults.lock().unwrap();
        f.hold = None;
        f.hold_after_wake = None;
        drop(f);
        self.inner.release.notify_waiters();
    }

    pub fn observing(&self, on: bool) {
        self.inner.faults.lock().unwrap().observing = on;
    }

    pub fn log(&self) -> Vec<Call> {
        self.inner.log.lock().unwrap().clone()
    }
}

enum Fate {
    Pass,
    Drop,
    Hold,
}

/// A provider's wake of a stopped sandbox: Boat's resume, Instabox's and
/// Agent37's start, E2B's connect.
fn wakes(path: &str, sandbox: &str) -> bool {
    ["resume", "start", "connect"].iter().any(|w| path.ends_with(&format!("{sandbox}/{w}")))
}

fn fate(f: &mut Faults, path: &str) -> Fate {
    if f.observing || f.exempt.iter().any(|e| path.contains(e.as_str())) {
        return Fate::Pass;
    }
    if let Some((sandbox, woke)) = &mut f.hold_after_wake {
        if *woke && path.contains(sandbox.as_str()) {
            f.hold_after_wake = None;
            return Fate::Hold;
        }
        if wakes(path, sandbox) {
            *woke = true;
        }
    }
    if f.hold == Some(0) {
        f.hold = None;
        return Fate::Hold;
    }
    if f.pass == Some(0) {
        return Fate::Drop;
    }
    f.pass = f.pass.map(|n| n - 1);
    f.hold = f.hold.map(|n| n - 1);
    Fate::Pass
}

async fn handle(inner: &Arc<Inner>, req: Request<Incoming>) -> Result<Response<Body>, std::io::Error> {
    use http_body_util::BodyExt;
    let method = req.method().clone();
    let path = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_default();
    let fate = fate(&mut inner.faults.lock().unwrap(), &path);
    let at = {
        let mut log = inner.log.lock().unwrap();
        log.push(Call { path: path.clone(), done: None });
        log.len() - 1
    };
    let finish = |ok: bool| inner.log.lock().unwrap()[at].done = Some(ok);
    match fate {
        Fate::Drop => {
            finish(false);
            return Err(std::io::Error::other("the provider is unreachable"));
        }
        Fate::Hold => {
            let released = inner.release.notified();
            inner.held.notify_waiters();
            released.await;
            if !inner.faults.lock().unwrap().release_passes {
                finish(false);
                return Err(std::io::Error::other("held call dropped"));
            }
        }
        Fate::Pass => {}
    }
    let headers = req.headers().clone();
    let body = req.into_body().collect().await.map(|b| b.to_bytes()).unwrap_or_default();
    let upstream = format!("{}{path}", inner.upstream.lock().unwrap());
    let mut out = dray_core::http().request(method, upstream);
    for (name, value) in headers.iter() {
        if name != "host" && name != "content-length" {
            out = out.header(name, value);
        }
    }
    let Ok(answer) = out.body(body).send().await else {
        finish(false);
        return Err(std::io::Error::other("the fake did not answer"));
    };
    let status = answer.status();
    let kind = answer.headers().get("content-type").cloned();
    let bytes = answer.bytes().await.unwrap_or_default();
    let mut response = Response::builder().status(status);
    if let Some(kind) = kind {
        response = response.header("content-type", kind);
    }
    finish(true);
    Ok(response.body(http_body_util::Full::new(bytes)).unwrap())
}
