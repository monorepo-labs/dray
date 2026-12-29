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
                drop_cut_off_upkeep(&c).await;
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
        std::fs::create_dir_all(home.join(".local/bin")).unwrap();
        crate::test_script::script(&home.join(".local/bin/grok"), grok);
        write(".cache/dray-login/grok/url", "https://accounts.x.ai/old");
        write(".cache/dray-login/grok/status", "done\n");
        edit_home(c.account, |h| h.sandbox = Some(id.clone())).await.unwrap();
        let (_, link) = open_sign_in(&c, agent_of("grok").unwrap(), &|_: &str| {}, &|| true).await.unwrap();
        assert_eq!(link.url, "https://accounts.x.ai/new", "the last sign-in's link was read");
    });
}

/// Has the newest Dray out read as `stable`, and `beta` on that channel.
async fn releases(stable: &'static str, beta: &'static str) {
    let body = |v: &str| -> &'static str { Box::leak(format!(r#"{{"version":"{v}"}}"#).into_boxed_str()) };
    let (stable, beta) = (body(stable), body(beta));
    let routes = vec![("/stable.json", 200, stable), ("/rune-beta.json", 200, beta), ("/cli-stable.json", 200, stable), ("/cli-beta.json", 200, beta)];
    std::env::set_var("DRAY_RELEASE_MANIFESTS", crate::releases::tests::stub(routes).await.0);
}

/// Puts a Dray on sandbox `id` whose `dray update` lands `lands`, or fails
/// where that is empty, and which starts unless it is `starts_not`; and a
/// Claude Code whose updater works.
fn with_dray(fake: &Fake, id: &str, has: &str, lands: &str, starts_not: &str) {
    let bin = fake.home(id).join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(fake.home(id).join(".dray")).unwrap();
    let put = |name: &str, body: &str| crate::test_script::script(&bin.join(name), &format!("#!/bin/sh\n{body}\n"));
    put("dray-serve", &format!("echo dray-serve {has}"));
    let update = match lands {
        "" => "echo no network; exit 1".to_string(),
        v => format!("echo \"$3\" >~/channel; printf '#!/bin/sh\\necho dray-serve {v}\\n' >~/new; chmod +x ~/new; mv ~/new ~/.local/bin/dray-serve"),
    };
    // By hand it starts only once the old server is gone, which holds the port.
    let serve = format!("dray-serve | grep -q ' {starts_not}$' || echo 1 >~/.dray/serve-port");
    put("dray", &format!("[ \"$2\" = start ] && [ -e ~/.fake-stopped ] && {{ {serve}; }}\n[ \"$1\" = update ] || exit 0\n{update}"));
    put("systemctl", &format!("[ -e ~/no-systemd ] && exit 1\ncase \"$*\" in *restart*) {serve} ;; esac"));
    // Nothing here is worth a real wait.
    put("sleep", "exit 0");
    // Every agent, or a host that has one would have its own updater run.
    for agent in AGENTS.iter().filter(|a| a.harness.is_some()) {
        put(agent.bin, "exit 1");
    }
    put("claude", "f=~/claude-version; [ \"$1\" = --version ] || echo 9999.0.0 >$f; cat $f 2>/dev/null || echo 2.1.0");
    put("bun", "echo 1.9.0");
}

fn agents_on(version: &str) -> Option<BaseAgents> {
    let one = |v: &str| agents::Versions::from([("claude_code".to_string(), v.to_string())]);
    Some(BaseAgents { on: one(version), latest: one("2.1.0"), ..Default::default() })
}

const BUILT: &str = "2026-12-01T00:00:00Z";

/// A base kept as a stopped sandbox with Dray 0.32.0 and Claude Code 2.1.0 on it.
async fn old_base(fake: &Fake, lands: &str, starts_not: &str) -> String {
    let id = fake.sandbox("boat", "stopped");
    with_dray(fake, &id, "0.32.0", lands, starts_not);
    saved(Account::first(Provider::Boat), |b| {
        (b.status, b.kept, b.built_at) = (BaseStatus::Ready, Some(id.clone()), Some(BUILT.into()));
        (b.dray, b.agents) = (Some("0.32.0".into()), agents_on("2.1.0"));
    })
    .await;
    id
}

/// Runs the daily check as if a day had passed, to the end of what it starts.
/// Whether it started a job on the base.
async fn a_day_on(c: &Conn) -> bool {
    edit_bases(c.account, |all| all.iter_mut().for_each(|b| b.agents_checked_at = None)).await.unwrap();
    edit_home(c.account, |h| h.agents_checked_at = None).await.unwrap();
    agents_due(c).await;
    let started = !builds().is_empty();
    soon("the job ends", async || !builds().iter().any(|(_, h)| !h.is_finished()) && !home_updating(c.account)).await;
    builds().clear();
    started
}

