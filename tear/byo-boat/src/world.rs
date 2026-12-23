//! One process's plumbing (a runtime, the proxy, the machines' stand-in, a
//! data dir of its own) and one trial's world: a provider fake, its key
//! connected through the app's own `boat_connect`, and the task machines.

use crate::machine::{Sessions, StandIn};
use crate::provider::fakes::{self, Fake};
use crate::proxy::Proxy;
use dray_core::byo_boat::sandbox::{Account, Conn, Provider, Source};
use dray_core::machines;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

pub struct Env {
    pub rt: tokio::runtime::Runtime,
    pub proxy: Proxy,
    pub standin: StandIn,
    pub home: PathBuf,
}

static ENV: OnceLock<Env> = OnceLock::new();

/// A fresh folder only this user can enter. Made with `create_dir`, which
/// fails on anything already there, so a folder or link another user planted
/// at a guessable name is never written through.
fn private_dir() -> PathBuf {
    use std::os::unix::fs::DirBuilderExt;
    for attempt in 0u32.. {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos();
        let path = std::env::temp_dir().join(format!("dray-tear-byo-{}-{nanos:x}{attempt}", std::process::id()));
        match std::fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return path,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 100 => continue,
            Err(e) => panic!("could not make a private temp folder: {e}"),
        }
    }
    unreachable!()
}

/// Sets up the process. Call first thing in `main`, before any thread: the
/// app reads its data dir and every provider's address from the environment.
pub fn init() {
    let home = private_dir();
    // A bare machine's clone runs `gh` or `git` in the fake's sandbox folder;
    // both fail at once here rather than reach GitHub.
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["gh", "git"] {
        use std::os::unix::fs::PermissionsExt;
        let path = bin.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy_url = format!("http://{}", listener.local_addr().unwrap());
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
    std::env::set_var("DRAY_HOME", home.join("data"));
    std::env::set_var("DRAY_NO_ANALYTICS", "1");
    // The stand-in answers for each machine's server, so a wake finds one.
    std::env::set_var("DRAY_FAKE_SERVES", "1");
    for (var, prefix) in [
        ("DRAY_BOAT_API", "boat"),
        ("DRAY_INSTABOX_API", "instabox"),
        ("DRAY_AGENT37_API", "agent37"),
        ("DRAY_AGENT37_SANDBOX", "agent37sb"),
        ("DRAY_E2B_API", "e2b"),
        ("DRAY_E2B_ENVD", "envd"),
    ] {
        std::env::set_var(var, format!("{proxy_url}/{prefix}"));
    }
    dray_core::install_tls();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let (proxy, standin) = rt.block_on(async { (Proxy::start(listener).await, StandIn::start().await) });
    rt.spawn(keep_at(standin.url.clone()));
    let _ = ENV.set(Env { rt, proxy, standin, home: home.join("data") });
}

/// Points every finished machine back at the stand-in: a wake saves the address
/// the provider answers, a public name nothing here serves.
async fn keep_at(url: String) {
    loop {
        for mark in machines::load().await.into_iter().filter(|s| !s.unfinished_byo() && s.url != url).filter_map(|s| s.byo) {
            let _ = machines::move_byo(&mark, &url).await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub fn env() -> &'static Env {
    ENV.get().expect("world::init first")
}

pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    env().rt.block_on(f)
}

/// A task machine as this world made it.
#[derive(Clone, Debug, Serialize)]
pub struct Machine {
    /// Its row's id in this server's machine list, as the app names it.
    /// Minted at random by `add_byo`, so kept out of snapshots.
    #[serde(skip)]
    pub row: String,
    pub sandbox: String,
    pub mark: String,
    #[serde(skip)]
    pub token: String,
}

/// What the world looks like at rest.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Snap {
    /// Sandbox ids this server holds a machine row for.
    pub rows: Vec<String>,
    /// Every sandbox on the provider, by id, as the provider reads it.
    pub boxes: BTreeMap<String, String>,
    /// Each known machine's sessions, as its server reports them.
    pub sessions: BTreeMap<String, SessionSnap>,
    pub outage: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SessionSnap {
    pub live: usize,
    pub settled: usize,
    pub busy: bool,
    pub idle_seconds: u64,
}

impl From<Sessions> for SessionSnap {
    fn from(s: Sessions) -> Self {
        SessionSnap { live: s.live, settled: s.settled, busy: s.busy, idle_seconds: s.idle_seconds }
    }
}

/// The app's fake serves on whichever runtime started it and has no stop, so
/// each trial's gets a runtime and thread of its own, which end when the
/// returned sender is dropped.
async fn own_fake() -> (Fake, tokio::sync::oneshot::Sender<()>) {
    let (send, started) = tokio::sync::oneshot::channel();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let _ = send.send(fakes::start().await);
            let _ = stopped.await;
        });
    });
    (started.await.expect("the fake's thread died"), stop)
}

