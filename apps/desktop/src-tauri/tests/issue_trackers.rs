//! What a tracker answers while something else changes: its account, its
//! folder, a session's links. Its own test binary, since it moves `DRAY_HOME`
//! and `PATH` for the whole process.
#![cfg(unix)]

use ade_lib::byo_boat::plugin as envelope;
use ade_lib::events::ApprovalPolicy;
use ade_lib::harness::Harness;
use ade_lib::issues::{self, plugin, IssueQuery, IssueRef, IssueScope};
use ade_lib::models::{Effort, ModelId};
use ade_lib::sink::Sink;
use dray_proto::{IssueCreate, Response, TrackerRequest};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Signed in as `old`, every read waits for `go` in the plugin's own folder of
/// `$HOLD`, then answers as that account. `busy` writes to its cache until then.
const TRACKER: &str = r#"
import json, os, sys, time
req = json.loads(sys.stdin.readline())
cmd, who, cache = req["command"], req["auth"]["token"], req["cache"]
hold = os.path.join(os.environ["HOLD"], os.path.basename(os.getcwd()))
def answer(ok):
    print(json.dumps({"ok": ok})); sys.exit(0)
def waiting():
    return not os.path.exists(os.path.join(hold, "go"))
if cmd == "whoami":
    answer({"login": who})
if who != "new":
    os.makedirs(hold, exist_ok=True)
    open(os.path.join(hold, cmd), "w").close()
while who == "old" and waiting(): time.sleep(0.01)
if who == "busy":
    n = 0
    while waiting():
        n += 1
        try: os.makedirs(os.path.join(cache, str(n % 50)), exist_ok=True)
        except OSError: pass
    answer({"issues": []})
if cmd == "filters":
    key = who + os.path.basename(hold)
    answer({"projects": [{"id": key, "key": key, "name": key}]})
if cmd == "get":
    print(json.dumps({"error": {"code": "rate_limited" if who == "old" else "not_found", "message": "No."}})); sys.exit(0)
site = os.path.join(cache, "site")
if not os.path.exists(site):
    os.makedirs(cache, exist_ok=True)
    open(site, "w").write(who)
answer({"issues": [{"id": "1", "key": who + "-1", "title": open(site).read(), "url": "https://example.com", "state": {"id": "t", "name": "Todo", "kind": "unstarted"}}]})
"#;

/// Answers who is signed in, the first time after a wait.
const GH: &str = r#"#!/bin/sh
case "$*" in
  *"api user"*)
    if mkdir "$HOLD/gh" 2>/dev/null; then sleep 2; echo '{"login":"ada"}'; else echo '{"login":"grace"}'; fi ;;
  *"-X POST"*) cat "$HOLD/gh-says" >&2; exit 1 ;;
  *) echo "gh version 2.90.0" ;;
esac
"#;

/// Signed in to gitlab.com, has every project, and fails each write in the
/// words of `$HOLD/glab-says`.
const GLAB: &str = r#"#!/bin/sh
case "$*" in
  *"auth status"*) printf 'gitlab.com\n  ✓ Logged in to gitlab.com as ada (/x/config.yml)\n' ;;
  *"-X POST"*) cat "$HOLD/glab-says" >&2; exit 1 ;;
  *) echo '{"iid":1}' ;;
esac
"#;

const CLAUDE: &str = r#"#!/bin/sh
case "$*" in
  *"--input-format"*) exec cat > /dev/null ;;
  *) echo "2.1.340 (Claude Code)" ;;
esac
"#;

/// Holds a snapshot of the tree while `$HOLD/git` is there, as a big one would.
const GIT: &str = r#"#!/bin/sh
while [ -e "$HOLD/git" ]; do touch "$HOLD/git-waits"; sleep 0.05; done
PATH=/usr/local/bin:/usr/bin:/bin exec git "$@"
"#;

fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("dray-issue-trackers-{}", std::process::id()));
        let bin = root.join("bin");
        for dir in [&bin, &root.join("hold"), &root.join("project")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for (name, script) in [("gh", GH), ("glab", GLAB), ("claude", CLAUDE), ("git", GIT)] {
            std::fs::write(bin.join(name), script).unwrap();
            std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::env::set_var("DRAY_HOME", root.join("home"));
        std::env::set_var("HOLD", root.join("hold"));
        std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));
        root
    })
}

