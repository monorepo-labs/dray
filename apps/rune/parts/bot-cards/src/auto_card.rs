//! Posts a merge card in the chat that started a task, once GitHub says the
//! task's pull request can merge (`hooks/useAutoMergeCards.ts`,
//! `lib/autoMergeCard.ts`).
//!
//! State, not transition: a PR that turned ready while the app was shut still
//! gets its card. The server picks the chat and keeps it to one card per PR.

use std::collections::{HashMap, HashSet};

use ui_base::dray_core::store::SessionStatus;
use ui_base::servers::LOCAL;
use ui_base::store::server_of_path;
use ui_base::{App, json};
use ui_prs::{PrMark, PrMarkState, PrStatus, pr_for, pr_status, session_branch};

use crate::State;

/// How long a new tip waits before its card can go up. Checks take up to a
/// minute to register after a push, and until one has GitHub reads `CLEAN`.
const SETTLE: i64 = 60_000;
/// How long a tip waits for as many checks as an earlier push carried: a
/// path-filtered workflow may never run on it.
const EXPECT: i64 = 10 * 60_000;
/// How long a ready PR whose card could not go up waits for another try.
const RETRY: i64 = 3 * 60_000;

/// By the repo's own rules alone: `CLEAN` covers required checks and reviews,
/// and the status adds that nothing is still running.
fn ready(mark: &PrMark) -> bool {
    mark.state == PrMarkState::Open
        && mark.merge_state_status.as_deref() == Some("CLEAN")
        && pr_status(mark) == PrStatus::Ready
}

/// What is remembered of one open PR between reads.
#[derive(Clone, Debug, PartialEq)]
struct Watch {
    /// The tip it describes, `None` from a server too old to say.
    head: Option<String>,
    /// When the first read showing this tip was asked for.
    since: i64,
    /// The most checks an earlier tip carried.
    expected: u32,
    /// The most this one has.
    seen: u32,
}

/// Folds in one read. A new tip starts the wait again and expects the checks
/// the last one had.
fn watch(prev: Option<&Watch>, mark: &PrMark, read_at: i64) -> Watch {
    let count = mark.check_count.unwrap_or(0);
    match prev {
        Some(prev) if prev.head == mark.head_oid => Watch {
            seen: prev.seen.max(count),
            ..prev.clone()
        },
        _ => Watch {
            head: mark.head_oid.clone(),
            since: read_at,
            expected: prev.map_or(0, |p| p.expected.max(p.seen)),
            seen: count,
        },
    }
}

/// Whether the card can go up on a read asked at `read_at`.
fn due(mark: &PrMark, watch: &Watch, read_at: i64) -> bool {
    let waited = read_at - watch.since;
    ready(mark) && waited >= SETTLE && (mark.check_count.unwrap_or(0) >= watch.expected || waited >= EXPECT)
}

/// Whether a task's turn is over, on a read asked at `read_at`. One asked
/// before `ended_at` may predate the turn's last push.
fn turn_ended(status: SessionStatus, ended_at: i64, read_at: i64) -> bool {
    status != SessionStatus::InProgress && read_at >= ended_at
}

/// Every map but `moved` is by the pull request's address.
#[derive(Default)]
pub struct Poster {
    done: HashSet<String>,
    tried: HashMap<String, i64>,
    in_flight: HashSet<String>,
    watches: HashMap<String, Watch>,
    /// When this app saw each task's status or stamp last move, on its own
    /// clock: another machine's task stamps with that machine's.
    moved: HashMap<String, (String, i64)>,
    /// The bot chats `done` was gathered under. A fresh chat holds no card yet.
    chats: Vec<String>,
}

struct Post {
    chat: String,
    task: String,
    branch: String,
    url: String,
    number: u64,
}

/// The repos whose pull requests decide a card.
pub fn repos(app: &App) -> Vec<String> {
    let tasks = app.store.sessions.iter().filter(|i| !i.archived);
    tasks
        .filter(|i| i.parent_session_id.as_ref().is_some_and(|p| *p != i.session_id))
        .map(|i| i.project_path.clone())
        .collect()
}

/// Looks at every task another session started, and posts what is due.
pub fn run(app: &mut App) {
    let now = crate::now(app);
    // Taken out while the store is read; nothing below puts one back early.
    let mut poster = std::mem::take(&mut app.part_mut::<State>().poster);
    let due = poster.look(app, now);
    app.part_mut::<State>().poster = poster;
    for post in due {
        let servers = could_hold(app, &post);
        ask(app, post, servers);
    }
}