pub struct Trial {
    pub p: Provider,
    pub c: Conn,
    pub fake: Fake,
    /// Dropping it ends the fake's runtime, and with it the fake's listener.
    fake_stop: tokio::sync::oneshot::Sender<()>,
    pub machines: Vec<Machine>,
    /// A busy machine kept last in the list, whose keep-awake marks the end
    /// of a `watch` pass. Never counted as a leak.
    pub sentinel: Option<Machine>,
    pub before: Snap,
    pub snap: Snap,
}

pub const IMAGE: &str = "dray-image";

impl Trial {
    pub async fn open(p: Provider, sentinel: bool) -> Result<Trial, String> {
        let e = env();
        let (fake, fake_stop) = own_fake().await;
        e.proxy.reset(&fake.url);
        e.standin.reset();
        for saved in machines::load().await {
            if saved.byo.is_some() {
                machines::remove(&saved.id).await?;
            }
        }
        for what in ["home", "bases"] {
            let _ = std::fs::remove_file(e.home.join(Account::first(p).file(what)));
        }
        for other in Provider::BUILT_IN.into_iter().filter(|o| *o != p) {
            dray_core::byo_boat::boat_disconnect(Some(other.id().into())).await?;
        }
        dray_core::byo_boat::boat_connect(fakes::KEY.into(), Some(p.id().into())).await?;
        let c = Conn { account: Account::first(p), key: fakes::KEY.into() };
        if p != Provider::Boat {
            // Dray's image, already made in the reader's account, as after
            // a first sign-in: making it runs cloud-image.sh for minutes.
            let id = running(&c, "seed").await?;
            c.save_snapshot(&id, IMAGE).await.map_err(|e| e.to_string())?;
            c.delete(&id).await.map_err(|e| e.to_string())?;
            std::fs::write(e.home.join(Account::first(p).file("home")), format!(r#"{{"image":"{IMAGE}"}}"#)).map_err(|e| e.to_string())?;
        }
        let mut trial = Trial { p, c, fake, fake_stop, machines: vec![], sentinel: None, before: Snap::default(), snap: Snap::default() };
        if sentinel {
            let id = running(&trial.c, "sentinel").await?;
            let token = format!("sentinel-{id}");
            e.standin.add(&token);
            e.standin.edit(&token, |s| {
                s.live = 1;
                s.busy = true;
            });
            e.proxy.exempt(&id);
            trial.sentinel = Some(Machine { row: String::new(), mark: Account::first(p).byo_mark(&id), sandbox: id, token });
        }
        trial.snap = trial.observe().await;
        Ok(trial)
    }

    pub fn close(self) {
        drop(self.fake_stop);
        if let Some(root) = self.fake.home("x").parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(root);
        }
    }

    /// A task machine as `boat_start_machine` leaves one once its server has
    /// answered: a running sandbox and its row here, reached at the
    /// stand-in. The start itself can't get this far against the fake (its
    /// address is the provider's public TLS name), so `StartTest` drives it.
    pub async fn provision(&mut self) -> Result<Machine, String> {
        let id = running(&self.c, &format!("o/r task {}", self.machines.len())).await?;
        let token = format!("token-{id}");
        let e = env();
        e.standin.add(&token);
        let mark = Account::first(self.p).byo_mark(&id);
        let saved = machines::add_byo(&mark, self.p.id(), &e.standin.url, &token).await?;
        let m = Machine { row: saved.id, sandbox: id, mark, token };
        self.machines.push(m.clone());
        Ok(m)
    }

    /// One pass of the app's `watch`, the real loop, stopped once it sleeps.
    /// Its first tick is immediate; the sentinel, last in the list, is tended
    /// last, so its keep-awake answered means the pass is through `tend`.
    pub async fn watch_pass(&mut self) -> Result<(), String> {
        self.ready_watch().await?;
        self.run_watch().await
    }

    /// Puts the sentinel's row back at the end of the list.
    pub async fn ready_watch(&mut self) -> Result<(), String> {
        let e = env();
        let mut s = self.sentinel.clone().ok_or("no sentinel")?;
        if !s.row.is_empty() {
            machines::remove(&s.row).await?;
        }
        s.row = machines::add_byo(&s.mark, self.p.id(), &e.standin.url, &s.token).await?.id;
        self.sentinel = Some(s);
        Ok(())
    }

    /// The pass itself, once [`ready_watch`](Self::ready_watch) has run.
    pub async fn run_watch(&self) -> Result<(), String> {
        let e = env();
        let s = self.sentinel.clone().ok_or("no sentinel")?;
        let from = e.proxy.log().len();
        let sink = dray_core::sink::Sink::new(|_, _| {});
        let pass = tokio::spawn(dray_core::byo_boat::watch(sink));
        // Inside tear's ten seconds for one act.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        loop {
            let done = e.proxy.log()[from..].iter().filter(|c| c.path.contains(&s.sandbox) && c.done == Some(true)).count();
            if done >= 2 {
                break;
            }
            if tokio::time::Instant::now() > deadline {
                pass.abort();
                return Err("a watch pass never reached the last machine".into());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // refresh_bases and rebuild_due: nothing to do here, files only.
        tokio::time::sleep(Duration::from_millis(250)).await;
        pass.abort();
        let _ = pass.await;
        Ok(())
    }

    pub async fn observe(&self) -> Snap {
        let e = env();
        e.proxy.observing(true);
        let mut snap = Snap { outage: e.proxy.down(), ..Snap::default() };
        snap.rows = machines::load()
            .await
            .into_iter()
            .filter_map(|s| s.byo)
            .map(|mark| Provider::of_byo(&mark).1.to_string())
            .filter(|id| self.sentinel.as_ref().is_none_or(|s| &s.sandbox != id))
            .collect();
        let dir = self.fake.home("x").parent().unwrap().to_path_buf();
        let mut ids: Vec<String> = std::fs::read_dir(&dir)
            .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        ids.sort();
        for id in ids {
            if self.sentinel.as_ref().is_some_and(|s| s.sandbox == id) {
                continue;
            }
            let state = match self.c.get(&id).await {
                Ok(s) => format!("{:?}", s.state).to_lowercase(),
                Err(r) if r.not_found() => "gone".into(),
                Err(r) => format!("error: {r}"),
            };
            snap.boxes.insert(id, state);
        }
        for m in &self.machines {
            snap.sessions.insert(m.sandbox.clone(), e.standin.get(&m.token).into());
        }
        e.proxy.observing(false);
        snap
    }
}

/// A new sandbox on `c`, running.
pub async fn running(c: &Conn, name: &str) -> Result<String, String> {
    let from = if c.account.provider == Provider::Boat { "dray-image-code" } else { "stock" };
    let id = c.create(&uuid::Uuid::new_v4().to_string(), Source::Image(from), name, c.account.provider.default_size(), &[]).await.map_err(|e| e.to_string())?;
    // The fake reads "starting" once; reading it here spares wait_running's
    // three-second poll.
    let _ = c.get(&id).await;
    c.wait_running(&id, Duration::from_secs(30)).await?;
    Ok(id)
}