/// The tracker's source under `id`, as somebody would hand it to `add`.
fn source(id: &str) -> String {
    let dir = root().join("source").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = serde_json::json!({
        "protocol": 1, "kind": "issues", "id": id, "name": "Held", "version": "0.1.0", "run": ["python3", "plugin.py"],
        "fields": [{ "id": "token", "label": "Token", "secret": true }], "scopes": ["all"], "commands": ["filters"],
    });
    std::fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("plugin.py"), TRACKER).unwrap();
    dir.to_string_lossy().into_owned()
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let from = Instant::now();
    while !done() {
        assert!(from.elapsed() < Duration::from_secs(10), "never saw {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn connect(id: &str, token: &str) {
    plugin::connect(id, [("token".to_string(), token.to_string())].into()).await.unwrap();
}

fn everything() -> IssueQuery {
    IssueQuery { scope: IssueScope::All, ..Default::default() }
}

/// `id` connected as another account while the old one's list, issue and
/// project keys were still being read, all of them answered since.
async fn reconnected(id: &'static str) {
    envelope::add(&source(id)).await.unwrap();
    connect(id, "old").await;
    let list = tokio::spawn(async move { plugin::list(id, &everything(), None, 10).await });
    let get = tokio::spawn(async move { plugin::get(id, "X-1", None).await });
    let hold = root().join("hold").join(id);
    until("the old account's reads", || ["filters", "list", "get"].iter().all(|c| hold.join(c).exists())).await;

    connect(id, "new").await;
    std::fs::write(hold.join("go"), "").unwrap();
    list.await.unwrap().unwrap();
    get.await.unwrap().unwrap_err();
    // Nobody waits on the keys a connect reads, so there is nothing to join.
    tokio::time::sleep(Duration::from_millis(700)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_old_accounts_issues_are_not_tagged_on_the_new_one() {
    reconnected("heldrows").await;
    assert_eq!(plugin::resolve("heldrows", "old-1").await.unwrap_err().code, "not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_old_accounts_rate_limit_does_not_stop_the_new_one() {
    reconnected("heldlimit").await;
    plugin::list("heldlimit", &everything(), None, 10).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_old_accounts_projects_are_not_the_new_ones() {
    reconnected("heldkeys").await;
    assert_eq!(plugin::claiming("oldheldkeys").await, None);
    assert_eq!(plugin::claiming("newheldkeys").await, Some("heldkeys"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_old_accounts_cache_is_not_the_new_ones() {
    reconnected("heldcache").await;
    let page = plugin::list("heldcache", &everything(), None, 10).await;
    assert_eq!(page.unwrap().issues[0].title, "new");
}

#[tokio::test(flavor = "multi_thread")]
async fn updating_a_plugin_during_a_call_leaves_it_installed() {
    let id = "heldupdate";
    let from = source(id);
    envelope::add(&from).await.unwrap();
    connect(id, "busy").await;
    let list = tokio::spawn(async move { plugin::list(id, &everything(), None, 10).await });
    let installed = root().join("home/plugins").join(id);
    let hold = root().join("hold").join(id);
    until("the call", || hold.join("list").exists()).await;

    for _ in 0..10 {
        let added = envelope::add(&from).await.map(|_| ());
        assert!(installed.join("plugin.json").is_file(), "the plugin's files are gone: {added:?}");
        added.unwrap();
    }
    std::fs::write(hold.join("go"), "").unwrap();
    list.await.unwrap().unwrap();
    let left = std::fs::read_dir(root().join("home/plugins")).unwrap().flatten();
    let left: Vec<_> = left.filter(|e| e.file_name().to_string_lossy().starts_with(".old")).collect();
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn plugins_installed_together_are_all_there() {
    for round in 0..5 {
        let ids: Vec<String> = (0..8).map(|n| format!("together{round}{n}")).collect();
        let adds = ids.iter().map(|id| {
            let from = source(id);
            tokio::spawn(async move { envelope::add(&from).await.map(|_| ()) })
        });
        for add in adds.collect::<Vec<_>>() {
            add.await.unwrap().unwrap();
        }
        let missing: Vec<_> = ids.iter().filter(|id| envelope::find_tracker(id).is_none()).collect();
        assert!(missing.is_empty(), "installed but not listed: {missing:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_read_from_before_a_sign_in_is_not_kept() {
    root();
    let before = tokio::spawn(issues::github::account());
    until("gh", || root().join("hold/gh").exists()).await;
    issues::github::forget_account();
    assert_eq!(issues::github::account().await.unwrap().user_id, "grace");
    before.await.unwrap().unwrap();
    assert_eq!(issues::github::account().await.unwrap().user_id, "grace");
}

const ID: &str = "0193d1a0-0000-7000-8000-000000002450";

async fn send(prompt: &str, new: bool) -> Vec<IssueRef> {
    let sink = Sink::new(|_, _| {});
    let cwd = root().join("project").to_string_lossy().into_owned();
    ade_lib::session::manager()
        .send_msg(
            ID, prompt, &[], &[], Harness::ClaudeCode, ModelId::new("haiku"), None::<Effort>,
            ApprovalPolicy::default(), false, &cwd, None, false, None, None, new, None, false,
            Some("title"), None, None, None, &sink,
        )
        .await
        .unwrap_or_else(|e| panic!("{prompt}: {e:#}"))
        .issues
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_answers_with_the_links_as_they_are_when_it_ends() {
    send("first", true).await;
    ade_lib::session::manager().stop_all().await;
    let issue = serde_json::json!({ "tracker": "linear", "id": "DRA-1", "identifier": "DRA-1", "title": "", "url": "" });
    ade_lib::store::link_session_issue(ID, serde_json::from_value(issue).unwrap()).await.unwrap();

    let slow = root().join("hold/git");
    std::fs::write(&slow, "").unwrap();
    let sending = tokio::spawn(send("second", false));
    until("the send", || root().join("hold/git-waits").exists()).await;
    ade_lib::store::unlink_session_issue(ID, "DRA-1").await.unwrap();
    std::fs::remove_file(&slow).unwrap();

    let answered = sending.await.unwrap();
    ade_lib::session::manager().stop_all().await;
    assert!(answered.is_empty(), "put back a link that was removed: {answered:?}");
}

/// What `dray issue new` and `dray issue comment` answer on `tracker`.
async fn written(tracker: &str, place: &str, issue: &str) -> [String; 2] {
    let new = IssueCreate { tracker: Some(tracker.into()), title: "Broken login".into(), project: Some(place.into()), ..Default::default() };
    let comment = TrackerRequest::Comment { issue: issue.into(), body: "Same here".into() };
    let mut said = Vec::new();
    for write in [TrackerRequest::Create(new), comment] {
        match issues::cli::answer(write).await {
            Response::Error { message } => said.push(message),
            other => panic!("it went through: {other:?}"),
        }
    }
    said.try_into().unwrap()
}

fn unsure(who: &str) -> [String; 2] {
    ["created", "posted"].map(|done| format!("{who} didn't answer, so this may have been {done}. Look there before you try again."))
}

/// The words are gh 2.106's own, off a server that did each.
#[tokio::test]
async fn a_write_github_never_answered_may_have_gone_through() {
    let says = root().join("hold/gh-says");
    let url = "Post \"https://api.github.com/repos/o/r/issues\"";
    for lost in [
        format!("{url}: EOF"),
        format!("{url}: read tcp 10.0.0.2:52874->140.82.112.6:443: read: connection reset by peer"),
        "unexpected EOF".into(),
        "gh: HTTP 502".into(),
        "gh: HTTP 504".into(),
    ] {
        std::fs::write(&says, &lost).unwrap();
        assert_eq!(written("github", "o/r", "o/r#1").await, unsure("GitHub"), "{lost}");
    }
    for certain in [
        "gh: Validation Failed (HTTP 422)".into(),
        format!("{url}: dial tcp 140.82.112.6:443: connect: connection refused"),
        "error connecting to api.github.com\ncheck your internet connection or https://githubstatus.com".into(),
    ] {
        std::fs::write(&says, &certain).unwrap();
        assert_eq!(written("github", "o/r", "o/r#1").await, [certain.clone(), certain]);
    }
}

/// glab 1.141's own, wrapped as it wraps them.
#[tokio::test]
async fn a_write_gitlab_never_answered_may_have_gone_through() {
    let says = root().join("hold/glab-says");
    let boxed = |said: &str| format!("          \n   ERROR  \n          \n  {said}  \n\n");
    let url = "Post \"https://gitlab.com/api/v4/projects/g%2Fp/issues\"";
    for lost in [
        boxed(&format!("{url}: EOF.")),
        boxed(&format!("{url}: read tcp 10.0.0.2:50154->172.65.251.78:443: read: connection  \n  reset by peer.")),
        boxed("unexpected EOF."),
        "glab: HTTP 502".into(),
    ] {
        std::fs::write(&says, &lost).unwrap();
        assert_eq!(written("gitlab", "gitlab.com/g/p", "gitlab.com/g/p#1").await, unsure("GitLab"), "{lost}");
    }
    std::fs::write(&says, "glab: Validation Failed (HTTP 422)").unwrap();
    assert_eq!(written("gitlab", "gitlab.com/g/p", "gitlab.com/g/p#1").await, ["Validation Failed (HTTP 422)"; 2]);
    let unsent = boxed(&format!("{url}: dial tcp 172.65.251.78:443: connect: connection refused."));
    std::fs::write(&says, unsent).unwrap();
    assert!(written("gitlab", "gitlab.com/g/p", "gitlab.com/g/p#1").await.iter().all(|said| said.contains("connection refused")));
}

/// A Linear that answers every read, and each write as `how` says.
fn linear(how: &'static Mutex<&'static str>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for tcp in listener.incoming() {
            let mut tcp = tcp.unwrap();
            let mut asked = Vec::new();
            let mut some = [0; 4096];
            // One JSON object, whose last byte closes it.
            while !asked.ends_with(b"}") {
                let n = tcp.read(&mut some).unwrap();
                asked.extend_from_slice(&some[..n]);
            }
            let asked = String::from_utf8_lossy(&asked).into_owned();
            let how = *how.lock().unwrap();
            let write = asked.contains("mutation");
            let (status, body, cut) = match how {
                "hangs up" if write => continue,
                "reads fail" if !write => continue,
                "cut" if write => ("200 OK", r#"{"data":{"issueCreate":{"succ"#, 90),
                "gateway" if write => ("504 Gateway Timeout", "<html>", 0),
                "refuses" if write => ("200 OK", r#"{"data":null,"errors":[{"message":"Title is too long"}]}"#, 0),
                _ => (
                    "200 OK",
                    r#"{"data":{"viewer":{"id":"u","name":"Ada","organization":{"name":"Acme"}},"teams":{"nodes":[{"id":"t","key":"DRA","name":"Dray"}]},"issues":{"nodes":[{"id":"i","identifier":"DRA-1","title":"x","state":{"id":"s","name":"Todo","type":"unstarted"}}]}}}"#,
                    0,
                ),
            };
            let _ = write!(tcp, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len() + cut);
        }
    });
    url
}

#[tokio::test]
async fn a_write_linear_never_answered_may_have_gone_through() {
    static HOW: Mutex<&str> = Mutex::new("");
    root();
    std::env::set_var("DRAY_LINEAR_API", linear(&HOW));
    issues::connect_linear("lin_api_fake".into()).await.unwrap();

    for lost in ["hangs up", "cut", "gateway"] {
        *HOW.lock().unwrap() = lost;
        assert_eq!(written("linear", "DRA", "DRA-1").await, unsure("Linear"), "{lost}");
    }
    *HOW.lock().unwrap() = "refuses";
    assert_eq!(written("linear", "DRA", "DRA-1").await, ["Title is too long"; 2]);
    // The reads ahead of the write, so nothing was sent.
    *HOW.lock().unwrap() = "reads fail";
    assert_eq!(written("linear", "DRA", "DRA-1").await, ["Could not reach Linear."; 2]);
    std::env::set_var("DRAY_LINEAR_API", "http://127.0.0.1:1");
    assert_eq!(written("linear", "DRA", "DRA-1").await, ["Could not reach Linear."; 2]);
}
