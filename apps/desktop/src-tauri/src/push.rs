//! Phone alerts (#1299): a turn done, a permission or a question asked, a
//! pull request ready to merge, sent through the push relay on drayhq.com,
//! which alone holds the APNs key.
//!
//! A phone registers over the serve wire with a handle the relay sealed its
//! APNs token into, and a tag: its own id for this server, echoed back so a
//! tap opens the right chat. The handles live in `<home>/push.json`.


use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::events::{AgentEventPayload, PermissionOptionKind};
use crate::store;

#[derive(Clone, Serialize, Deserialize)]
struct Phone {
    handle: String,
    tag: String,
    /// The kinds this phone turned off. Kept as what is off, so a kind added
    /// later reaches a phone that never heard of it.
    #[serde(default)]
    off: Vec<String>,
    /// The relay's id for the phone behind the handle, learned off its answers:
    /// one phone re-registering under a new tag or a fresh handle is still one
    /// phone, and gets one alert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device: Option<String>,
}

/// Every read-modify-write of the file goes through this, so a register racing a 410's removal loses nothing.
static FILE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn path() -> Result<std::path::PathBuf, String> {
    Ok(store::get_home_app_dir().await.map_err(|e| format!("{e:#}"))?.join("push.json"))
}

async fn read() -> Vec<Phone> {
    let Ok(path) = path().await else { return vec![] };
    tokio::fs::read(path).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

async fn update(change: impl FnOnce(&mut Vec<Phone>)) -> Result<(), String> {
    let _held = FILE.lock().await;
    let mut phones = read().await;
    change(&mut phones);
    let bytes = serde_json::to_vec_pretty(&phones).map_err(|e| e.to_string())?;
    let path = path().await?;
    store::write_private_atomic(&path, &bytes).map_err(|e| format!("could not write {}: {e}", path.display()))
}

/// A phone asks for this server's alerts, bar the kinds in `off`. A tag
/// already held takes the new handle, since a phone that re-registered with
/// APNs has a new token. `off` is absent from a phone built before it.
pub async fn push_register(handle: String, tag: String, off: Option<Vec<String>>) -> Result<(), String> {
    if !handle.starts_with("dph_") || handle.len() > 512 || tag.is_empty() || tag.len() > 64 {
        return Err("not a push handle".into());
    }
    let new = !read().await.iter().any(|p| p.handle == handle && p.device.is_some());
    update(|phones| register(phones, handle.clone(), tag, off.unwrap_or_default())).await?;
    // A handle not seen before may be a phone already here under an older one:
    // tidied now, off the reply, so registering again never adds an entry.
    if new {
        tokio::spawn(tidy());
    }
    Ok(())
}

/// Asks the relay which phone each handle not yet named is, then keeps one
/// entry per phone. Asked once per handle, since a name, once learned, is kept.
async fn tidy() {
    let (mut learned, mut gone) = (Vec::new(), Vec::new());
    for phone in read().await.into_iter().filter(|p| p.device.is_none()) {
        match identify(&phone.handle).await {
            Some(Ok(device)) => learned.push((phone.handle, device)),
            Some(Err(())) => gone.push(phone.handle),
            None => {}
        }
    }
    let _ = update(|phones| {
        settle_round(phones, &learned, &gone);
        keep_newest(phones);
    })
    .await;
}

/// One entry per phone the relay has named: the newest, whose tag is the one
/// the phone last gave.
fn keep_newest(phones: &mut Vec<Phone>) {
    let mut seen = std::collections::HashSet::new();
    let mut keep: Vec<bool> = phones.iter().rev().map(|p| p.device.as_ref().is_none_or(|d| seen.insert(d.clone()))).collect();
    keep.reverse();
    let mut keep = keep.into_iter();
    phones.retain(|_| keep.next().unwrap_or(true));
}

/// [`push_register`]'s change to the list. The same handle is the same phone,
/// so what the relay said of it carries over to its new entry.
fn register(phones: &mut Vec<Phone>, handle: String, tag: String, off: Vec<String>) {
    let device = phones.iter().find(|p| p.handle == handle).and_then(|p| p.device.clone());
    phones.retain(|p| p.tag != tag && p.handle != handle);
    phones.push(Phone { handle, tag, off, device });
}

/// After a round of sends: what the relay named each handle's phone, and the
/// handles that go: gone, or a phone already reached. The newest entry for
/// a phone is the one kept, since its tag is the one the phone last gave.
fn settle_round(phones: &mut Vec<Phone>, learned: &[(String, String)], dropped: &[String]) {
    for (handle, device) in learned {
        if let Some(p) = phones.iter_mut().find(|p| &p.handle == handle) {
            p.device = Some(device.clone());
        }
    }
    phones.retain(|p| !dropped.contains(&p.handle));
}

/// A phone that turned alerts off, or a handle the relay says is gone.
pub async fn push_unregister(handle: String) -> Result<(), String> {
    update(|phones| phones.retain(|p| p.handle != handle)).await
}

/// An app's own server leaves an alert to the desktop while someone used it in
/// the last two minutes. A headless server has nobody at it, so it always pushes.
#[cfg(any(feature = "serve", feature = "desktop"))]
fn at_the_computer() -> bool {
    crate::serve::beside_app() && used_lately(crate::apps::idle_seconds())
}

#[cfg(not(any(feature = "serve", feature = "desktop")))]
fn at_the_computer() -> bool {
    false
}

/// Not where the system can't say, or a phone would never hear from it.
fn used_lately(idle: Option<f64>) -> bool {
    idle.is_some_and(|seconds| seconds < 120.0)
}

/// How long a client's word that it shows a chat holds unless said again. A
/// client renews well inside it while its reader is there, so one that hangs
/// or drops off the network with its socket still open holds nothing for long.
const VIEWING_LEASE: std::time::Duration = std::time::Duration::from_secs(60);

type Viewing = Vec<(u64, Vec<String>, std::time::Instant)>;

/// The chats each connected client says its reader is looking at, by
/// connection. Only the client can say: this machine's own input tells
/// nothing of a reader at a desktop on another one (#1654).
static VIEWING: std::sync::Mutex<Viewing> = std::sync::Mutex::new(Vec::new());

fn viewing() -> std::sync::MutexGuard<'static, Viewing> {
    VIEWING.lock().unwrap_or_else(|e| e.into_inner())
}

