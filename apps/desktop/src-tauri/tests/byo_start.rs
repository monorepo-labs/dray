//! A task machine start on the reader's own sandbox account that never
//! finishes, on every provider (#2125, #2126): the provider going away right
//! after it made the sandbox, or this server stopping there. Either way the
//! sandbox must stay findable here, and `watch` must delete it once the
//! provider answers again, or it bills the reader with nothing to show for it.
//!
//! Its own test binary, since it moves `DRAY_HOME` and every provider's
//! address for the whole process. The provider is the app's own fake, behind
//! a proxy that can take it away or hold a call.

use ade_lib::byo_boat::{self, sandbox::Account, sandbox::Conn, sandbox::Provider, sandbox::Source};
use ade_lib::machines;
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[allow(dead_code)]
#[path = "../src/byo_boat/fakes.rs"]
mod fakes;

/// What `fakes.rs` reaches for as `super::e2b::frame`: the five-byte Connect
/// envelope E2B's envd answers in.
mod e2b {
    pub fn frame(message: &serde_json::Value) -> Vec<u8> {
        let body = serde_json::to_vec(message).unwrap_or_default();
        let mut out = Vec::with_capacity(body.len() + 5);
        out.push(0);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }
}

#[derive(Clone, Copy, PartialEq)]
enum After {
    /// Every call after the create is refused, as a network gone.
    Outage,
    /// The call after the create never answers: the server stopped there.
    Cut,
}

#[derive(Default)]
struct Faults {
    upstream: String,
    armed: Option<After>,
    down: bool,
    hold_next: bool,
}

#[derive(Clone)]
struct Proxy {
    faults: Arc<Mutex<Faults>>,
    held: Arc<tokio::sync::Notify>,
    url: String,
}

/// A provider's create: the one call that leaves a sandbox behind.
fn creates(method: &hyper::Method, path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    method == hyper::Method::POST
        && ["/boat/sandboxes", "/instabox/v1/machines", "/agent37/instances", "/e2b/v2/sandboxes"].contains(&path)
}