/// The servers to ask for a parent's chat, the last first: its own, which finds
/// a task on another machine itself. One no list here holds (a bot chat Start
/// fresh settled) may be on any that has bots.
fn could_hold(app: &App, post: &Post) -> Vec<String> {
    let of = |id: &str| app.wire().server_of_session(id);
    if app.store.session(&post.chat).is_some() {
        return vec![of(&post.chat)];
    }
    let bots = app.store.bots.iter().map(|b| server_of_path(&b.path).to_string());
    let mut servers: Vec<String> = Vec::new();
    for server in std::iter::once(of(&post.task)).chain(bots).chain([LOCAL.into()]) {
        if !servers.contains(&server) {
            servers.push(server);
        }
    }
    servers.reverse();
    servers
}

/// Asks one server after another, until one answers with a chat.
fn ask(app: &mut App, post: Post, mut servers: Vec<String>) {
    let Some(server) = servers.pop() else {
        // No chat to post in yet is tried again later, as a failed call is.
        app.part_mut::<State>().poster.in_flight.remove(&post.url);
        return;
    };
    let args = json!({
        "sessionId": post.chat, "taskId": post.task, "number": post.number,
        "url": post.url, "branch": post.branch,
    });
    app.call_to(Some(&server), "auto_merge_card", args, move |app, reply, _| {
        if !reply.is_ok_and(|chat| chat.is_string()) {
            return ask(app, post, servers);
        }
        let poster = &mut app.part_mut::<State>().poster;
        poster.in_flight.remove(&post.url);
        poster.done.insert(post.url);
    });
}

impl Poster {
    fn look(&mut self, app: &App, now: i64) -> Vec<Post> {
        let store = &app.store;
        let live = || store.sessions.iter().filter(|i| !i.archived);
        let mut chats: Vec<_> = live()
            .filter(|i| store.bot_at(&i.cwd).is_some())
            .map(|i| i.session_id.clone())
            .collect();
        chats.sort();
        if chats != self.chats {
            self.done.clear();
            self.chats = chats;
        }

        let (mut posts, mut ready) = (Vec::new(), HashSet::new());
        let (mut watched, mut seen) = (HashSet::new(), HashSet::new());
        for task in live() {
            let Some(parent) = task.parent_session_id.as_ref().filter(|p| **p != task.session_id) else {
                continue;
            };
            let status = store.status(task);
            let state = format!("{status:?} {}", task.modified);
            seen.insert(task.session_id.clone());
            let moved = self
                .moved
                .entry(task.session_id.clone())
                .or_insert_with(|| (state.clone(), now));
            if moved.0 != state {
                *moved = (state, now);
            }
            let ended_at = moved.1;

            let Some(branch) = session_branch(task, None) else {
                continue;
            };
            let repo = task.project_path.as_str();
            let mark = pr_for(app, repo, Some(&branch));
            let Some((mark, asked)) = mark.zip(ui_prs::marks_read_at(app, repo)) else {
                continue;
            };
            if mark.state != PrMarkState::Open {
                continue;
            }
            // A subtask on its parent's branch shares the parent's PR, whose
            // card is the parent's to post in its own starter's chat.
            let shared = live().find(|i| i.session_id == *parent).is_some_and(|parent| {
                let branch = session_branch(parent, None);
                pr_for(app, &parent.project_path, branch.as_deref()).is_some_and(|theirs| theirs.url == mark.url)
            });
            if shared {
                continue;
            }
            let url = mark.url.clone();
            let watch = watch(self.watches.get(&url), mark, asked);
            let is_due = turn_ended(status, ended_at, asked) && due(mark, &watch, asked);
            self.watches.insert(url.clone(), watch);
            watched.insert(url.clone());
            if !is_due || self.done.contains(&url) {
                continue;
            }
            ready.insert(url.clone());
            let waiting = self.tried.get(&url).is_some_and(|at| now - at < RETRY);
            if waiting || !self.in_flight.insert(url.clone()) {
                continue;
            }
            self.tried.insert(url.clone(), now);
            posts.push(Post {
                chat: parent.clone(),
                task: task.session_id.clone(),
                branch,
                url,
                number: mark.number,
            });
        }
        // A PR that stops being ready is tried at once when it comes back.
        self.tried.retain(|url, _| ready.contains(url));
        self.watches.retain(|url, _| watched.contains(url));
        self.moved.retain(|id, _| seen.contains(id));
        posts
    }
}

#[cfg(test)]
mod tests {
    use ui_base::Value;
    use ui_prs::PrData;

    use super::*;

    fn mark(more: Value) -> PrMark {
        let mut mark = json!({
            "number": 7, "url": "https://x/7", "headRefName": "b", "isDraft": false, "state": "OPEN",
            "checksState": "CLEAR", "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN",
            "reviewDecision": null, "headOid": "a1", "checkCount": 2,
        });
        if let (Some(mark), Value::Object(more)) = (mark.as_object_mut(), more) {
            mark.extend(more);
        }
        serde_json::from_value(mark).expect("a mark")
    }