/// `connection`'s reader is looking at `sessions`, replacing what it said
/// before; an empty list is looking at nothing.
pub fn set_viewing(connection: u64, sessions: Vec<String>) {
    let sessions: Vec<String> = sessions.into_iter().take(16).collect();
    let mut list = viewing();
    let before = list.iter().position(|(c, ..)| *c == connection).map(|i| list.remove(i));
    // Logged on a change alone, not on every renewal: what this says is what
    // tells a held alert from a lost report afterwards.
    if before.as_ref().map_or(&[][..], |(_, s, _)| &s[..]) != &sessions[..] {
        eprintln!("[push] connection {connection} shows {}", short_ids(&sessions));
    }
    if !sessions.is_empty() {
        list.push((connection, sessions, std::time::Instant::now()));
    }
}

/// Session ids cut to their first eight characters, enough to match in a log.
fn short_ids(ids: &[String]) -> String {
    match ids {
        [] => "nothing".into(),
        _ => ids.iter().map(|s| s.chars().take(8).collect::<String>()).collect::<Vec<_>>().join(", "),
    }
}

/// The connections whose reader used their computer lately, by their own
/// word, and when each last said so.
static PRESENT: std::sync::Mutex<Vec<(u64, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

fn present() -> std::sync::MutexGuard<'static, Vec<(u64, std::time::Instant)>> {
    PRESENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// `connection`'s reader used their computer in the last two minutes, any
/// app: while that holds, they read alerts there, and no phone needs one for
/// any chat. Held for [`VIEWING_LEASE`] unless said again; `false` lets go at once.
pub fn set_present(connection: u64, now: bool) {
    let mut list = present();
    let was = list.iter().any(|(c, _)| *c == connection);
    list.retain(|(c, _)| *c != connection);
    if now {
        list.push((connection, std::time::Instant::now()));
    }
    if was != now {
        eprintln!("[push] connection {connection} {}", if now { "is at its computer" } else { "left its computer" });
    }
}

/// Whether some client's reader is at their computer now.
fn someone_present() -> bool {
    present().iter().any(|(_, at)| at.elapsed() < VIEWING_LEASE)
}

/// A closed connection shows nothing any more, and its reader is not here.
pub fn connection_closed(connection: u64) {
    let mut list = viewing();
    let before = list.len();
    list.retain(|(c, ..)| *c != connection);
    if list.len() != before {
        eprintln!("[push] connection {connection} closed, showing a chat");
    }
    drop(list);
    let mut list = present();
    let before = list.len();
    list.retain(|(c, _)| *c != connection);
    if list.len() != before {
        eprintln!("[push] connection {connection} closed, at its computer");
    }
}

/// Whether some client's reader is looking at `session` now.
fn viewed(session: &str) -> bool {
    viewed_by_other(session, None)
}

/// [`viewed`], not counting what `asker` itself said.
fn viewed_by_other(session: &str, asker: Option<u64>) -> bool {
    viewing().iter().any(|(c, shown, at)| {
        Some(*c) != asker && at.elapsed() < VIEWING_LEASE && shown.iter().any(|s| s == session)
    })
}

/// Whether a reader on another client is looking at `session`, or at the bot
/// chat its alert opens: the desktop holds its own banner and sound for it,
/// as the phone's push holds for a chat on the desktop's screen.
pub async fn viewed_elsewhere(session: &str, asker: u64) -> bool {
    if viewed_by_other(session, Some(asker)) {
        return true;
    }
    let Some(item) = store::get_session_index_item(session).await.ok().flatten() else { return false };
    match crate::bots::bot_chat_of(&item).await {
        Some(chat) => viewed_by_other(&crate::bots::current_chat(chat).await.session_id, Some(asker)),
        None => false,
    }
}

/// A turn's last words as one line an alert can hold: the first line with
/// text, its markdown marks dropped and each link as its text alone.
fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line = link_text(line.trim_start_matches(['#', '>', '-', '*', ' '])).replace("**", "").replace('`', "");
    let mut out: String = line.chars().take(200).collect();
    if line.chars().count() > 200 {
        out.push('…');
    }
    out
}

