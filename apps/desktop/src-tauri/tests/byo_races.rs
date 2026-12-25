//! Sandbox calls landing out of order (#2451): an answer lost, a cancel, a
//! restart or a second caller arriving halfway through. Whatever happens, a
//! sandbox or snapshot on the reader's account is named by a file here or gone,
//! and a base row names one that is there.
//!
//! Its own test binary, since it moves `DRAY_HOME` and every provider's
//! address for the whole process. The tests share both, one at a time.

use ade_lib::byo_boat::{self, sandbox::Account, sandbox::Provider};
use ade_lib::machines;
use fakes::{Fake, Fault};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

#[path = "../src/byo_boat/fakes.rs"]
mod fakes;

/// What `fakes.rs` reaches for as `super::e2b::frame`.
mod e2b {
    pub fn frame(message: &serde_json::Value) -> Vec<u8> {
        let body = serde_json::to_vec(message).unwrap_or_default();
        let mut out = vec![0];
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }
}

struct Lab {
    runtime: tokio::runtime::Runtime,
    home: PathBuf,
    fake: Fake,
    one: tokio::sync::Mutex<()>,
}

static LAB: LazyLock<Lab> = LazyLock::new(|| {
    let home = std::env::temp_dir().join(format!("dray-byo-races-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&home).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let fake = runtime.block_on(fakes::start());
    std::env::set_var("DRAY_HOME", &home);
    std::env::set_var("DRAY_NO_ANALYTICS", "1");
    std::env::set_var("DRAY_FAKE_SERVES", "1");
    for (var, prefix) in [
        ("DRAY_BOAT_API", "boat"),
        ("DRAY_INSTABOX_API", "instabox"),
        ("DRAY_AGENT37_API", "agent37"),
        ("DRAY_AGENT37_SANDBOX", "agent37sb"),
        ("DRAY_E2B_API", "e2b"),
        ("DRAY_E2B_ENVD", "envd"),
    ] {
        std::env::set_var(var, format!("{}/{prefix}", fake.url));
    }
    ade_lib::install_tls();
    Lab { runtime, home, fake, one: tokio::sync::Mutex::new(()) }
});

const REPO: &str = "o/r";

/// Runs one test on a clean slate, `keeps` saying whether the plan saves snapshots.
fn lab(p: Provider, keeps: bool, test: impl AsyncFnOnce(&'static Lab)) {
    let lab = &*LAB;
    lab.runtime.block_on(async {
        let _one = lab.one.lock().await;
        match keeps {
            true => std::env::remove_var("DRAY_BOAT_FORK_BASES"),
            false => std::env::set_var("DRAY_BOAT_FORK_BASES", "1"),
        }
        for id in lab.fake.boxes().keys() {
            lab.fake.drop_box(id);
        }
        std::fs::write(lab.home.join("servers.json"), "[]").unwrap();
        for other in Provider::BUILT_IN {
            byo_boat::boat_disconnect(Some(other.id().into())).await.unwrap();
            for file in ["home", "bases"] {
                let _ = std::fs::remove_file(lab.home.join(Account::first(other).file(file)));
            }
        }
        byo_boat::boat_connect(fakes::KEY.into(), Some(p.id().into())).await.unwrap();
        let image = lab.signed_in(p.id());
        lab.fake.put_snapshot("dray-image", &image);
        lab.fake.drop_box(&image);
        lab.home(p, json!({}));
        test(lab).await;
    });
}

impl Lab {
    fn home(&self, p: Provider, more: Value) {
        let at = json!({ "at": "2026-12-23T00:00:00Z" });
        let mut home = json!({ "image": "dray-image", "signedIn": { "github": at, "claude": at } });
        home.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        std::fs::write(self.home.join(Account::first(p).file("home")), home.to_string()).unwrap();
    }

    /// `p`'s only base, over the fields every one has.
    fn base(&self, p: Provider, more: Value) {
        let setup = json!({ "branch": "", "runtime": "", "install": "" });
        let mut base = json!({ "repo": REPO, "status": "ready", "setup": setup, "builtAt": "2026-12-23T00:00:00Z" });
        base.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        std::fs::write(self.home.join(Account::first(p).file("bases")), json!([base]).to_string()).unwrap();
    }

    fn row(&self, p: Provider) -> Value {
        let text = std::fs::read_to_string(self.home.join(Account::first(p).file("bases"))).unwrap();
        serde_json::from_str::<Value>(&text).unwrap()[0].clone()
    }

    /// Whether `sandbox-notes.json`, which every test here shares, still names
    /// `sandbox`: whatever made it would delete it if cut off now.
    fn noted(&self, sandbox: &str) -> bool {
        std::fs::read_to_string(self.home.join("sandbox-notes.json")).is_ok_and(|text| text.contains(sandbox))
    }

    /// A sandbox with an agent's login on it, and omp, which a base job
    /// would otherwise fetch from its vendor.
    fn signed_in(&self, prefix: &str) -> String {
        let id = self.fake.make(prefix);
        let bin = self.fake.home(&id).join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["omp", "bun"] {
            std::fs::write(bin.join(name), "#!/bin/sh\necho 9.0.0\n").unwrap();
            #[cfg(unix)]
            std::fs::set_permissions(bin.join(name), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        let codex = self.fake.home(&id).join(".codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::write(codex.join("auth.json"), "{}").unwrap();
        id
    }
}

async fn until(secs: u64, mut done: impl AsyncFnMut() -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        if done().await {
            return true;
        }
        if tokio::time::Instant::now() > deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Runs the server's `watch`, from its start, until `done` or `secs`.
async fn watch_until(secs: u64, done: impl AsyncFnMut() -> bool) -> bool {
    let pass = tokio::spawn(byo_boat::watch(ade_lib::sink::Sink::new(|_, _| {})));
    let met = until(secs, done).await;
    pass.abort();
    let _ = pass.await;
    met
}

async fn met(gate: &fakes::Gate, what: &str) {
    tokio::time::timeout(Duration::from_secs(60), gate.met.notified()).await.unwrap_or_else(|_| panic!("never asked to {what}"));
}

async fn rows() -> Vec<String> {
    machines::load().await.into_iter().filter_map(|s| s.byo).map(|m| Account::of_byo(&m).1.to_string()).collect()
}

fn id(p: Provider) -> Option<String> {
    Some(p.id().into())
}

/// A finished task machine row for `sandbox`, answering at `url`.
fn write_rows(lab: &Lab, all: &[(&str, &str, &str, Provider)]) {
    let rows: Vec<Value> = all
        .iter()
        .map(|(row, sandbox, url, p)| json!({ "id": row, "name": row, "url": url, "byo": Account::first(*p).byo_mark(sandbox), "os": "linux" }))
        .collect();
    std::fs::write(lab.home.join("servers.json"), Value::Array(rows).to_string()).unwrap();
}

const CREATES: [(Provider, &str); 4] =
    [(Provider::Boat, "/sandboxes"), (Provider::Instabox, "/v1/machines"), (Provider::Agent37, "/instances"), (Provider::E2b, "/v2/sandboxes")];

#[test]
fn a_sandbox_whose_create_answer_is_lost_still_gets_a_row() {
    for (p, create) in CREATES {
        lab(p, true, async |lab| {
            lab.fake.fault("POST", create, Fault::Lost);
            let start = tokio::spawn(byo_boat::boat_start_machine(REPO.into(), None, id(p)));
            let named = until(20, async || {
                let boxes: Vec<String> = lab.fake.boxes().into_keys().collect();
                boxes.len() == 1 && rows().await == boxes
            })
            .await;
            start.abort();
            assert!(named, "{}: {:?} on the account, {:?} here", p.id(), lab.fake.boxes(), rows().await);
        });
    }
}

#[test]
fn a_fork_whose_answer_is_lost_still_gets_a_row() {
    for p in [Provider::Boat, Provider::Agent37] {
        lab(p, false, async |lab| {
            let kept = lab.fake.make(p.id());
            lab.base(p, json!({ "kept": kept }));
            lab.fake.fault("POST", "/fork", Fault::Lost);
            let start = tokio::spawn(byo_boat::boat_start_machine(REPO.into(), None, id(p)));
            let named = until(20, async || {
                let made: Vec<String> = lab.fake.boxes().into_keys().filter(|b| *b != kept).collect();
                made.len() == 1 && rows().await == made
            })
            .await;
            start.abort();
            assert!(named, "{}: {:?} on the account, {:?} here", p.id(), lab.fake.boxes(), rows().await);
        });
    }
}

#[test]
fn a_build_cancelled_while_its_sandbox_is_made_leaves_none() {
    lab(Provider::Boat, true, async |lab| {
        lab.base(Provider::Boat, json!({ "status": "setup" }));
        let made = lab.fake.fault("POST", "/sandboxes", Fault::HeldAfter);
        byo_boat::boat_base_build(REPO.into(), false, None).await.unwrap();
        met(&made, "make a sandbox").await;
        byo_boat::boat_base_cancel(REPO.into(), None).await.unwrap();
        made.go.notify_one();
        assert!(until(15, async || lab.fake.boxes().is_empty()).await, "left {:?}", lab.fake.boxes());
    });
}

#[test]
fn a_build_cut_off_by_a_restart_has_its_sandbox_deleted() {
    lab(Provider::Boat, true, async |lab| {
        let left = lab.fake.make("boat");
        lab.base(Provider::Boat, json!({ "status": "building", "job": "build", "sandbox": left }));
        // Settings opened after the restart, then the server's own watch.
        let bases = byo_boat::boat_bases(None).await.unwrap();
        assert_eq!(serde_json::to_value(bases[0].status).unwrap(), "failed");
        let gone = watch_until(15, async || lab.fake.boxes().is_empty() && lab.row(Provider::Boat)["sandbox"].is_null()).await;
        assert!(gone, "left {:?}", lab.fake.boxes());
    });
}

#[test]
fn a_cancel_whose_delete_is_refused_deletes_it_later() {
    lab(Provider::Boat, true, async |lab| {
        lab.base(Provider::Boat, json!({ "status": "setup" }));
        // Held where the build waits for the sandbox to run.
        byo_boat::boat_base_build(REPO.into(), false, None).await.unwrap();
        // Its row names one a moment before the build lets go of its own delete,
        // which would be the one refused (#2699).
        let named = until(15, async || lab.row(Provider::Boat)["sandbox"].as_str().is_some_and(|id| !lab.noted(id))).await;
        assert!(named, "the build never made one");
        let sandbox = lab.row(Provider::Boat)["sandbox"].as_str().unwrap().to_string();
        lab.fake.fault("DELETE", &sandbox, Fault::Refused);
        byo_boat::boat_base_cancel(REPO.into(), None).await.unwrap_err();
        byo_boat::boat_bases(None).await.unwrap();
        assert!(watch_until(15, async || lab.fake.boxes().is_empty()).await, "left {:?}", lab.fake.boxes());
    });
}

#[test]
fn a_save_cancelled_as_the_last_base_goes_leaves_a_base_that_is_there() {
    lab(Provider::Boat, false, async |lab| {
        let (home, kept) = (lab.signed_in("boat"), lab.signed_in("boat"));
        lab.home(Provider::Boat, json!({ "sandbox": home }));
        lab.base(Provider::Boat, json!({ "kept": kept, "loginsDue": true }));
        let deleted = lab.fake.fault("DELETE", &kept, Fault::HeldAfter);
        let watching = tokio::spawn(byo_boat::watch(ade_lib::sink::Sink::new(|_, _| {})));
        met(&deleted, "delete the last base").await;
        byo_boat::boat_base_cancel(REPO.into(), None).await.unwrap();
        deleted.go.notify_one();
        watching.abort();
        let row = lab.row(Provider::Boat);
        let base = row["kept"].as_str().unwrap();
        assert!(lab.fake.boxes().contains_key(base), "the row names {base}, of {:?}", lab.fake.boxes());
        let clean = until(15, async || lab.fake.boxes().keys().all(|b| b == base || *b == home)).await;
        assert!(clean, "left {:?}", lab.fake.boxes());
    });
}

#[test]
fn a_task_forking_a_base_just_replaced_starts_from_the_new_one() {
    lab(Provider::Boat, false, async |lab| {
        let (old, new) = (lab.fake.make("boat"), lab.fake.make("boat"));
        lab.base(Provider::Boat, json!({ "kept": old }));
        let forking = lab.fake.fault("POST", "/fork", Fault::HeldBefore);
        let start = tokio::spawn(byo_boat::boat_start_machine(REPO.into(), None, None));
        met(&forking, "fork the base").await;
        lab.base(Provider::Boat, json!({ "kept": new }));
        lab.fake.drop_box(&old);
        forking.go.notify_one();
        let started = until(15, async || rows().await.len() == 1).await;
        start.abort();
        assert!(started, "the task never got a machine");
    });
}

#[test]
fn a_snapshot_saving_as_its_job_is_cancelled_is_deleted() {
    lab(Provider::Boat, true, async |lab| {
        let home = lab.signed_in("boat");
        lab.home(Provider::Boat, json!({ "sandbox": home }));
        lab.fake.put_snapshot("last", &home);
        lab.base(Provider::Boat, json!({ "snapshot": "last", "loginsDue": true }));
        let saving = lab.fake.fault("POST", "/saved-snapshots", Fault::HeldAfter);
        let watching = tokio::spawn(byo_boat::watch(ade_lib::sink::Sink::new(|_, _| {})));
        met(&saving, "save a snapshot").await;
        byo_boat::boat_base_cancel(REPO.into(), None).await.unwrap();
        saving.go.notify_one();
        watching.abort();
        let mut want = vec!["dray-image".to_string(), "last".to_string()];
        let clean = until(15, async || {
            let mut now = lab.fake.snapshots();
            now.sort();
            want.sort();
            now == want
        })
        .await;
        assert!(clean, "left {:?}", lab.fake.snapshots());
    });
}

#[test]
fn a_sign_in_closed_while_its_sandbox_wakes_leaves_it_stopped() {
    let p = Provider::Instabox;
    lab(p, true, async |lab| {
        let home = lab.fake.make("instabox");
        lab.fake.put(&home, "stopped");
        lab.home(p, json!({ "sandbox": home }));
        let waking = lab.fake.fault("POST", "/start", Fault::HeldBefore);
        let open = tokio::spawn(byo_boat::boat_home_connect(id(p)));
        met(&waking, "wake the sandbox").await;
        let close = tokio::spawn(byo_boat::boat_home_disconnect(id(p)));
        tokio::time::sleep(Duration::from_millis(500)).await;
        waking.go.notify_one();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let rested = until(20, async || lab.fake.boxes()[&home] != "running" && rows().await.is_empty()).await;
        open.abort();
        close.abort();
        assert!(rested, "{:?}, listed {:?}", lab.fake.boxes(), rows().await);
    });
}

#[test]
fn a_finished_sign_in_never_stops_the_sandbox_under_the_next() {
    let p = Provider::Instabox;
    lab(p, true, async |lab| {
        let home = lab.fake.make("instabox");
        lab.home(p, json!({ "sandbox": home }));
        let login = lab.fake.home(&home).join(".cache/dray-login/grok");
        std::fs::create_dir_all(&login).unwrap();
        std::fs::write(login.join("expired"), "").unwrap();
        std::fs::write(login.join("status"), "1").unwrap();
        let stopping = lab.fake.fault("POST", "/suspend", Fault::HeldBefore);
        let settled = tokio::spawn(byo_boat::boat_sign_in_state("grok".into(), id(p)));
        met(&stopping, "stop the sandbox").await;
        let next = tokio::spawn(byo_boat::boat_home_connect(id(p)));
        until(3, async || !rows().await.is_empty()).await;
        stopping.go.notify_one();
        settled.await.unwrap().unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let up = until(20, async || !rows().await.is_empty() && lab.fake.boxes()[&home] == "running").await;
        next.abort();
        assert!(up, "the next one's sandbox is {:?}", lab.fake.boxes());
    });
}

/// A task machine's server, ten minutes idle with one live session. Answers
/// its address.
async fn idle_server() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                ws.next().await;
                let _ = ws.send(Message::text(json!({ "v": ade_lib::serve::PROTOCOL }).to_string())).await;
                while let Some(Ok(frame)) = ws.next().await {
                    let Message::Text(text) = frame else { continue };
                    let call: Value = serde_json::from_str(&text).unwrap();
                    let ok = match (call["cmd"].as_str(), call["args"]["archived"].as_bool()) {
                        (Some("machine_idle"), _) => json!({ "idle": true, "idleSeconds": 700 }),
                        (_, Some(false)) => json!([{ "sessionId": "s", "status": "idle" }]),
                        _ => json!([]),
                    };
                    let _ = ws.send(Message::text(json!({ "id": call["id"], "ok": ok }).to_string())).await;
                }
            });
        }
    });
    url
}

#[test]
fn a_wake_during_an_idle_stop_leaves_the_machine_up() {
    let p = Provider::Instabox;
    lab(p, true, async |lab| {
        let sandbox = lab.fake.make("instabox");
        write_rows(lab, &[("t1", &sandbox, &idle_server().await, p)]);
        let stopping = lab.fake.fault("POST", "/suspend", Fault::HeldBefore);
        let watching = tokio::spawn(byo_boat::watch(ade_lib::sink::Sink::new(|_, _| {})));
        met(&stopping, "stop the idle machine").await;
        let mark = Account::first(p).byo_mark(&sandbox);
        let mut wake = tokio::spawn(async move { byo_boat::resume(&mark).await });
        let early = tokio::time::timeout(Duration::from_secs(5), &mut wake).await;
        stopping.go.notify_one();
        if early.is_err() {
            tokio::time::timeout(Duration::from_secs(40), wake).await.expect("the wake hung").unwrap().unwrap();
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        watching.abort();
        assert_eq!(lab.fake.boxes()[&sandbox], "running", "a wake that answered leaves it running");
    });
}

#[test]
fn one_machine_stuck_waking_holds_up_no_other() {
    let p = Provider::Instabox;
    lab(p, true, async |lab| {
        let (stuck, other) = (lab.fake.make("instabox"), lab.fake.make("instabox"));
        lab.fake.put(&stuck, "stopped");
        lab.fake.put(&other, "stopped");
        let waking = lab.fake.fault("POST", &format!("{stuck}/start"), Fault::HeldBefore);
        let mark = |s: &str| Account::first(p).byo_mark(s);
        let (first, second) = (mark(&stuck), mark(&other));
        let first = tokio::spawn(async move { byo_boat::resume(&first).await });
        met(&waking, "wake the first").await;
        let woke = tokio::time::timeout(Duration::from_secs(15), byo_boat::resume(&second)).await;
        waking.go.notify_one();
        first.abort();
        assert!(woke.is_ok_and(|w| w.is_ok()), "the second waited on the first");
    });
}

#[test]
fn a_machine_woken_at_a_new_address_is_saved_there() {
    let p = Provider::Instabox;
    lab(p, true, async |lab| {
        let sandbox = lab.fake.make("instabox");
        lab.fake.put(&sandbox, "stopped");
        write_rows(lab, &[("t1", &sandbox, "ws://127.0.0.1:9", p)]);
        byo_boat::resume(&Account::first(p).byo_mark(&sandbox)).await.unwrap();
        assert_eq!(machines::load().await[0].url, format!("wss://7317-{sandbox}.instabox.test"));
    });
}

#[cfg(feature = "desktop")]
#[test]
fn the_apps_save_keeps_a_machine_its_server_just_added() {
    let p = Provider::Instabox;
    lab(p, true, async |lab| {
        std::fs::write(lab.home.join("servers.json"), json!([{ "id": "vps", "name": "vps", "url": "ws://127.0.0.1:9" }]).to_string()).unwrap();
        ade_lib::servers::reload().await;
        let mark = Account::first(p).byo_mark("m_1");
        machines::add_unfinished_byo(&mark, p.id(), "token").await.unwrap();
        // The app hasn't reloaded yet.
        ade_lib::servers::rename_server("vps".into(), "box".into()).await.unwrap();
        assert_eq!(rows().await, ["m_1"], "the server's row is gone, and its sandbox with it");
        assert!(machines::load().await.iter().any(|s| s.name == "box"));
        ade_lib::servers::reload().await;
        ade_lib::servers::remove_server(machines::load().await.iter().find(|s| s.byo.is_some()).unwrap().id.clone()).await.unwrap();
        assert!(rows().await.is_empty(), "one removed in the app stays removed");
    });
}

#[cfg(feature = "desktop")]
#[test]
fn a_task_machines_new_address_is_saved() {
    let p = Provider::Instabox;
    lab(p, true, async |lab| {
        write_rows(lab, &[("t1", "m_1", "ws://127.0.0.1:9", p)]);
        ade_lib::servers::reload().await;
        let row = machines::load().await.remove(0);
        let url = idle_server().await;
        ade_lib::servers::set_server_address(row.id, url.clone()).await.unwrap();
        assert_eq!(machines::load().await[0].url, url, "the next launch goes back to the old one");
    });
}

#[test]
fn a_restart_that_can_wait_waits_for_a_build() {
    lab(Provider::Boat, true, async |lab| {
        lab.base(Provider::Boat, json!({ "status": "setup" }));
        let made = lab.fake.fault("POST", "/sandboxes", Fault::HeldAfter);
        byo_boat::boat_base_build(REPO.into(), false, None).await.unwrap();
        met(&made, "make a sandbox").await;
        let closed = ade_lib::session::manager().close_if_idle().await;
        byo_boat::boat_base_cancel(REPO.into(), None).await.unwrap();
        made.go.notify_one();
        assert!(!closed, "the server exited under a build");
    });
}