    #[test]
    fn ready_takes_githubs_own_clean_verdict() {
        assert!(ready(&mark(json!({}))));
        assert!(ready(&mark(json!({ "reviewDecision": "APPROVED" }))));
    }

    #[test]
    fn ready_waits_on_anything_else_github_says_and_on_running_checks() {
        for status in ["BLOCKED", "BEHIND", "UNSTABLE", "DIRTY", "UNKNOWN", "HAS_HOOKS"] {
            assert!(!ready(&mark(json!({ "mergeStateStatus": status }))), "{status}");
        }
        assert!(!ready(&mark(json!({ "checksState": "RUNNING" }))));
        assert!(!ready(&mark(json!({ "isDraft": true }))));
        assert!(!ready(&mark(json!({ "state": "MERGED" }))));
    }

    #[test]
    fn due_holds_a_clean_read_taken_the_moment_a_push_lands() {
        // GitHub reads CLEAN before any check has registered.
        let first = mark(json!({ "checkCount": 0 }));
        assert!(!due(&first, &watch(None, &first, 1_000), 1_000));
    }

    #[test]
    fn due_once_ready_holds_on_a_read_a_settle_window_later() {
        let pr = mark(json!({}));
        let first = watch(None, &pr, 0);
        assert!(!due(&pr, &watch(Some(&first), &pr, SETTLE - 1), SETTLE - 1));
        assert!(due(&pr, &watch(Some(&first), &pr, SETTLE), SETTLE));
    }

    #[test]
    fn due_waits_out_checks_that_register_late_in_the_window() {
        let first = watch(None, &mark(json!({ "checkCount": 0 })), 0);
        let running = mark(json!({ "checkCount": 2, "checksState": "RUNNING", "mergeStateStatus": "UNSTABLE" }));
        let second = watch(Some(&first), &running, 30_000);
        assert!(!due(&running, &second, 30_000));
        let passed = mark(json!({ "checkCount": 2 }));
        assert!(due(&passed, &watch(Some(&second), &passed, 90_000), 90_000));
    }

    #[test]
    fn a_push_restarts_the_wait_expecting_the_checks_the_last_tip_had() {
        let first = watch(None, &mark(json!({ "checkCount": 3, "checksState": "FAILING" })), 0);
        let pushed = mark(json!({ "headOid": "b2", "checkCount": 1 }));
        let second = watch(Some(&first), &pushed, 100_000);
        assert_eq!(second.head.as_deref(), Some("b2"));
        assert_eq!((second.since, second.expected), (100_000, 3));
        // Ready by GitHub's word, but two of the last tip's checks have not started.
        assert!(!due(&pushed, &watch(Some(&second), &pushed, 200_000), 200_000));
        let full = mark(json!({ "headOid": "b2", "checkCount": 3 }));
        assert!(due(&full, &watch(Some(&second), &full, 200_000), 200_000));
        // A check that never comes is given up on.
        assert!(due(&pushed, &second, 100_000 + EXPECT));
    }

    #[test]
    fn due_settles_a_repo_with_no_ci_and_a_server_too_old_to_name_the_tip() {
        let bare = mark(json!({ "checkCount": 0 }));
        assert!(due(&bare, &watch(None, &bare, 0), SETTLE));
        let old = mark(json!({ "headOid": null, "checkCount": null }));
        let first = watch(None, &old, 0);
        assert!(due(&old, &watch(Some(&first), &old, SETTLE), SETTLE));
    }

    #[test]
    fn never_due_on_what_github_does_not_call_ready() {
        let blocked = mark(json!({ "mergeStateStatus": "BLOCKED" }));
        assert!(!due(&blocked, &watch(None, &blocked, 0), EXPECT));
    }

    #[test]
    fn a_turn_holds_the_card_until_a_read_asked_after_it() {
        let at = 1_000_000;
        assert!(!turn_ended(SessionStatus::InProgress, at, at + 60_000));
        assert!(!turn_ended(SessionStatus::Completed, at, at - 1));
        assert!(turn_ended(SessionStatus::Completed, at, at));
        assert!(turn_ended(SessionStatus::Idle, at, at + 30_000));
    }