impl Proxy {
    async fn start(upstream: &str) -> Proxy {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let proxy = Proxy {
            faults: Arc::new(Mutex::new(Faults { upstream: upstream.into(), ..Default::default() })),
            held: Arc::new(tokio::sync::Notify::new()),
            url,
        };
        let served = proxy.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { return };
                let proxy = served.clone();
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(move |req| {
                        let proxy = proxy.clone();
                        async move { proxy.handle(req).await }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        proxy
    }

    fn arm(&self, after: After) {
        self.faults.lock().unwrap().armed = Some(after);
    }

    fn restore(&self) {
        let mut f = self.faults.lock().unwrap();
        *f = Faults { upstream: std::mem::take(&mut f.upstream), ..Default::default() };
    }

    async fn handle(&self, req: Request<Incoming>) -> Result<Response<http_body_util::Full<Bytes>>, std::io::Error> {
        use http_body_util::BodyExt;
        let method = req.method().clone();
        let path = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_default();
        let (down, hold, upstream) = {
            let mut f = self.faults.lock().unwrap();
            (f.down, std::mem::take(&mut f.hold_next), f.upstream.clone())
        };
        if down {
            return Err(std::io::Error::other("the provider is unreachable"));
        }
        if hold {
            self.held.notify_one();
            std::future::pending::<()>().await;
        }
        let headers = req.headers().clone();
        let body = req.into_body().collect().await.map(|b| b.to_bytes()).unwrap_or_default();
        let mut out = ade_lib::http().request(method.clone(), format!("{upstream}{path}"));
        for (name, value) in headers.iter() {
            if name != "host" && name != "content-length" {
                out = out.header(name, value);
            }
        }
        let answer = out.body(body).send().await.map_err(std::io::Error::other)?;
        let status = answer.status();
        let kind = answer.headers().get("content-type").cloned();
        let bytes = answer.bytes().await.unwrap_or_default();
        if creates(&method, &path) {
            let mut f = self.faults.lock().unwrap();
            match f.armed.take() {
                Some(After::Outage) => f.down = true,
                Some(After::Cut) => f.hold_next = true,
                None => {}
            }
        }
        let mut response = Response::builder().status(status);
        if let Some(kind) = kind {
            response = response.header("content-type", kind);
        }
        Ok(response.body(http_body_util::Full::new(bytes)).unwrap())
    }
}

const IMAGE: &str = "dray-image";

/// Every sandbox on the fake that isn't gone, by id.
async fn sandboxes(c: &Conn, fake: &fakes::Fake) -> Vec<String> {
    let dir = fake.home("x").parent().unwrap().to_path_buf();
    let mut out = Vec::new();
    for id in std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()).unwrap_or_default() {
        match c.get(&id).await {
            Err(r) if r.not_found() => {}
            Ok(s) if s.failed() => {}
            _ => out.push(id),
        }
    }
    out.sort();
    out
}

/// This server's task machine rows, by sandbox id.
async fn rows() -> Vec<String> {
    let mut out: Vec<String> =
        machines::load().await.into_iter().filter_map(|s| s.byo).map(|mark| Account::of_byo(&mark).1.to_string()).collect();
    out.sort();
    out
}

/// Connects `p` through the proxy, with Dray's image already in the account
/// as after a first sign-in, and every other provider disconnected.
async fn connect(p: Provider, home: &std::path::Path) -> Conn {
    for other in Provider::BUILT_IN.into_iter().filter(|o| *o != p) {
        byo_boat::boat_disconnect(Some(other.id().into())).await.unwrap();
    }
    byo_boat::boat_connect(fakes::KEY.into(), Some(p.id().into())).await.unwrap_or_else(|e| panic!("{}: {e}", p.id()));
    let account = Account::first(p);
    let c = Conn { account, key: fakes::KEY.into() };
    if p != Provider::Boat {
        let id = c.create("seed", Source::Image("stock"), "seed", p.default_size(), &[]).await.unwrap();
        let _ = c.get(&id).await;
        c.wait_running(&id, Duration::from_secs(30)).await.unwrap();
        c.save_snapshot(&id, IMAGE).await.unwrap();
        c.delete(&id).await.unwrap();
        std::fs::write(home.join(account.file("home")), format!(r#"{{"image":"{IMAGE}"}}"#)).unwrap();
    }
    c
}

/// One pass of the app's `watch` (its first tick is at once), stopped once
/// `done` holds or after a while.
async fn watch_until(done: impl AsyncFn() -> bool) -> bool {
    let pass = tokio::spawn(byo_boat::watch(ade_lib::sink::Sink::new(|_, _| {})));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let mut met = false;
    while tokio::time::Instant::now() < deadline {
        if done().await {
            met = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    pass.abort();
    let _ = pass.await;
    met
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_start_that_never_finishes_leaves_its_sandbox_for_watch_to_delete() {
    let root = std::env::temp_dir().join(format!("dray-byo-start-{}", uuid::Uuid::new_v4().simple()));
    let home = root.join("data");
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("DRAY_HOME", &home);
    std::env::set_var("DRAY_NO_ANALYTICS", "1");
    ade_lib::install_tls();
    let fake = fakes::start().await;
    let proxy = Proxy::start(&fake.url).await;
    for (var, prefix) in [
        ("DRAY_BOAT_API", "boat"),
        ("DRAY_INSTABOX_API", "instabox"),
        ("DRAY_AGENT37_API", "agent37"),
        ("DRAY_AGENT37_SANDBOX", "agent37sb"),
        ("DRAY_E2B_API", "e2b"),
        ("DRAY_E2B_ENVD", "envd"),
    ] {
        std::env::set_var(var, format!("{}/{prefix}", proxy.url));
    }

    for p in Provider::BUILT_IN {
        let who = p.id();
        eprintln!("{who}: connecting");
        let c = connect(p, &home).await;
        let before = sandboxes(&c, &fake).await;

        // #2125: the provider answers the create and is gone from then on.
        proxy.arm(After::Outage);
        let start = byo_boat::boat_start_machine("o/r".into(), None, Some(who.into()));
        let failed = tokio::time::timeout(Duration::from_secs(60), start).await.unwrap_or_else(|_| panic!("{who}: the start hung"));
        assert!(failed.is_err(), "{who}: a start with the provider gone fails");
        proxy.restore();
        let made: Vec<String> = sandboxes(&c, &fake).await.into_iter().filter(|id| !before.contains(id)).collect();
        assert_eq!(made.len(), 1, "{who}: the create went through");
        assert_eq!(rows().await, made, "{who}: the delete failed, so its row stays for watch");
        assert!(machines::load().await.iter().all(|s| s.off), "{who}: nothing connects to an unfinished machine");
        let cleaned = watch_until(async || rows().await.is_empty() && sandboxes(&c, &fake).await == before).await;
        assert!(cleaned, "{who}: watch deletes the sandbox and its row, left {:?} and {:?}", sandboxes(&c, &fake).await, rows().await);

        // #2126: this server stops on the first call after the create.
        proxy.arm(After::Cut);
        let start = tokio::spawn(byo_boat::boat_start_machine("o/r".into(), None, Some(who.into())));
        tokio::time::timeout(Duration::from_secs(20), proxy.held.notified()).await.unwrap_or_else(|_| panic!("{who}: no call after the create"));
        start.abort();
        let _ = start.await;
        proxy.restore();
        let made: Vec<String> = sandboxes(&c, &fake).await.into_iter().filter(|id| !before.contains(id)).collect();
        assert_eq!(made.len(), 1, "{who}: the create went through");
        assert_eq!(rows().await, made, "{who}: a start cut off has already written its row");
        let cleaned = watch_until(async || rows().await.is_empty() && sandboxes(&c, &fake).await == before).await;
        assert!(cleaned, "{who}: watch deletes what a cut start made, left {:?} and {:?}", sandboxes(&c, &fake).await, rows().await);
    }
    let _ = std::fs::remove_dir_all(&root);
}