/// `[text](target)` as `text`: an alert draws no links, and a path in one is noise.
fn link_text(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find("](") else { break };
        let Some(end) = after[close + 2..].find(')') else { break };
        out.push_str(&rest[..open]);
        out.push_str(&after[..close]);
        rest = &after[close + 2 + end + 1..];
    }
    out.push_str(rest);
    out
}

/// Who an alert is from.
struct Sender {
    name: String,
    /// The bot's face, on its own chat's alerts alone.
    face: Option<Value>,
    /// The chat a tap opens where it is not the session itself: a bot's task
    /// opens the bot's chat, where its card waits.
    open: Option<String>,
    /// Every session of the bot chat the alert belongs to. A bot's chat is
    /// every session in its folder, drawn as one, so a client showing any of
    /// them shows the chat.
    chat: Vec<String>,
}

/// The sessions of the bot chat whose folder is `cwd`, oldest first.
async fn chat_of(cwd: &str) -> Vec<String> {
    crate::bots::chat_sessions(cwd).await.unwrap_or_default().into_iter().map(|i| i.session_id).collect()
}

/// Whether an alert is left to the bot `item` reports to: a hidden task's Done,
/// or a routine run's, which sits in the bot's folder and would pass for its chat.
fn left_to_bot(item: &store::SessionIndexItem, kind: &str) -> bool {
    kind == "done" && (item.hidden || item.routine_run.is_some())
}