    /// A bot's chat with one task, whose PR reads ready.
    fn app(more: Value) -> App {
        use ui_base::store::fixture::session_json;
        let at = "2026-01-01T00:00:00Z";
        let mut app = App::with_parts(&[&PrData, &crate::BotCards]);
        app.store
            .land_bots(json!([{ "id": "bot", "name": "Dev", "path": "/bots/dev", "created": at }]));
        let mut task = json!({ "parentSessionId": "chat", "projectPath": "/repo", "branch": "b" });
        if let (Some(task), Value::Object(more)) = (task.as_object_mut(), more) {
            task.extend(more);
        }
        app.store.land_sessions(json!([
            session_json("chat", "Dev", at, json!({ "cwd": "/bots/dev" })),
            session_json("task", "Fix", at, task),
        ]));
        app
    }

    fn answer(app: &mut App, card: Value) {
        let pr = serde_json::to_value(mark(json!({}))).expect("a mark");
        app.answers(&[("pr_marks", json!([pr])), ("auto_merge_card", card)]);
    }

    fn read_at(app: &mut App, at: i64) {
        app.now = at;
        ui_prs::refresh_repos(app, vec!["/repo".into()]);
    }

    fn posted(app: &App) -> bool {
        crate::state(app).poster.done.contains("https://x/7")
    }

    #[test]
    fn a_ready_pr_posts_its_card_a_settle_window_after_it_first_shows() {
        let mut app = app(json!({}));
        answer(&mut app, json!("chat"));
        run(&mut app);
        let start = app.now;
        read_at(&mut app, start);
        assert!(!posted(&app));
        read_at(&mut app, start + SETTLE);
        assert!(posted(&app));
    }

    #[test]
    fn a_working_task_posts_nothing_until_a_read_after_its_turn() {
        let mut app = app(json!({ "status": "in_progress" }));
        answer(&mut app, json!("chat"));
        let start = app.now;
        read_at(&mut app, start);
        read_at(&mut app, start + SETTLE);
        assert!(!posted(&app));
        app.now = start + SETTLE + 5_000;
        app.store
            .event("session_status", &json!({ "sessionId": "task", "status": "completed" }));
        run(&mut app);
        assert!(!posted(&app));
        read_at(&mut app, start + SETTLE + 6_000);
        assert!(posted(&app));
    }

    #[test]
    fn a_card_with_no_chat_to_go_in_is_tried_again_three_minutes_on() {
        let mut app = app(json!({}));
        answer(&mut app, Value::Null);
        run(&mut app);
        let start = app.now;
        read_at(&mut app, start);
        read_at(&mut app, start + SETTLE);
        answer(&mut app, json!("chat"));
        read_at(&mut app, start + SETTLE + RETRY - 1);
        assert!(!posted(&app));
        read_at(&mut app, start + SETTLE + RETRY);
        assert!(posted(&app));
    }

    #[test]
    fn a_parent_no_list_holds_is_asked_after_on_every_server_with_bots() {
        let mut app = app(json!({}));
        let mut post = Post {
            chat: "chat".into(),
            task: "task".into(),
            branch: "b".into(),
            url: "u".into(),
            number: 7,
        };
        app.wire().note_session("task", "box");
        app.store.bots[0].path = "dray://mini/bots/dev".into();
        assert_eq!(could_hold(&app, &post), [LOCAL]);
        post.chat = "gone".into();
        assert_eq!(could_hold(&app, &post), [LOCAL, "mini", "box"], "the last first");
    }

    #[test]
    fn a_fresh_bot_chat_asks_for_the_card_again() {
        let mut app = app(json!({}));
        answer(&mut app, json!("chat"));
        run(&mut app);
        let start = app.now;
        read_at(&mut app, start);
        read_at(&mut app, start + SETTLE);
        assert!(posted(&app));
        let fresh = ui_base::store::fixture::session_json(
            "fresh",
            "Dev",
            "2026-01-02T00:00:00Z",
            json!({ "cwd": "/bots/dev" }),
        );
        app.chats(|store| store.event("session_created", &fresh));
        answer(&mut app, Value::Null);
        run(&mut app);
        assert!(!posted(&app));
    }

    #[test]
    fn a_subtask_on_its_parents_branch_leaves_the_card_to_the_parent() {
        use ui_base::store::fixture::session_json;
        let mut app = app(json!({}));
        let at = "2026-01-01T00:00:00Z";
        let sub = json!({ "parentSessionId": "task", "projectPath": "/repo", "branch": "b" });
        app.store
            .event("session_created", &session_json("sub", "Part", at, sub));
        answer(&mut app, Value::Null);
        run(&mut app);
        let start = app.now;
        read_at(&mut app, start);
        // Both have waited it out, and neither was tried yet.
        let mut poster = std::mem::take(&mut app.part_mut::<State>().poster);
        read_at(&mut app, start + SETTLE);
        let due = poster.look(&app, start + SETTLE);
        let tasks: Vec<_> = due.iter().map(|post| post.task.as_str()).collect();
        assert_eq!(tasks, ["task"]);
    }
}
