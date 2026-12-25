//! Calls landing out of order on a base or the sign-ins sandbox (#2462): one
//! provider answer is held while another call goes first.

use super::*;
use fakes::Fake;
use std::sync::atomic::Ordering;

const REPO: &str = "o/r";

/// Runs `body` as test `name` in a process of its own: the fakes' addresses
/// and `DRAY_HOME`, where bases and sign-ins are kept, are process-wide.
pub fn alone<F: std::future::Future<Output = ()>>(name: &str, body: impl FnOnce(Fake) -> F) {
    if std::env::var("DRAY_RACE_TEST").is_ok_and(|n| n == name) {
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        return runtime.block_on(async {
            let fake = fakes::start().await;
            for (var, prefix) in [("DRAY_BOAT_API", "boat"), ("DRAY_E2B_API", "e2b"), ("DRAY_E2B_ENVD", "envd")] {
                std::env::set_var(var, format!("{}/{prefix}", fake.url));
            }
            for p in [Provider::Boat, Provider::E2b] {
                crate::issues::set_credential(&Account::first(p).key_name(), Some(fakes::KEY)).await.unwrap();
            }
            body(fake).await;
        });
    }
    let home = std::env::temp_dir().join(format!("dray-race-{}", uuid::Uuid::new_v4().simple()));
    let module = module_path!().split_once("::").unwrap().1;
    let path = if name.contains("::") { name.to_string() } else { format!("{module}::{name}") };
    let ran = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &path, "--nocapture"])
        .envs([("DRAY_RACE_TEST", name), ("DRAY_NO_ANALYTICS", "1")])
        .env("DRAY_HOME", &home)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    let said = format!("{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
    assert!(ran.status.success() && said.contains("1 passed"), "{said}");
}

fn on(p: Provider) -> Conn {
    Conn { account: Account::first(p), key: fakes::KEY.into() }
}