async fn the_base(c: &Conn) -> BoatBase {
    read_bases(c.account).await.remove(0)
}

#[cfg(target_os = "linux")]
#[test]
fn the_daily_check_saves_dray_and_the_agents_at_once() {
    alone("the_daily_check_saves_dray_and_the_agents_at_once", |fake| async move {
        let c = on(Provider::Boat);
        releases("0.36.3", "0.37.0-beta.1").await;
        old_base(&fake, "0.36.3", "never").await;
        edit_base(c.account, REPO, |b| b.agents.as_mut().unwrap().latest = agents_on("9999.0.0").unwrap().on).await.unwrap();
        crate::agent_upkeep::set_auto_update_agents(false).await.unwrap();
        assert!(!a_day_on(&c).await, "the switch is off");
        crate::agent_upkeep::set_auto_update_agents(true).await.unwrap();
        assert!(a_day_on(&c).await);
        let base = the_base(&c).await;
        assert_eq!((base.status, base.job, base.error.as_deref()), (BaseStatus::Ready, None, None));
        assert_eq!(base.dray.as_deref(), Some("0.36.3"));
        assert_eq!(base.agents.as_ref().unwrap().on["claude_code"], "9999.0.0");
        assert_eq!(base.dray_tried, None, "it landed");
        assert_eq!(base.built_at.as_deref(), Some(BUILT), "no build");
        assert_eq!(fake.snapshots(), [base.snapshot.unwrap()], "saved once");
        assert!(!a_day_on(&c).await, "nothing is behind now");
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_dray_that_wont_update_holds_up_no_agent_and_is_not_tried_daily() {
    alone("a_dray_that_wont_update_holds_up_no_agent_and_is_not_tried_daily", |fake| async move {
        let c = on(Provider::Boat);
        releases("0.36.3", "0.36.3").await;
        old_base(&fake, "", "never").await;
        edit_base(c.account, REPO, |b| b.agents.as_mut().unwrap().latest = agents_on("9999.0.0").unwrap().on).await.unwrap();
        assert!(a_day_on(&c).await);
        let base = the_base(&c).await;
        assert_eq!((base.status, base.dray.as_deref(), base.dray_tried.as_deref()), (BaseStatus::Ready, Some("0.32.0"), Some("0.36.3")));
        assert_eq!(base.agents.as_ref().unwrap().on["claude_code"], "9999.0.0");
        assert_eq!(fake.snapshots().len(), 1);
        assert!(!a_day_on(&c).await, "that release failed");
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_dray_that_wont_start_leaves_the_base_as_it_was() {
    alone("a_dray_that_wont_start_leaves_the_base_as_it_was", |fake| async move {
        let c = on(Provider::Boat);
        releases("0.36.3", "0.36.3").await;
        let kept = old_base(&fake, "0.36.3", "0.36.3").await;
        // No agent to save for.
        edit_base(c.account, REPO, |b| b.agents.as_mut().unwrap().on.clear()).await.unwrap();
        std::fs::remove_file(fake.home(&kept).join(".local/bin/claude")).unwrap();
        assert!(a_day_on(&c).await);
        let base = the_base(&c).await;
        assert_eq!((base.status, base.error, base.kept.as_deref()), (BaseStatus::Ready, None, Some(kept.as_str())));
        assert_eq!((base.dray.as_deref(), base.dray_tried.as_deref()), (Some("0.32.0"), Some("0.36.3")));
        soon("the copy goes", async || fake.boxes().len() == 1).await;
        assert!(!a_day_on(&c).await, "that release failed");
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_save_that_failed_is_tried_again_the_day_after() {
    alone("a_save_that_failed_is_tried_again_the_day_after", |fake| async move {
        let c = on(Provider::Boat);
        releases("0.36.3", "0.36.3").await;
        let kept = old_base(&fake, "0.36.3", "never").await;
        edit_base(c.account, REPO, |b| b.agents.as_mut().unwrap().latest = agents_on("9999.0.0").unwrap().on).await.unwrap();
        fake.fault("POST", "/boat/saved-snapshots", fakes::Fault::Refused);
        assert!(a_day_on(&c).await);
        let base = the_base(&c).await;
        assert_eq!((base.status, base.kept.as_deref(), base.dray.as_deref()), (BaseStatus::Ready, Some(kept.as_str()), Some("0.32.0")));
        assert!(a_day_on(&c).await, "neither release failed");
        let base = the_base(&c).await;
        assert_eq!((base.dray.as_deref(), base.agents.unwrap().on["claude_code"].as_str()), (Some("0.36.3"), "9999.0.0"));
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_good_dray_goes_the_day_after_without_the_agent_that_broke() {
    alone("a_good_dray_goes_the_day_after_without_the_agent_that_broke", |fake| async move {
        let c = on(Provider::Boat);
        releases("0.36.3", "0.36.3").await;
        let kept = old_base(&fake, "0.36.3", "never").await;
        let bin = fake.home(&kept).join(".local/bin");
        crate::test_script::script(&bin.join("codex"), "#!/bin/sh\n[ \"$1\" = --version ] || touch ~/lost\n[ -e ~/lost ] || echo codex-cli 0.1.0\n");
        edit_base(c.account, REPO, |b| {
            let agents = b.agents.as_mut().unwrap();
            agents.latest = agents_on("9999.0.0").unwrap().on;
            agents.latest.insert("codex".into(), "9999.0.0".into());
        })
        .await
        .unwrap();
        assert!(a_day_on(&c).await);
        let base = the_base(&c).await;
        assert_eq!((base.dray.as_deref(), base.dray_tried, base.kept.as_deref()), (Some("0.32.0"), None, Some(kept.as_str())));
        assert!(a_day_on(&c).await);
        let base = the_base(&c).await;
        assert_eq!((base.dray.as_deref(), base.status), (Some("0.36.3"), BaseStatus::Ready));
        assert_eq!(base.agents.unwrap().on, agents::Versions::from([("claude_code".into(), "9999.0.0".into()), ("codex".into(), "0.1.0".into())]));
        assert!(!a_day_on(&c).await);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn the_daily_check_updates_dray_on_a_resting_sign_ins_sandbox() {
    alone("the_daily_check_updates_dray_on_a_resting_sign_ins_sandbox", |fake| async move {
        let c = on(Provider::Boat);
        releases("0.36.3", "0.37.0-beta.1").await;
        crate::agent_upkeep::set_dray_beta(true).await.unwrap();
        let id = fake.sandbox("boat", "running");
        with_dray(&fake, &id, "0.32.0", "0.37.0-beta.1", "never");
        edit_home(c.account, |h| (h.sandbox, h.dray, h.agents) = (Some(id.clone()), Some("0.32.0".into()), Some(BaseAgents::default()))).await.unwrap();
        a_day_on(&c).await;
        assert_eq!(read_home(c.account).await.dray.as_deref(), Some("0.32.0"), "a sign-in may be using it");
        fake.put(&id, "stopped");
        a_day_on(&c).await;
        let home = read_home(c.account).await;
        assert_eq!((home.dray.as_deref(), home.dray_tried), (Some("0.37.0-beta.1"), None));
        assert_eq!(std::fs::read_to_string(fake.home(&id).join("channel")).unwrap().trim(), "beta");
        soon("it rests again", async || c.get(&id).await.unwrap().stopped()).await;

        // With no systemd, and the old server up again with the sandbox.
        with_dray(&fake, &id, "0.32.0", "0.37.0-beta.1", "never");
        std::fs::write(fake.home(&id).join("no-systemd"), "").unwrap();
        edit_home(c.account, |h| h.dray = Some("0.32.0".into())).await.unwrap();
        a_day_on(&c).await;
        assert_eq!(read_home(c.account).await.dray.as_deref(), Some("0.37.0-beta.1"));
        soon("it rests again", async || c.get(&id).await.unwrap().stopped()).await;

        // One that won't start is no copy to throw away: the old Dray goes back.
        with_dray(&fake, &id, "0.32.0", "0.37.0-beta.1", "0.37.0-beta.1");
        edit_home(c.account, |h| h.dray = Some("0.32.0".into())).await.unwrap();
        a_day_on(&c).await;
        let home = read_home(c.account).await;
        assert_eq!((home.dray.as_deref(), home.dray_tried.as_deref()), (Some("0.32.0"), Some("0.37.0-beta.1")));
        assert!(std::fs::read_to_string(fake.home(&id).join(".local/bin/dray-serve")).unwrap().contains("0.32.0"));
    });
}

/// Has `tar` on sandbox `id` run `body` after noting the call: a shell function,
/// so it stands in front of the host's own.
fn with_tar(fake: &Fake, id: &str, body: &str) {
    let profile = fake.home(id).join(".bash_profile");
    let text = std::fs::read_to_string(&profile).unwrap();
    let text = text.split("tar()").next().unwrap();
    std::fs::write(&profile, format!("{text}tar() {{ echo >>~/tars; {body}; }}\n")).unwrap();
}

fn tars(fake: &Fake, id: &str) -> usize {
    std::fs::read_to_string(fake.home(id).join("tars")).unwrap_or_default().lines().count()
}

/// A sign-ins sandbox holding a login, and a good base with its last build's
/// steps on it.
async fn signed_in_base(fake: &Fake) -> (String, String) {
    let p = Account::first(Provider::Boat);
    let (home, kept) = (fake.sandbox("boat", "stopped"), fake.sandbox("boat", "stopped"));
    std::fs::create_dir_all(fake.home(&home).join(".codex")).unwrap();
    std::fs::write(fake.home(&home).join(".codex/auth.json"), "new").unwrap();
    edit_home(p, |h| h.sandbox = Some(home.clone())).await.unwrap();
    saved(p, |b| {
        (b.status, b.kept, b.built_at) = (BaseStatus::Ready, Some(kept.clone()), Some(BUILT.into()));
        b.steps = vec![BuildStep { name: "Install".into(), detail: None, state: StepState::Done, log: None }];
    })
    .await;
    (home, kept)
}

/// Waits on the row: it says a job runs before the job's handle is kept.
async fn job_ends(c: &Conn) {
    soon("the job ends", async || the_base(c).await.job.is_none()).await;
}

/// The first read after a wake packs everything and still exits 1 (#2822).
#[cfg(unix)]
#[test]
fn a_sign_ins_read_that_fails_after_a_wake_is_tried_again() {
    alone("a_sign_ins_read_that_fails_after_a_wake_is_tried_again", |fake| async move {
        let c = on(Provider::Boat);
        let (home, _) = signed_in_base(&fake).await;
        let base = fake.sandbox("boat", "running");
        with_tar(&fake, &home, "command tar \"$@\"; [ $(wc -l <~/tars) -gt 1 ]");
        assert!(copy_logins(&c, &base).await.unwrap());
        assert_eq!(tars(&fake, &home), 2);
        assert_eq!(std::fs::read_to_string(fake.home(&base).join(".codex/auth.json")).unwrap(), "new");
        assert!(c.get(&home).await.unwrap().stopped(), "it rests again");

        with_tar(&fake, &home, "echo secret; return 1");
        assert_eq!(copy_logins(&c, &base).await.unwrap_err(), "Couldn't read the sign-ins on Boat.");
        assert_eq!(tars(&fake, &home), 2 + READ_TRIES, "no more tries than that");
    });
}

#[cfg(unix)]
#[test]
fn a_sign_ins_job_nobody_asked_for_leaves_a_good_base_as_it_was() {
    alone("a_sign_ins_job_nobody_asked_for_leaves_a_good_base_as_it_was", |fake| async move {
        let c = on(Provider::Boat);
        let (home, kept) = signed_in_base(&fake).await;
        with_tar(&fake, &home, "return 1");
        // As a build whose own copy failed leaves it.
        edit_base(c.account, REPO, |b| b.logins_due = true).await.unwrap();
        let was = the_base(&c).await;
        copy_logins_due(&c).await;
        assert_eq!(the_base(&c).await.job, Some(BaseJob::SignIns));
        job_ends(&c).await;
        assert_eq!(tars(&fake, &home), READ_TRIES);
        let base = the_base(&c).await;
        assert_eq!((base.status, &base.error, &base.steps), (BaseStatus::Ready, &None, &was.steps));
        assert!(base.logins_due && base.kept.as_deref() == Some(kept.as_str()));
        copy_logins_due(&c).await;
        assert_eq!(the_base(&c).await.job, None, "not again at once");

        // The reader signs in: that one starts at once, and says it failed.
        logins_changed(&c).await.unwrap();
        soon("the asked job", async || the_base(&c).await.job == Some(BaseJob::SignIns)).await;
        job_ends(&c).await;
        let base = the_base(&c).await;
        assert_eq!((base.status, base.error.as_deref()), (BaseStatus::Failed, Some("Couldn't read the sign-ins on Boat.")));
        assert_eq!(base.steps[1].state, StepState::Failed);

        // One nobody asked for, on a failed base, mends it where it works.
        with_tar(&fake, &home, "command tar \"$@\"");
        edit_base(c.account, REPO, |b| b.logins_due = true).await.unwrap();
        copy_logins_due(&c).await;
        job_ends(&c).await;
        let base = the_base(&c).await;
        assert_eq!((base.status, base.error, base.logins_due), (BaseStatus::Ready, None, false));
    });
}

/// A sign-in finished during another job is still the reader's, once that ends.
#[cfg(unix)]
#[test]
fn a_sign_in_during_a_build_shows_its_failure_after() {
    alone("a_sign_in_during_a_build_shows_its_failure_after", |fake| async move {
        let c = on(Provider::Boat);
        let (home, _) = signed_in_base(&fake).await;
        with_tar(&fake, &home, "return 1");
        edit_base(c.account, REPO, |b| b.status = BaseStatus::Building).await.unwrap();
        logins_changed(&c).await.unwrap();
        edit_base(c.account, REPO, |b| b.status = BaseStatus::Ready).await.unwrap();
        copy_logins_due(&c).await;
        job_ends(&c).await;
        assert_eq!(the_base(&c).await.status, BaseStatus::Failed);
    });
}

#[test]
fn a_sign_ins_copy_cut_off_by_a_restart_stays_due_on_a_ready_base() {
    alone("a_sign_ins_copy_cut_off_by_a_restart_stays_due_on_a_ready_base", |fake| async move {
        let c = on(Provider::Boat);
        signed_in_base(&fake).await;
        edit_base(c.account, REPO, |b| (b.status, b.job) = (BaseStatus::Building, Some(BaseJob::SignIns))).await.unwrap();
        let base = boat_bases(None).await.unwrap().remove(0);
        assert_eq!((base.status, base.job, base.error, base.logins_due), (BaseStatus::Ready, None, None, true));
    });
}

#[test]
fn a_sign_ins_wait_doubles_to_a_day() {
    let mut wait = LoginsWait { asked: true, held: None };
    assert!(wait.over());
    let mut waits = Vec::new();
    for _ in 0..10 {
        wait = wait.longer();
        assert!(!wait.over() && !wait.asked);
        waits.push(wait.held.unwrap().1.as_secs() / 60);
    }
    assert_eq!(waits, [10, 20, 40, 80, 160, 320, 640, 1280, 1440, 1440]);
}

/// A look over every machine leaves a stopped sandbox stopped and says so; a
/// request for that one machine wakes it (#2813).
#[test]
fn only_a_request_for_one_machine_wakes_a_stopped_sandbox() {
    alone("only_a_request_for_one_machine_wakes_a_stopped_sandbox", |fake| async move {
        use crate::orchestration::elsewhere::{forward_to, list_everywhere, locate, prepare, Located};
        use dray_proto::{ListSessions, Request, Response};
        // Or the wake waits 30s for a dray-serve the fake sandbox never runs.
        std::env::set_var("DRAY_FAKE_SERVES", "1");
        let id = fake.sandbox("boat", "stopped");
        let row = json!({ "id": "m1", "name": "box", "url": server_in(&fake, &id).await, "byo": id });
        let saved: Saved = serde_json::from_value(row).unwrap();
        machines::save(|_| vec![saved.clone()]).await.unwrap();
        let state = || fake.boxes()[&id].clone();
        let all = || ListSessions { all: true, project_path: None, parent_session_id: None };

        let Response::Listed { unanswered, .. } = list_everywhere(all()).await.unwrap() else { panic!("not a listing") };
        assert_eq!(unanswered, ["box: its sandbox is stopped"]);
        assert_eq!(locate("nobody").await, Located::Missing(vec![("box".into(), "box: its sandbox is stopped".into())]));
        let listed = machines::list().await;
        assert_eq!((listed[0].status, &listed[0].error), ("stopped", &None));
        assert_eq!(state(), "stopped", "no look woke it");

        // Off the list, so the wake can't move it from its stand-in address.
        machines::save(|_| Vec::new()).await.unwrap();
        let forward = prepare(Request::ListSessions(all())).await.unwrap();
        assert!(matches!(forward_to(&saved, &forward).await.unwrap(), Response::Listed { .. }));
        assert_eq!(state(), "running", "a request for it did");
    });
}

/// The Dray server inside sandbox `id`, hanging up unless the sandbox runs.
async fn server_in(fake: &Fake, id: &str) -> String {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (fake, id) = (fake.clone(), id.to_string());
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            if fake.boxes()[&id] != "running" {
                continue;
            }
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                ws.next().await;
                ws.send(Message::text(json!({ "v": crate::serve::PROTOCOL }).to_string())).await.unwrap();
                while let Some(Ok(asked)) = ws.next().await {
                    if asked.is_text() {
                        let ok = dray_proto::Response::Listed { sessions: Vec::new(), unanswered: Vec::new() };
                        ws.send(Message::text(json!({ "id": 1, "ok": ok }).to_string())).await.unwrap();
                    }
                }
            });
        }
    });
    url
}
