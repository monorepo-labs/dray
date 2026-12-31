//! A page whose process dies. In a process of its own: the client's folders are the process's.

#![cfg(target_os = "linux")]

mod rig;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::json;
use ui_pages::{Chromium, Event};

use rig::{Rig, site};

fn read(pid: &str, file: &str) -> String {
    let bytes = std::fs::read(format!("/proc/{pid}/{file}")).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The pages' processes of the engine under `root`: what its sandboxed zygote started.
fn processes(root: &Path) -> Vec<String> {
    let root = root.display().to_string();
    let all = std::fs::read_dir("/proc").unwrap().flatten();
    let pids = all.map(|d| d.file_name().to_string_lossy().into_owned());
    pids.filter(|pid| read(pid, "cmdline").starts_with(&root))
        .filter(|pid| {
            let stat = read(pid, "stat");
            let parent = stat.rsplit(") ").next().and_then(|rest| rest.split(' ').nth(1));
            let parent = read(parent.unwrap_or_default(), "cmdline");
            parent.contains("--type=zygote") && !parent.contains("--no-zygote-sandbox")
        })
        .collect()
}

/// Kills every page's process but one, those kept ready for the next page too.
fn kill(root: &Path, spared: &str) {
    let pids = processes(root).into_iter().filter(|pid| pid != spared);
    let _ = Command::new("kill").arg("-9").args(pids).status();
}

/// The clock ticks a process has run for.
fn ticks(pid: &str) -> u64 {
    let stat = read(pid, "stat");
    let fields = stat.rsplit(") ").next().unwrap_or_default().split(' ');
    fields.skip(11).take(2).filter_map(|n| n.parse::<u64>().ok()).sum()
}

impl Rig {
    /// The process of a tab's page: the one that works while the page does.
    fn process(&mut self, root: &Path, tab: u64) -> String {
        let before: Vec<_> = processes(root).into_iter().map(|pid| (ticks(&pid), pid)).collect();
        self.eval(tab, "{ const start = Date.now(); while (Date.now() - start < 500); }");
        let worked = before
            .into_iter()
            .max_by_key(|(was, pid)| ticks(pid).saturating_sub(*was));
        worked.expect("a page's process").1
    }

    fn crash(&mut self, tab: u64, root: &Path, spared: &str) {
        kill(root, spared);
        self.until("crash", |r| r.pages.crashed(tab).then_some(()));
    }

    /// The tab shows a page that answers.
    fn alive(&mut self, tab: u64) {
        self.until("page after the crash", |r| {
            let loading = r.pages.tab(tab).is_none_or(|t| t.loading);
            (!loading && !r.pages.crashed(tab)).then_some(())
        });
        assert_eq!(self.pages.error(tab), None);
        assert_eq!(self.eval(tab, "1 + 1"), 2);
    }
}

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_crashed_page_says_so_until_another_takes_its_place() {
    let root = std::env::temp_dir().join(format!("ui-pages-crash-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut r = Rig::new(&root, &site());
    r.pages.download();
    let start = Instant::now();
    while !matches!(r.pages.chromium(), Chromium::Ready { .. }) {
        assert!(start.elapsed() < Duration::from_secs(60), "no engine");
        r.wait(50);
    }
    let other = r.open("profile-default", "/other");
    let others = r.process(&root, other);
    let tab = r.pages.open("profile-default", "about:blank").unwrap();
    r.pages.show(&[tab]);
    r.pages.host_mut().embed_resize(tab, 800.0, 600.0, 1.0);
    r.loaded(tab);
    // Of another site than the other tab, so in a process of its own.
    let site = r.site.replace("127.0.0.1", "localhost");
    r.pages.navigate(tab, &format!("{site}/one")).unwrap();
    r.until("page", |r| {
        r.pages.tab(tab).filter(|t| t.title == "/one" && !t.loading).map(|_| ())
    });
    // A call that is out is answered at once, and so is one made since.
    let out = json!({ "expression": "new Promise(() => {})", "awaitPromise": true });
    let out = r.pages.cdp(tab, "Runtime.evaluate", out).unwrap();
    r.crash(tab, &root, &others);
    r.until("answer", |r| {
        let failed = |e: &Event| matches!(e, Event::Answered { call, reply: Err(_) } if *call == out);
        r.events.iter().any(failed).then_some(())
    });
    assert!(r.pages.cdp(tab, "Page.captureScreenshot", json!({})).is_err());
    assert_eq!(r.pages.error(tab).as_deref(), Some("page_crashed"));
    assert!(!r.pages.crashed(other));
    assert_eq!(r.eval(other, "location.pathname"), "/other");

    r.pages.reload(tab, false);
    r.alive(tab);
    r.crash(tab, &root, &others);

    // Again before the page is back.
    r.pages.reload(tab, false);
    r.until("load", |r| r.pages.tab(tab).filter(|t| t.loading).map(|_| ()));
    r.until("end of the load", |r| {
        kill(&root, &others);
        r.pages.tab(tab).filter(|t| !t.loading).map(|_| ())
    });
    assert!(r.pages.crashed(tab));
    // The engine can lose an address asked for in the very moment a page dies.
    r.wait(100);

    r.pages.navigate(tab, &format!("{site}/two")).unwrap();
    r.alive(tab);
    r.crash(tab, &root, &others);
    r.pages.host_mut().back(tab);
    r.alive(tab);
    assert_eq!(r.eval(tab, "location.pathname"), "/one");

    // The engine never takes back that this one crashed.
    r.pages.navigate(tab, "about:blank").unwrap();
    r.until("blank page", |r| {
        r.pages
            .tab(tab)
            .filter(|t| t.url == "about:blank" && !t.loading)
            .map(|_| ())
    });
    r.crash(tab, &root, &others);
    r.pages.reload(tab, false);
    r.alive(tab);
    r.crash(tab, &root, &others);

    r.pages.host_mut().shutdown_sidecar();
    drop(r);
    let _ = std::fs::remove_dir_all(root);
}
