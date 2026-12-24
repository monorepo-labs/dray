//! A Dray server killed outright while a provider makes a sandbox or saves a
//! snapshot (#2518), and the next one on its home. Each server is the real
//! binary, stopped with SIGKILL, and whatever the killed one left on the
//! reader's account is named by a file or gone soon after the next one starts.
#![cfg(all(unix, feature = "desktop"))]

use ade_lib::byo_boat::sandbox::{Account, Provider};
use fakes::{Fake, Fault};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

#[path = "../src/byo_boat/fakes.rs"]
#[allow(dead_code)]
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

const REPO: &str = "o/r";
/// So nothing daily is due, and forks a base of its own accord.
const LATER: &str = "2099-01-01T00:00:00Z";
const NOTES: &str = "sandbox-notes.json";

struct Lab {
    root: PathBuf,
    p: Provider,
    fake: Fake,
    server: Option<tokio::process::Child>,
}

impl Lab {
    /// `p`'s account connected, Dray's image saved on it and the reader signed in.
    async fn new(p: Provider) -> Lab {
        let root = std::env::temp_dir().join(format!("dray-byo-crash-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("dray")).unwrap();
        let fake = fakes::start().await;
        let mut lab = Lab { root, p, fake, server: None };
        lab.start().await;
        lab.ask("boat_connect", json!({ "key": fakes::KEY, "provider": p.id() })).await.unwrap();
        lab.kill().await;
        let image = lab.signed_in();
        lab.fake.put_snapshot("dray-image", &image);
        lab.fake.drop_box(&image);
        lab.home(json!({}));
        lab
    }

    fn file(&self, name: &str) -> PathBuf {
        self.root.join("dray").join(name)
    }

    fn read(&self, name: &str) -> Value {
        std::fs::read_to_string(self.file(name)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!([]))
    }

    fn home(&self, more: Value) {
        let at = json!({ "at": "2026-12-23T00:00:00Z" });
        let mut home = json!({ "image": "dray-image", "signedIn": { "github": at, "claude": at }, "keptAt": LATER, "agentsCheckedAt": LATER });
        home.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        std::fs::write(self.file(&Account::first(self.p).file("home")), home.to_string()).unwrap();
    }

    fn base(&self, more: Value) {
        let setup = json!({ "branch": "", "runtime": "", "install": "" });
        let mut base = json!({ "repo": REPO, "status": "ready", "setup": setup, "builtAt": "2026-12-23T00:00:00Z", "keptAt": LATER, "agentsCheckedAt": LATER });
        base.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        std::fs::write(self.file(&Account::first(self.p).file("bases")), json!([base]).to_string()).unwrap();
    }

    fn row(&self) -> Value {
        self.read(&Account::first(self.p).file("bases"))[0].clone()
    }

    /// A sandbox a base job can copy the sign-ins from, omp on it so the job
    /// fetches it from nobody.
    fn signed_in(&self) -> String {
        let id = self.fake.make(self.p.id());
        let bin = self.fake.home(&id).join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["omp", "bun"] {
            std::fs::write(bin.join(name), "#!/bin/sh\necho 9.0.0\n").unwrap();
            std::fs::set_permissions(bin.join(name), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        std::fs::create_dir_all(self.fake.home(&id).join(".codex")).unwrap();
        std::fs::write(self.fake.home(&id).join(".codex/auth.json"), "{}").unwrap();
        id
    }

    async fn start(&mut self) {
        let _ = std::fs::remove_file(self.file("serve-port"));
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.root.join("server.log")).unwrap();
        let mut server = tokio::process::Command::new(env!("CARGO_BIN_EXE_dray"));
        server.arg("--serve").env("HOME", self.root.join("home")).env("DRAY_HOME", self.root.join("dray"));
        server.env("DRAY_NO_ANALYTICS", "1").env("DRAY_VAULT_KEEPER", "passphrase").env("DRAY_FAKE_SERVES", "1");
        for (var, prefix) in [
            ("DRAY_BOAT_API", "boat"),
            ("DRAY_INSTABOX_API", "instabox"),
            ("DRAY_AGENT37_API", "agent37"),
            ("DRAY_AGENT37_SANDBOX", "agent37sb"),
            ("DRAY_E2B_API", "e2b"),
            ("DRAY_E2B_ENVD", "envd"),
        ] {
            server.env(var, format!("{}/{prefix}", self.fake.url));
        }
        server.env_remove("DRAY_SESSION_ID").env_remove("DRAY_BOAT_FORK_BASES");
        server.stdout(log.try_clone().unwrap()).stderr(log).kill_on_drop(true);
        self.server = Some(server.spawn().unwrap());
        assert!(until(60, async || self.file("serve-port").exists()).await, "the server never listened: {}", self.log());
    }

    /// SIGKILL: nothing in the server runs after this.
    async fn kill(&mut self) {
        self.server.take().unwrap().kill().await.unwrap();
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.root.join("server.log")).unwrap_or_default()
    }

    async fn ask(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        let port = std::fs::read_to_string(self.file("serve-port")).unwrap().lines().next().unwrap().to_string();
        let token = std::fs::read_to_string(self.file("serve-token")).unwrap().trim().to_string();
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}")).await.unwrap();
        ws.send(Message::text(json!({ "v": ade_lib::serve::PROTOCOL, "token": token }).to_string())).await.unwrap();
        ws.send(Message::text(json!({ "id": 1, "cmd": cmd, "args": args }).to_string())).await.unwrap();
        while let Some(Ok(frame)) = ws.next().await {
            let Message::Text(text) = frame else { continue };
            let said: Value = serde_json::from_str(&text).unwrap();
            if said["id"] == 1 {
                return if said["err"].is_null() { Ok(said["ok"].clone()) } else { Err(said["err"].clone()) };
            }
        }
        Err("the server went".into())
    }

    /// Asks and leaves the answer: the server is killed before it has one.
    async fn ask_and_leave(&self, cmd: &str, args: Value) {
        let _ = tokio::time::timeout(Duration::from_millis(1500), self.ask(cmd, args)).await;
    }

    /// The next server leaves `boxes` and `snapshots` on the account, and no note.
    async fn next_leaves(&mut self, boxes: &[&str], snapshots: &[&str]) {
        self.start().await;
        let mut want = (boxes.to_vec(), snapshots.to_vec());
        want.0.sort();
        want.1.sort();
        let clean = until(30, async || {
            let mut saved = self.fake.snapshots();
            saved.sort();
            self.fake.boxes().into_keys().collect::<Vec<_>>() == want.0 && saved == want.1
        })
        .await;
        let (left, saved) = (self.fake.boxes(), self.fake.snapshots());
        assert!(clean, "{}: want {want:?}, left {left:?} and {saved:?}, noted {}\n{}", self.p.id(), self.read(NOTES), self.log());
    }

    async fn no_notes(&self) {
        assert!(until(10, async || self.read(NOTES) == json!([])).await, "{}: still noted {}", self.p.id(), self.read(NOTES));
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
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

const CREATES: [(Provider, &str); 4] =
    [(Provider::Boat, "/sandboxes"), (Provider::Instabox, "/v1/machines"), (Provider::Agent37, "/instances"), (Provider::E2b, "/v2/sandboxes")];

#[tokio::test(flavor = "multi_thread")]
async fn killed_with_a_create_unanswered() {
    for (p, create) in CREATES {
        // The provider makes it before the kill, then only after.
        for fault in [Fault::HeldAfter, Fault::HeldBefore] {
            let mut lab = Lab::new(p).await;
            lab.start().await;
            let asked = lab.fake.fault("POST", create, fault);
            tokio::join!(asked.reached(), lab.ask_and_leave("boat_start_machine", json!({ "repo": REPO, "size": null, "provider": p.id() })));
            let note = std::fs::metadata(lab.file(NOTES));
            lab.kill().await;
            asked.release();
            assert!(until(5, async || lab.fake.boxes().len() == 1).await, "{}: never made", p.id());
            lab.next_leaves(&[], &["dray-image"]).await;
            lab.no_notes().await;
            let mode = std::os::unix::fs::PermissionsExt::mode(&note.unwrap().permissions());
            assert_eq!(mode & 0o777, 0o600, "it holds the machine's token");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_with_a_fork_unanswered() {
    for (p, _) in CREATES {
        let mut lab = Lab::new(p).await;
        let kept = lab.signed_in();
        lab.base(json!({ "kept": kept }));
        lab.start().await;
        let asked = lab.fake.fault("POST", "/fork", Fault::HeldAfter);
        tokio::join!(asked.reached(), lab.ask_and_leave("boat_start_machine", json!({ "repo": REPO, "size": null, "provider": p.id() })));
        lab.kill().await;
        asked.release();
        assert_eq!(lab.fake.boxes().len(), 2, "{}: never made", p.id());
        lab.next_leaves(&[&kept], &["dray-image"]).await;
        lab.no_notes().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_with_a_base_builds_sandbox_unanswered() {
    let mut lab = Lab::new(Provider::Boat).await;
    let home = lab.signed_in();
    lab.home(json!({ "sandbox": home }));
    lab.base(json!({ "status": "setup" }));
    lab.start().await;
    let asked = lab.fake.fault("POST", "/fork", Fault::HeldAfter);
    tokio::join!(asked.reached(), lab.ask_and_leave("boat_base_build", json!({ "repo": REPO, "current": false, "provider": "boat" })));
    lab.kill().await;
    asked.release();
    lab.next_leaves(&[&home], &["dray-image"]).await;
    lab.no_notes().await;
    assert_eq!(lab.row()["status"], "failed");
}

/// The server's own `watch` copies the sign-ins into the base and saves it
/// again: `call` is where it is when killed. Answers the lab, the sign-ins
/// sandbox and the base's last save.
async fn killed_saving(p: Provider, method: &str, call: &str, fault: Fault) -> (Lab, String, String) {
    let mut lab = Lab::new(p).await;
    let home = lab.signed_in();
    let last = p.snapshot_name(REPO, "last0000");
    lab.home(json!({ "sandbox": home }));
    lab.fake.put_snapshot(&last, &home);
    lab.base(json!({ "snapshot": last, "loginsDue": true }));
    if p == Provider::Agent37 {
        // Its first save is asked to come again.
        lab.fake.fault(method, call, Fault::HeldAfter).release();
    }
    let asked = lab.fake.fault(method, call.replace("LAST", &last).as_str(), fault);
    lab.start().await;
    tokio::time::timeout(Duration::from_secs(60), asked.met.notified()).await.unwrap_or_else(|_| panic!("{}: never asked {method} {call}\n{}", p.id(), lab.log()));
    lab.kill().await;
    asked.release();
    tokio::time::sleep(Duration::from_millis(300)).await;
    (lab, home, last)
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_with_a_snapshot_saving() {
    for (p, call) in [(Provider::Boat, "/saved-snapshots"), (Provider::Instabox, "/snapshots"), (Provider::Agent37, "/snapshot"), (Provider::E2b, "/snapshots")] {
        for fault in [Fault::HeldAfter, Fault::HeldBefore] {
            let (mut lab, home, last) = killed_saving(p, "POST", call, fault).await;
            assert_eq!(lab.fake.snapshots().len(), 3, "{}: never saved: {:?}", p.id(), lab.fake.snapshots());
            // Held off, or the next server saves the base again.
            lab.base(json!({ "snapshot": last, "sandbox": lab.row()["sandbox"], "status": "building" }));
            lab.next_leaves(&[&home], &["dray-image", &last]).await;
            assert_eq!(lab.row()["snapshot"], json!(last), "{}: the base is still the last one", p.id());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_with_the_new_base_recorded_and_the_last_still_there() {
    let (mut lab, home, last) = killed_saving(Provider::Boat, "DELETE", "/LAST", Fault::HeldBefore).await;
    // The provider took the delete with the kill: put back, as if it hadn't.
    if !lab.fake.snapshots().contains(&last) {
        lab.fake.put_snapshot(&last, &home);
    }
    let now = lab.row()["snapshot"].as_str().unwrap().to_string();
    assert_ne!(now, last, "the new base was recorded");
    lab.next_leaves(&[&home], &["dray-image", &now]).await;
    assert_eq!(lab.row()["snapshot"], json!(now));
}

/// A crash between a file naming something and its note going leaves both.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_file_names_outlives_its_note() {
    let mut lab = Lab::new(Provider::Boat).await;
    let (home, kept) = (lab.signed_in(), lab.signed_in());
    let task = lab.fake.sandbox("boat", "stopped");
    lab.fake.put_snapshot("saved", &home);
    lab.home(json!({ "sandbox": home }));
    lab.base(json!({ "snapshot": "saved", "kept": kept }));
    let machine = json!([{ "id": "t1", "name": "t1", "url": "ws://127.0.0.1:9", "byo": task, "os": "linux" }]);
    std::fs::write(lab.file("servers.json"), machine.to_string()).unwrap();
    let note = |id: &str, noted: Value| json!({ "id": id, "account": "boat", "at": 1, "noted": noted });
    // One in a newer Dray's words stays as it is written.
    let newer = json!({ "id": "n", "account": "boat", "at": 1, "noted": { "volume": "v" }, "more": true });
    let notes = json!([
        note("a", json!({ "sandbox": home })),
        note("b", json!({ "sandbox": kept })),
        note("c", json!({ "sandbox": task })),
        note("d", json!({ "snapshot": "saved" })),
        newer,
    ]);
    std::fs::write(lab.file(NOTES), notes.to_string()).unwrap();
    lab.start().await;
    assert!(until(20, async || lab.read(NOTES) == json!([newer])).await, "still noted {}", lab.read(NOTES));
    assert_eq!(lab.fake.boxes().into_keys().collect::<Vec<_>>(), [home, kept, task]);
    assert!(lab.fake.snapshots().contains(&"saved".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_image_saved_as_the_server_died_is_kept_and_used() {
    let mut lab = Lab::new(Provider::Instabox).await;
    lab.home(json!({ "image": null }));
    std::fs::write(lab.file(NOTES), json!([{ "id": "a", "account": "instabox", "at": 1, "noted": "image" }]).to_string()).unwrap();
    lab.start().await;
    lab.no_notes().await;
    assert_eq!(lab.read(&Account::first(Provider::Instabox).file("home"))["image"], "dray-image");
    assert_eq!(lab.fake.snapshots(), ["dray-image"]);
}