async fn soon(what: &str, mut holds: impl AsyncFnMut() -> bool) {
    for _ in 0..200 {
        if holds().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never: {what}");
}

async fn saved(p: Account, change: impl FnOnce(&mut BoatBase)) {
    let setup = BaseSetup { branch: String::new(), runtime: String::new(), install: String::new(), workspace: None, apps: Vec::new(), env: Vec::new() };
    save_setup(p, REPO, setup).await.unwrap();
    edit_base(p, REPO, change).await.unwrap();
}

#[test]
fn a_task_starts_from_the_base_a_rebuild_just_saved() {
    alone("a_task_starts_from_the_base_a_rebuild_just_saved", |fake| async move {
        let c = on(Provider::Boat);
        let (old, new) = (fake.sandbox("boat", "stopped"), fake.sandbox("boat", "stopped"));
        saved(c.account, |b| b.kept = Some(old.clone())).await;
        let forks_old = fake.hold(&format!("POST /boat/sandboxes/{old}/fork"));
        let forks_new = fake.hold(&format!("POST /boat/sandboxes/{new}/fork"));
        let start = tokio::spawn(start_machine(REPO.into(), c.account, "default".into(), false));
        forks_old.reached().await;
        edit_base(c.account, REPO, |b| b.kept = Some(new.clone())).await.unwrap();
        c.delete(&old).await.unwrap();
        forks_old.release();
        forks_new.reached().await;
        start.abort();
    });
}

#[test]
fn a_cancel_while_the_logins_are_read_still_stops_the_sign_ins_sandbox() {
    alone("a_cancel_while_the_logins_are_read_still_stops_the_sign_ins_sandbox", |fake| async move {
        let c = on(Provider::Boat);
        let (home, base) = (fake.sandbox("boat", "stopped"), fake.sandbox("boat", "running"));
        edit_home(c.account, |h| h.sandbox = Some(home.clone())).await.unwrap();
        let reads = fake.hold(&format!("POST /boat/sandboxes/{home}/commands"));
        let build = tokio::spawn({
            let c = c.clone();
            async move { copy_logins(&c, &base).await }
        });
        reads.reached().await;
        build.abort();
        reads.release();
        soon("the sandbox stops", async || c.get(&home).await.unwrap().stopped()).await;
        assert_eq!(READING_HOME.of(c.account).load(Ordering::SeqCst), 0, "a count left up keeps every later stop off");
    });
}

#[test]
fn a_sign_in_keeps_its_sandbox_while_a_base_forks_from_it() {
    alone("a_sign_in_keeps_its_sandbox_while_a_base_forks_from_it", |fake| async move {
        let c = on(Provider::E2b);
        let home = fake.sandbox("e2b", "stopped");
        edit_home(c.account, |h| h.sandbox = Some(home.clone())).await.unwrap();
        saved(c.account, |_| {}).await;
        let base = base_of(&read_bases(c.account).await, REPO).cloned().unwrap();
        let (forks, pauses) = (fake.hold(&format!("POST /e2b/sandboxes/{home}/fork")), fake.hold(&format!("POST /e2b/sandboxes/{home}/pause")));
        let build = tokio::spawn({
            let c = c.clone();
            async move { base_sandbox(&c, REPO, &base, false).await.map(|m| m.id) }
        });
        forks.reached().await;
        // What every sign-in opens with.
        let sign_in = tokio::spawn({
            let c = c.clone();
            async move {
                let _one = OPENING.of(c.account).lock_owned().await;
                home_up(&c, &|_: &str| {}).await
            }
        });
        tokio::time::sleep(Duration::from_millis(500)).await;
        forks.release();
        pauses.reached().await;
        pauses.release();
        sign_in.await.unwrap().unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        build.abort();
        assert!(c.get(&home).await.unwrap().running(), "the sandbox was stopped under the sign-in");
    });
}

#[test]
fn a_cancel_answering_late_leaves_a_deleted_base_deleted() {
    alone("a_cancel_answering_late_leaves_a_deleted_base_deleted", |fake| async move {
        let c = on(Provider::Boat);
        let sandbox = fake.sandbox("boat", "running");
        saved(c.account, |b| (b.status, b.sandbox) = (BaseStatus::Building, Some(sandbox.clone()))).await;
        let deletes = fake.hold(&format!("DELETE /boat/sandboxes/{sandbox}"));
        let cancel = tokio::spawn(boat_base_cancel(REPO.into(), None));
        deletes.reached().await;
        boat_base_delete(REPO.into(), None).await.unwrap();
        deletes.release();
        let _ = cancel.await.unwrap();
        assert!(read_bases(c.account).await.is_empty());
    });
}

#[test]
fn a_cancel_answering_late_leaves_the_next_build_alone() {
    alone("a_cancel_answering_late_leaves_the_next_build_alone", |fake| async move {
        let c = on(Provider::Boat);
        let sandbox = fake.sandbox("boat", "running");
        saved(c.account, |b| (b.status, b.sandbox) = (BaseStatus::Building, Some(sandbox.clone()))).await;
        let deletes = fake.hold(&format!("DELETE /boat/sandboxes/{sandbox}"));
        let cancel = tokio::spawn(boat_base_cancel(REPO.into(), None));
        deletes.reached().await;
        // The next build, as `start` records one.
        edit_base(c.account, REPO, |b| (b.status, b.sandbox) = (BaseStatus::Building, None)).await.unwrap();
        let build = tokio::spawn(std::future::pending::<()>());
        builds().push((build_key(c.account, REPO), build.abort_handle()));
        deletes.release();
        cancel.await.unwrap().unwrap();
        assert_eq!(read_bases(c.account).await[0].status, BaseStatus::Building);
        boat_base_delete(REPO.into(), None).await.unwrap();
        assert!(build.await.unwrap_err().is_cancelled(), "a delete left the build to save the base again");
    });
}

#[test]
fn a_sandbox_nothing_names_yet_holds_off_a_restart() {
    alone("a_sandbox_nothing_names_yet_holds_off_a_restart", |fake| async move {
        let c = on(Provider::Boat);
        let base = fake.sandbox("boat", "stopped");
        let (made, loose) = fork(&c, &base, "default", false).await.unwrap();
        // Long enough for the ask's own task to end.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(busy(), "a restart now would leave {made} with nothing naming it");
        let deletes = fake.hold(&format!("DELETE /boat/sandboxes/{made}"));
        drop(loose);
        assert!(busy(), "a restart now would come before the delete");
        deletes.reached().await;
        assert!(busy());
        deletes.release();
        soon("the delete ends", async || !busy()).await;
        assert!(!fake.boxes().contains_key(&made));

        let (_, loose) = fork(&c, &base, "default", false).await.unwrap();
        loose.kept();
        soon("one a file names lets go", async || !busy()).await;
    });
}

#[test]
fn an_update_cut_off_leaves_the_next_jobs_sandbox_alone() {
    alone("an_update_cut_off_leaves_the_next_jobs_sandbox_alone", |fake| async move {
        let c = on(Provider::Boat);
        let (left, next) = (fake.sandbox("boat", "running"), fake.sandbox("boat", "running"));
        saved(c.account, |b| {
            (b.status, b.job, b.sandbox) = (BaseStatus::Building, Some(BaseJob::UpdateAgents), Some(left.clone()));
        })
        .await;
        let path = bases_path(c.account).await.unwrap();
        // One thread, so the cleanup it leaves behind runs only once the next
        // job has named its own sandbox.
        let (was, now) = (left.clone(), next.clone());
        tokio::task::spawn_blocking(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
                drop_cut_off_agents(&c).await;
                std::fs::write(&path, std::fs::read_to_string(&path).unwrap().replace(&was, &now)).unwrap();
                tokio::time::sleep(Duration::from_secs(1)).await;
            });
        })
        .await
        .unwrap();
        assert!(fake.boxes().contains_key(&next), "the next job's sandbox was deleted under it");
        assert!(!fake.boxes().contains_key(&left), "the one left is still billing");
        assert_eq!(read_bases(Account::first(Provider::Boat)).await[0].sandbox.as_deref(), Some(next.as_str()));
    });
}