/// `None` for a session that stays quiet: a Done [`left_to_bot`], and any
/// alert from a hidden task outside a bot's tree.
async fn sender(session_id: &str, kind: &str) -> Option<Sender> {
    let item = store::get_session_index_item(session_id).await.ok().flatten()?;
    if left_to_bot(&item, kind) {
        return None;
    }
    if let Some(bot) = crate::bots::bot_at(&item.cwd).await {
        let avatar = bot.avatar.as_ref();
        let face = json!({ "id": bot.id, "shape": avatar.map(|a| &a.shape), "hue": avatar.map(|a| a.hue), "colour": avatar.and_then(|a| a.colour.as_ref()) });
        let chat = chat_of(&item.cwd).await;
        return Some(Sender { name: bot.name, face: Some(face), open: None, chat });
    }
    // A bot's task looks like any task, but its chat is the bot's.
    if let Some(chat) = crate::bots::bot_chat_of(&item).await {
        let sessions = chat_of(&chat.cwd).await;
        let open = crate::bots::current_chat(chat).await.session_id;
        return Some(Sender { name: item.title, face: None, open: Some(open), chat: sessions });
    }
    // A bot on another machine started this one: its chat is in no index here,
    // so a tap opens the task, on this machine where it runs.
    if item.hidden && !crate::bots::in_bot_tree(&item).await {
        return None;
    }
    Some(Sender { name: item.title, face: None, open: None, chat: vec![] })
}

/// The alert a payload raises, if any, without who it is from.
fn alert(payload: &AgentEventPayload, said: Option<&str>) -> Option<Value> {
    match payload {
        AgentEventPayload::TurnCompleted { status, stop_reason, .. } => {
            // The reader's own Stop needs no alert.
            if stop_reason.as_deref().is_some_and(|r| r.starts_with("aborted")) {
                return None;
            }
            let failed = *status == crate::events::TurnStatus::Error;
            let body = said.map(first_line).filter(|l| !l.is_empty());
            Some(json!({ "kind": "done", "body": body.unwrap_or_else(|| if failed { "Turn failed" } else { "Done" }.into()) }))
        }
        AgentEventPayload::PermissionRequested { request_id, tool_name, display_name, title, description, options, .. } => {
            let pick = |kind| options.iter().find(|o| o.kind == kind).map(|o| o.id.clone());
            let tool = display_name.as_deref().unwrap_or(tool_name);
            let body = title.clone().or_else(|| description.clone()).unwrap_or_else(|| format!("Wants to use {tool}"));
            Some(json!({
                "kind": "permission",
                "body": first_line(&body),
                "request": request_id,
                "allow": pick(PermissionOptionKind::Once),
                "deny": pick(PermissionOptionKind::Deny),
            }))
        }
        AgentEventPayload::QuestionsAsked { request_id, questions, .. } => {
            let first = questions.first()?;
            // Only a question whose buttons answer it whole goes on the alert:
            // one alone, a single pick, and text the relay need not shorten,
            // since the answer is matched on the exact question and label.
            let fits = questions.len() == 1
                && !first.multi_select
                && first.options.len() <= 4
                && first.question.chars().count() <= 300
                && first.options.iter().all(|o| o.label.chars().count() <= 60);
            let question = fits.then(|| {
                json!({
                    "text": first.question,
                    "options": first.options.iter().map(|o| &o.label).collect::<Vec<_>>(),
                    "freeText": first.free_text,
                })
            });
            Some(json!({ "kind": "question", "body": first_line(&first.question), "request": request_id, "question": question }))
        }
        // Named for the task, not the chat it is posted in: a bot's chat holds many.
        AgentEventPayload::MergeCard { title, .. } => {
            Some(json!({ "kind": "ready", "title": title, "body": "Ready to merge" }))
        }
        _ => None,
    }
}