/// Each script's shell is slow to start, and the last run's verdict is there
/// to be read meanwhile (#2703).
#[cfg(target_os = "linux")]
#[test]
fn a_script_slow_to_start_is_never_read_off_its_last_run() {
    alone("a_script_slow_to_start_is_never_read_off_its_last_run", |fake| async move {
        let c = on(Provider::Boat);
        let id = fake.sandbox("boat", "running");
        let home = fake.home(&id);
        let write = |path: &str, text: &str| {
            let path = home.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let profile = std::fs::read_to_string(home.join(".bash_profile")).unwrap();
        let slow = "case \"$(tr '\\0' ' ' </proc/$$/cmdline)\" in *clone.sh* | *login.sh*) sleep 3 ;; *run.sh*) sleep 7 ;; esac\n";
        write(".bash_profile", &format!("{profile}{slow}"));
        write(".gitconfig", "[url \"file:///nowhere/\"]\n\tinsteadOf = https://github.com/\n");

        write(".cache/dray-base/clone.status", "done\n");
        assert!(clone_onto(&c, &id, REPO, "", 60).await.unwrap().is_err(), "the last clone's done was read");

        std::fs::create_dir_all(home.join("dray/r")).unwrap();
        write(".cache/dray-base/install.status", "oom\n");
        assert!(run_step(&c, &id, REPO, "install", "true").await.is_ok(), "the last run's oom was read");

        // Up until its link is read, as a login waiting on the reader is.
        let grok = "#!/bin/sh\necho 'https://accounts.x.ai/new ABCD-EFGH'\nfor _ in $(seq 600); do [ -s ~/.cache/dray-login/grok/url ] && exit; sleep 0.1; done\n";
        write(".local/bin/grok", grok);
        std::fs::set_permissions(home.join(".local/bin/grok"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        write(".cache/dray-login/grok/url", "https://accounts.x.ai/old");
        write(".cache/dray-login/grok/status", "done\n");
        edit_home(c.account, |h| h.sandbox = Some(id.clone())).await.unwrap();
        let (_, link) = open_sign_in(&c, agent_of("grok").unwrap(), &|_: &str| {}, &|| true).await.unwrap();
        assert_eq!(link.url, "https://accounts.x.ai/new", "the last sign-in's link was read");
    });
}