/// Sends the alert `payload` raises in `session_id` to every registered
/// phone that has its kind on. Spawned: the read loop never waits on the relay.
pub fn notify(session_id: &str, payload: &AgentEventPayload, said: Option<&str>) {
    let Some(mut alert) = alert(payload, said) else { return };
    let session_id = session_id.to_string();
    tokio::spawn(async move {
        let kind = alert["kind"].as_str().unwrap_or_default().to_string();
        let phones: Vec<Phone> = read().await.into_iter().filter(|p| !p.off.contains(&kind)).collect();
        if phones.is_empty() {
            return;
        }
        let short = short_ids(std::slice::from_ref(&session_id));
        if at_the_computer() {
            return eprintln!("[push] {kind} in {short} held: someone is at this computer");
        }
        // The reader's desktop shows its own banner for this.
        if someone_present() {
            return eprintln!("[push] {kind} in {short} held: a client's reader is at their computer");
        }
        let Some(from) = sender(&session_id, &kind).await else { return };
        // A chat on someone's screen is its own alert. A bot's task's alert
        // waits as a card in the bot's chat, so that chat counts too.
        if viewed(&session_id) || from.open.as_deref().is_some_and(viewed) || from.chat.iter().any(|s| viewed(s)) {
            return eprintln!("[push] {kind} in {short} held: a client shows its chat");
        }
        alert["session"] = json!(session_id);
        alert["open"] = json!(from.open);
        if alert["title"].is_null() {
            alert["title"] = json!(from.name);
            alert["bot"] = json!(from.face);
        }
        // A phone held under several handles gets this once, not once per handle.
        let phones: Vec<Phone> = match phones.iter().any(|p| p.device.is_none()) {
            true => {
                tidy().await;
                read().await.into_iter().filter(|p| !p.off.contains(&kind)).collect()
            }
            false => phones,
        };
        let (mut reached, mut learned, mut dropped, mut delivered) = (Vec::<String>::new(), Vec::new(), Vec::new(), 0);
        // Newest first: a phone registered twice is reached on the entry it
        // gave last, and the older one is the duplicate.
        for phone in phones.into_iter().rev() {
            if phone.device.as_ref().is_some_and(|d| reached.contains(d)) {
                dropped.push(phone.handle);
                continue;
            }
            let mut body = alert.clone();
            body["handle"] = json!(phone.handle);
            body["server"] = json!(phone.tag);
            let answer = match send(&body).await {
                Ok(answer) => answer,
                Err(e) => {
                    eprintln!("[push] relay unreachable: {e}");
                    continue;
                }
            };
            if let Some(device) = answer.phone {
                if reached.contains(&device) {
                    dropped.push(phone.handle.clone());
                } else {
                    reached.push(device.clone());
                }
                if phone.device.as_ref() != Some(&device) {
                    learned.push((phone.handle.clone(), device));
                }
            }
            match answer.status {
                reqwest::StatusCode::GONE => dropped.push(phone.handle),
                status if !status.is_success() => {
                    eprintln!("[push] relay answered {status}: {}", answer.error.as_deref().unwrap_or("no reason given"))
                }
                _ => delivered += 1,
            }
        }
        eprintln!("[push] {kind} in {short} delivered {delivered} time(s), {} handle(s) dropped", dropped.len());
        if !learned.is_empty() || !dropped.is_empty() {
            let _ = update(|phones| settle_round(phones, &learned, &dropped)).await;
        }
    });
}

/// What the relay said of one send. `phone` is the relay's id for the phone
/// behind the handle, absent from a relay older than it.
struct Answer {
    status: reqwest::StatusCode,
    phone: Option<String>,
    error: Option<String>,
}

/// Hands one alert to the relay, which lives on the site `org_link` names.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn send(body: &Value) -> Result<Answer, reqwest::Error> {
    let url = format!("{}/api/push/send", crate::org_link::site());
    let res = crate::http().post(url).json(body).timeout(std::time::Duration::from_secs(15)).send().await?;
    let status = res.status();
    let said: Value = res.json().await.unwrap_or_default();
    let field = |k: &str| said[k].as_str().map(str::to_string);
    Ok(Answer { status, phone: field("phone").filter(|p| !p.is_empty() && p.len() <= 64), error: field("error") })
}

/// The relay's id for the phone behind `handle`, sending nothing: `Err` for a
/// handle it says is gone, `None` where it could not say, a relay older than
/// the question included.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn identify(handle: &str) -> Option<Result<String, ()>> {
    let url = format!("{}/api/push/phone", crate::org_link::site());
    let res = crate::http().post(url).json(&json!({ "handle": handle })).timeout(std::time::Duration::from_secs(10)).send().await.ok()?;
    if res.status() == reqwest::StatusCode::GONE {
        return Some(Err(()));
    }
    if !res.status().is_success() {
        return None;
    }
    let said: Value = res.json().await.ok()?;
    said["phone"].as_str().filter(|p| !p.is_empty() && p.len() <= 64).map(|p| Ok(p.to_string()))
}

/// A build with neither the app nor the server knows no site, so it sends nothing.
#[cfg(not(any(feature = "serve", feature = "desktop")))]
async fn send(_: &Value) -> Result<Answer, reqwest::Error> {
    Ok(Answer { status: reqwest::StatusCode::OK, phone: None, error: None })
}

#[cfg(not(any(feature = "serve", feature = "desktop")))]
async fn identify(_: &str) -> Option<Result<String, ()>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_line_drops_marks_and_blank_lines() {
        assert_eq!(first_line("\n\n## **Fixed** the `parser`\nmore"), "Fixed the parser");
        assert_eq!(first_line("- one\n- two"), "one");
        assert_eq!(first_line(&"x".repeat(300)).chars().count(), 201);
        assert_eq!(first_line("I saved Medium to [size.txt](/tmp/p/size.txt)."), "I saved Medium to size.txt.");
        assert_eq!(first_line("[a](x) and [b](y) but [not a link"), "a and b but [not a link");
    }

    #[test]
    fn aborted_turn_raises_nothing() {
        let turn = |stop: Option<&str>| AgentEventPayload::TurnCompleted {
            status: crate::events::TurnStatus::Error,
            stop_reason: stop.map(Into::into),
            final_text: None,
            usage: None,
            duration_ms: None,
            head: None,
            auth_failed: false,
        };
        assert!(alert(&turn(Some("aborted_streaming")), None).is_none());
        assert_eq!(alert(&turn(None), None).unwrap()["body"], "Turn failed");
        assert_eq!(alert(&turn(None), Some("All green.\nDetails")).unwrap()["body"], "All green.");
    }

    #[test]
    fn a_routine_run_leaves_its_done_to_the_bot_and_still_asks() {
        let item = |hidden: bool, run: Option<&str>| -> store::SessionIndexItem {
            serde_json::from_value(json!({
                "sessionId": "s", "harness": "claude_code", "cwd": "/bots/b", "projectPath": "/bots/b",
                "title": "s", "status": "idle", "hidden": hidden, "routineRun": run,
                "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z",
                "archived": false, "pinned": false,
            }))
            .unwrap()
        };
        for run in [item(true, Some("r1")), item(false, Some("r1"))] {
            assert!(left_to_bot(&run, "done"));
            assert!(!left_to_bot(&run, "permission"));
            assert!(!left_to_bot(&run, "question"));
        }
        assert!(!left_to_bot(&item(false, None), "done"), "the bot's own chat");
    }

    #[test]
    fn ready_to_merge_names_the_task() {
        let card = AgentEventPayload::MergeCard {
            task_id: "t".into(),
            title: "Fix login".into(),
            project_path: "/p".into(),
            branch: "b".into(),
            number: 12,
            url: "https://github.com/acme/app/pull/12".into(),
            machine: None,
            repo: None,
        };
        let a = alert(&card, None).unwrap();
        assert_eq!((a["kind"].as_str(), a["title"].as_str()), (Some("ready"), Some("Fix login")));
        assert_eq!(a["body"], "Ready to merge");
    }

    #[test]
    fn only_a_question_its_buttons_answer_whole_gets_them() {
        let ask = |multi_select: bool, label: &str| AgentEventPayload::QuestionsAsked {
            request_id: "r".into(),
            tool_use_id: "t".into(),
            questions: vec![crate::events::Question {
                question: "Which color?".into(),
                header: None,
                multi_select,
                options: ["Red", label].iter().map(|l| crate::events::QuestionOption { label: (*l).into(), description: None, preview: None }).collect(),
                free_text: true,
            }],
        };
        assert!(alert(&ask(false, "Green"), None).unwrap()["question"].is_object());
        assert!(alert(&ask(true, "Green"), None).unwrap()["question"].is_null());
        assert!(alert(&ask(false, &"g".repeat(61)), None).unwrap()["question"].is_null());
    }

    #[test]
    fn a_chat_is_viewed_while_a_connection_says_so() {
        set_viewing(901, vec!["s1".into(), "s2".into()]);
        set_viewing(902, vec!["s2".into()]);
        assert!(viewed("s1") && viewed("s2") && !viewed("s3"));
        set_viewing(901, vec![]);
        assert!(!viewed("s1"), "an empty list is looking at nothing");
        assert!(viewed("s2"), "another client still shows it");
        connection_closed(902);
        assert!(!viewed("s2"), "a closed connection shows nothing");
        set_viewing(904, vec!["s5".into()]);
        assert!(!viewed_by_other("s5", Some(904)), "the asker's own word is not counted");
        assert!(viewed_by_other("s5", Some(905)));
        connection_closed(904);
        set_viewing(903, vec!["s4".into()]);
        viewing().iter_mut().for_each(|(_, _, at)| *at -= VIEWING_LEASE);
        assert!(!viewed("s4"), "a lease not renewed runs out");
        connection_closed(903);
    }

    #[test]
    fn a_reader_at_their_computer_holds_every_alert_while_fresh() {
        assert!(!someone_present());
        set_present(911, true);
        assert!(someone_present());
        set_present(911, false);
        assert!(!someone_present(), "let go at once");
        set_present(912, true);
        present().iter_mut().for_each(|(_, at)| *at -= VIEWING_LEASE);
        assert!(!someone_present(), "a lease not renewed runs out");
        set_present(912, true);
        connection_closed(912);
        assert!(!someone_present(), "a closed connection is not there");
    }

    #[test]
    fn two_minutes_without_input_is_away() {
        assert!(used_lately(Some(0.0)) && used_lately(Some(119.9)));
        assert!(!used_lately(Some(120.0)));
        assert!(!used_lately(None), "a system that can't say holds nothing");
    }

    /// Whatever this machine's own idle time is.
    #[cfg(all(feature = "serve", not(feature = "desktop")))]
    #[test]
    fn a_server_with_no_app_has_nobody_at_it() {
        assert!(!at_the_computer());
    }

    fn phone(handle: &str, tag: &str, device: Option<&str>) -> Phone {
        Phone { handle: handle.into(), tag: tag.into(), off: vec![], device: device.map(Into::into) }
    }

    #[test]
    fn registering_again_replaces_by_tag_or_handle() {
        let mut phones = vec![phone("dph_a", "t1", Some("d1")), phone("dph_b", "t2", None)];
        register(&mut phones, "dph_a".into(), "t3".into(), vec![]);
        assert_eq!(phones.iter().map(|p| (&p.handle[..], &p.tag[..])).collect::<Vec<_>>(), [("dph_b", "t2"), ("dph_a", "t3")]);
        assert_eq!(phones[1].device.as_deref(), Some("d1"), "the same handle is the same phone");
        register(&mut phones, "dph_c".into(), "t2".into(), vec![]);
        assert_eq!(phones.len(), 2, "a tag held takes the new handle");
        register(&mut phones, "dph_c".into(), "t2".into(), vec![]);
        assert_eq!(phones.len(), 2, "the same registration again adds nothing");
    }

    #[test]
    fn one_entry_is_kept_per_phone_the_newest() {
        let mut phones = vec![
            phone("dph_old", "t1", Some("d1")),
            phone("dph_other", "t2", Some("d2")),
            phone("dph_unnamed", "t4", None),
            phone("dph_new", "t3", Some("d1")),
        ];
        keep_newest(&mut phones);
        assert_eq!(phones.iter().map(|p| &p.handle[..]).collect::<Vec<_>>(), ["dph_other", "dph_unnamed", "dph_new"]);
    }

    #[test]
    fn a_round_learns_phones_and_drops_their_older_handles() {
        let mut phones = vec![phone("dph_old", "t1", None), phone("dph_gone", "t2", None), phone("dph_new", "t3", None)];
        let learned = [("dph_new".to_string(), "d1".to_string()), ("dph_old".to_string(), "d1".to_string())];
        settle_round(&mut phones, &learned, &["dph_old".into(), "dph_gone".into()]);
        assert_eq!(phones.len(), 1);
        assert_eq!((phones[0].handle.as_str(), phones[0].device.as_deref()), ("dph_new", Some("d1")));
    }

    #[test]
    fn a_phone_saved_before_kinds_hears_everything() {
        let phones: Vec<Phone> = serde_json::from_str(r#"[{"handle":"dph_x","tag":"t"}]"#).unwrap();
        assert!(phones[0].off.is_empty());
    }
}
