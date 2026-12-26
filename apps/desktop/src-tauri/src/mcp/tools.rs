//! What an assistant can do here: following sessions and bots and answering
//! their cards, which the CLI has no verb for, with the CLI's own verbs in
//! [`commands`]. Whatever the CLI does goes through its path
//! ([`orchestration::answer_assistant`]), so a session started from a chat gets
//! its worktree, its defaults and its sidebar row exactly as one started by an
//! agent does.

use std::time::{Duration, Instant};

use dray_mcp::{
    catalog::{HERE_ONLY, MAX_WAIT},
    wire::What,
    Access,
};
use dray_proto::{CreateSession, OnMachine, Request, Response, SendMessage, SendToBot, SessionRef};
use serde_json::{json, Value};

use super::commands;
use crate::bots::{self, Bot};
use crate::{orchestration, questions, serve, sink::Sink, store};

/// The most of an agent's reply one read hands back. A turn's text can run to
/// pages, and the assistant's own context pays for every character.
const REPLY_CHARS: usize = 6000;
const LIST_LIMIT: usize = 30;

pub(super) const READ_ONLY: &str = "This assistant was connected read-only. Connect it again with full access to change anything.";

/// Refuses a machine that is linked itself. The service reaches every linked
/// server on its own, checked against that server's Access list, so going
/// through this one to another would step round it.
async fn may_cross(machine: &str) -> Result<(), String> {
    // A sandbox provider is no machine until it starts one.
    let Ok(saved) = crate::machines::on(machine).await else { return Ok(()) };
    match crate::machines::call(&saved, "org_link_state", json!({})).await {
        Ok(state) if state["linked"].is_null() => Ok(()),
        Ok(_) => Err(format!(
            "{} is linked to an organization itself, so it is reached directly, by its own name in list_machines, where your user picked it for this assistant.",
            saved.name
        )),
        // From before servers could be linked.
        Err(e) if e.contains("unknown command") => Ok(()),
        Err(e) => Err(e),
    }
}

/// Whether what a call is about is here, and which machines this one reaches
/// have it. A linked one is left out: it answers for itself.
pub(super) async fn find(what: &What) -> (bool, Vec<String>) {
    match what {
        What::Session(id) => {
            if store::get_session_index_item(id).await.ok().flatten().is_some() {
                return (true, vec![]);
            }
            let on = orchestration::holder_of(id).await;
            (false, on.into_iter().collect())
        }
        What::Bot(key) => (find_bot(key).await.is_ok(), vec![]),
        What::Project(asked) => (resolve_project(Some(asked)).await.is_ok(), vec![]),
        What::Machine(name) => (false, crate::machines::on(name).await.ok().map(|m| m.name).into_iter().collect()),
    }
}

/// Runs a tool on the machine it is about: the one named, else the one its
/// session is on, else here.
pub(super) async fn place(name: &str, args: &Value, access: Access, sink: &Sink) -> Result<Value, String> {
    let named = given(args, "machine").filter(|_| !HERE_ONLY.contains(&name));
    if named.is_some() && access != Access::Full {
        return Err("This assistant was connected read-only, which covers this machine alone.".into());
    }
    match (name, named.as_deref()) {
        ("list_sessions", Some("all")) => return Err("Leave machine out to list every server's sessions.".into()),
        // Its bots' alone: the verb would read those of every machine in
        // the org, past each one's own Access list.
        ("bot_memory", _) => return bots::recall::here(commands::bot_memory(args)).await.map(commands::answer).map_err(|e| format!("{e:#}")),
        _ => {}
    }
    if let Some(machine) = &named {
        may_cross(machine).await?;
    }
    let machine = match named {
        Some(m) if m == crate::projects::RUNS_HERE || m == dray_proto::machine_name() => None,
        // Placed by the CLI's own path, which starts sandboxes too.
        Some(m) if name == "start_session" => return start_session(args, Some(m), sink).await,
        Some(m) => Some(m),
        None => match args["session_id"].as_str().filter(|_| access == Access::Full) {
            Some(id) if store::get_session_index_item(id).await.ok().flatten().is_none() => orchestration::holder_of(id).await,
            _ => None,
        },
    };
    let Some(machine) = machine else { return run(name, args, sink).await };
    may_cross(&machine).await?;
    let saved = crate::machines::on(&machine).await?;
    let mut args = args.clone();
    args.as_object_mut().map(|a| a.remove("machine"));
    crate::machines::call(&saved, "mcp_tool", json!({ "name": name, "args": args })).await.map_err(|e| {
        match e.contains("unknown command") {
            true => format!("Dray on {} is too old for this. Update it there.", saved.name),
            false => e,
        }
    })
}

/// A tool run here for an assistant signed in to another of the user's
/// machines. That machine holds this one's token, which can do all of it.
pub async fn for_machine(name: String, args: Value, sink: Sink) -> Result<Value, String> {
    if HERE_ONLY.contains(&name.as_str()) {
        return Err(format!("{name} is about the machine it is asked on."));
    }
    run(&name, &args, &sink).await
}

async fn run(name: &str, args: &Value, sink: &Sink) -> Result<Value, String> {
    match name {
        "list_projects" => list_projects().await,
        "list_sessions" => list_sessions(args).await,
        "read_session" => read_session(text(args, "session_id")?).await,
        "wait_for_session" => wait_for_session(text(args, "session_id")?, args["seconds"].as_u64()).await,
        "start_session" => start_session(args, None, sink).await,
        "send_message" => send_message(args, sink).await,
        "stop_session" => stop_session(text(args, "session_id")?, sink).await,
        "answer_card" => answer_card(args, sink).await,
        "list_bots" => list_bots().await,
        "read_bot" => read_bot(&find_bot(text(args, "bot")?).await?).await,
        "wait_for_bot" => wait_for_bot(&find_bot(text(args, "bot")?).await?, args["seconds"].as_u64()).await,
        "send_to_bot" => send_to_bot(text(args, "bot")?, text(args, "message")?, sink).await,
        _ => commands::run(name, args, sink).await.unwrap_or_else(|| Err(format!("there is no tool {name}"))),
    }
}

/// A required string argument, or an error naming it.
pub(super) fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key].as_str().filter(|s| !s.trim().is_empty()).ok_or_else(|| format!("{key} is required"))
}

async fn projects() -> Result<Vec<crate::projects::Project>, String> {
    crate::projects::list_projects().await.map_err(|e| format!("{:#}", anyhow::Error::from(e)))
}

async fn list_projects() -> Result<Value, String> {
    let projects = projects().await?;
    Ok(json!({ "projects": projects.iter().map(|p| json!({ "name": p.name, "path": p.path })).collect::<Vec<_>>() }))
}

/// The path of the project `asked` names, by path, by name, or by its folder's name.
fn named<'a>(projects: impl Iterator<Item = (&'a str, &'a str)> + Clone, asked: &str) -> Option<&'a str> {
    let folder = |p: &str| std::path::Path::new(p).file_name().map(|f| f.to_string_lossy().to_lowercase());
    let by = |fits: &dyn Fn(&str, &str) -> bool| projects.clone().find(|(name, path)| fits(name, path)).map(|(_, path)| path);
    by(&|_, path| path == asked)
        .or_else(|| by(&|name, _| name.eq_ignore_ascii_case(asked)))
        .or_else(|| by(&|_, path| folder(path) == Some(asked.to_lowercase())))
}

/// Another machine's projects by name and path, as it answers them itself:
/// what an assistant read there is a name this machine may not have. None for
/// a sandbox provider, which has no projects until it starts one.
async fn projects_there(machine: &str) -> Option<Result<Vec<(String, String)>, String>> {
    let saved = crate::machines::on(machine).await.ok()?;
    let listed = crate::machines::call(&saved, "mcp_tool", json!({ "name": "list_projects", "args": {} })).await;
    Some(listed.map(|listed| {
        let rows = listed["projects"].as_array().into_iter().flatten();
        rows.filter_map(|p| Some((p["name"].as_str()?.into(), p["path"].as_str()?.into()))).collect()
    }))
}

/// The project a call means by naming none: the only one `place` has.
fn only_project<'a>(projects: &[(&str, &'a str)], place: &str) -> Result<&'a str, String> {
    match projects {
        [(_, path)] => Ok(path),
        [] => Err(format!("No projects on {place} yet. Add one in Dray first, or pass no_project for work that needs no repository.")),
        _ => Err(format!(
            "Which project on {place}? One of: {}. Or pass no_project for work that needs no repository.",
            projects.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The project of another machine a task there runs in. None is one that
/// machine doesn't list, which may still be a repository both have.
fn project_there(machine: &str, theirs: Result<Vec<(String, String)>, String>, asked: Option<&str>) -> Result<Option<String>, String> {
    let theirs = match (theirs, asked) {
        (Ok(theirs), _) => theirs,
        (Err(_), Some(_)) => return Ok(None),
        (Err(why), None) => return Err(format!("Say which project: {machine} couldn't be asked for its own ({why}).")),
    };
    let theirs: Vec<(&str, &str)> = theirs.iter().map(|(name, path)| (name.as_str(), path.as_str())).collect();
    match asked {
        Some(asked) => Ok(named(theirs.into_iter(), asked).map(str::to_string)),
        None => only_project(&theirs, machine).map(|path| Some(path.to_string())),
    }
}

/// A project named by path, by name, or by its folder's name.
pub(super) async fn resolve_project(asked: Option<&str>) -> Result<String, String> {
    let projects = projects().await?;
    let projects: Vec<(&str, &str)> = projects.iter().map(|p| (p.name.as_str(), p.path.as_str())).collect();
    let Some(asked) = asked.map(str::trim).filter(|a| !a.is_empty()) else {
        return only_project(&projects, "this machine").map(str::to_string);
    };
    named(projects.iter().copied(), asked).map(str::to_string).ok_or_else(|| {
        format!("No project {asked}. One of: {}", projects.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", "))
    })
}

fn waiting(asks: &[Value], session_id: &str) -> bool {
    asks.iter().any(|a| a["sessionId"] == session_id)
}

fn status_of(item: &store::SessionIndexItem) -> String {
    serde_json::to_value(item.status).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// A session's project, or null for one in a scratch folder of its own, whose
/// path would read as a repository's.
fn project_of(item: &store::SessionIndexItem) -> Value {
    match dray_proto::is_scratch_path(&item.project_path) {
        true => Value::Null,
        false => json!(item.project_path),
    }
}

/// What a session asked the user in its chat and still waits to hear, oldest
/// first. A question a card holds is left out: `open_cards` has it.
fn open_questions(session_id: &str) -> Vec<Value> {
    questions::for_session(session_id)
        .into_iter()
        .filter(|q| q.request_id.is_none())
        .map(|q| json!({ "question_id": q.id, "question": q.text, "asked_at": q.asked_at }))
        .collect()
}

async fn list_sessions(args: &Value) -> Result<Value, String> {
    let project = match args["project"].as_str() {
        Some(p) => Some(resolve_project(Some(p)).await?),
        None => None,
    };
    let limit = args["limit"].as_u64().map_or(LIST_LIMIT, |l| l.clamp(1, 100) as usize);
    let mut items = store::list_session_index_items(false).await.map_err(|e| format!("{:#}", anyhow::Error::from(e)))?;
    let bots = bots::list_bots().await.map_err(|e| format!("{:#}", anyhow::Error::from(e)))?;
    // A bot's chat and its routines' runs sit in its folder, and are no task.
    items.retain(|i| {
        !i.hidden
            && project.as_deref().is_none_or(|p| i.project_path == p)
            && !bots.iter().any(|b| bots::same_folder(&b.path, &i.cwd))
    });
    items.sort_by(|a, b| b.modified.cmp(&a.modified));
    let asks = serve::open_asks();
    let sessions: Vec<Value> = items
        .iter()
        .take(limit)
        .map(|i| {
            json!({
                "session_id": i.session_id,
                "title": i.title,
                "status": status_of(i),
                "waiting": waiting(&asks, &i.session_id),
                "open_questions": open_questions(&i.session_id).len(),
                "project": project_of(i),
                "branch": i.branch,
                "harness": i.harness,
                "modified": i.modified,
            })
        })
        .collect();
    Ok(json!({ "sessions": sessions }))
}

/// Beside every card, since a model follows what it has just read more surely
/// than a tool's description.
const ASK: &str = "This is your user's to decide, not yours. Show them this card and its options, then stop and wait for \
    their reply. Pass it on with answer_card.";

/// The cards a session is blocked on, in the shape `answer_card` takes back.
fn cards(asks: &[Value], session_id: &str) -> Vec<Value> {
    asks.iter()
        .filter(|a| a["sessionId"] == session_id)
        .map(|a| {
            let p = &a["payload"];
            if p["type"] == "questions_asked" {
                json!({
                    "request_id": p["requestId"],
                    "ask_your_user": ASK,
                    "kind": "questions",
                    "questions": p["questions"].as_array().into_iter().flatten().map(|q| json!({
                        "question": q["question"],
                        "multi_select": q["multiSelect"],
                        "options": q["options"].as_array().into_iter().flatten().map(|o| o["label"].clone()).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                })
            } else {
                let input = p["input"].to_string();
                json!({
                    "request_id": p["requestId"],
                    "ask_your_user": ASK,
                    "kind": "permission",
                    "tool": p["displayName"].as_str().or(p["toolName"].as_str()),
                    "title": p["title"],
                    "description": p["description"],
                    "input": input.chars().take(1500).collect::<String>(),
                    "options": p["options"].as_array().into_iter().flatten().map(|o| json!({
                        "option_id": o["id"], "label": o["label"], "allows": o["behavior"] == "allow",
                    })).collect::<Vec<_>>(),
                })
            }
        })
        .collect()
}

async fn read_session(session_id: &str) -> Result<Value, String> {
    let snapshot = store::get_session_by_id(session_id, Some(2), None, None, None)
        .await
        .map_err(|e| format!("{:#}", anyhow::Error::from(e)))?
        .ok_or_else(|| format!("no session {session_id} on this machine"))?;
    let item = &snapshot.index_item;
    // The main thread alone: a subagent's chatter is not the session's answer.
    let events: Vec<Value> = snapshot
        .events
        .iter()
        .filter(|e| e.subagent.is_none())
        .filter_map(|e| serde_json::to_value(&e.payload).ok())
        .collect();
    let last_prompt = events.iter().rposition(|p| p["type"] == "user_message");
    let since = &events[last_prompt.map_or(0, |i| i + 1)..];
    let reply: String = since
        .iter()
        .filter(|p| p["type"] == "assistant_text")
        .filter_map(|p| p["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let skip = reply.chars().count().saturating_sub(REPLY_CHARS);
    let reply = if skip > 0 { format!("…{}", reply.chars().skip(skip).collect::<String>()) } else { reply };
    let tools: Vec<&str> = since
        .iter()
        .filter(|p| p["type"] == "tool_call_started")
        .filter_map(|p| p["name"].as_str())
        .collect();
    let turn = since.iter().rev().find(|p| p["type"] == "turn_completed").map(turn_outcome);
    let asks = serve::open_asks();
    Ok(json!({
        "session_id": item.session_id,
        "title": item.title,
        "status": status_of(item),
        "waiting": waiting(&asks, session_id),
        "project": project_of(item),
        "branch": item.branch,
        "harness": item.harness,
        "model": item.model,
        "last_prompt": last_prompt.and_then(|i| events[i]["text"].as_str()),
        "reply": reply,
        "tool_calls": tools.len(),
        "turn": turn,
        "open_cards": cards(&asks, session_id),
        "open_questions": open_questions(session_id),
        // What its bot says this task is waiting on the user for.
        "needs": crate::stalls::need_line(item),
    }))
}

/// How a turn ended, in the words a model should read. A Stop the user asked
/// for closes as an error on Claude's wire (`aborted_*`) and as a success on
/// Codex's (`interrupted`) and fx's and Grok's (`cancelled`); reported raw, the
/// first reads as a crash and the rest as work done.
fn turn_outcome(turn: &Value) -> Value {
    let reason = turn["stopReason"].as_str().unwrap_or_default();
    if reason.starts_with("aborted") || matches!(reason, "interrupted" | "cancelled") {
        return json!({ "outcome": "stopped", "note": "Stopped on request. Send a message to carry on." });
    }
    if turn["status"] == "error" {
        let why = turn["finalText"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or("The turn failed.");
        return json!({ "outcome": "failed", "error": why });
    }
    json!({ "outcome": "finished" })
}

/// Whether nothing is running or queued. A turn reads as over just before the
/// message queued behind it opens the next, and an answer handed back in that
/// gap is the last message's. A send can hold the locks for as long as its
/// agent takes to start, so one that does is no idle session.
async fn idle(session_id: &str) -> bool {
    let judged = tokio::time::timeout(Duration::from_secs(1), crate::session::manager().lock_idle(session_id)).await;
    matches!(judged, Ok(Ok(_)))
}

/// Polls until the session's turn is over or it needs the user, answering
/// whether the wait ran out first. For a bot, a card on any of its tasks
/// counts as needing the user too.
async fn wait_on(session_id: &str, seconds: Option<u64>, bot: Option<&Bot>) -> Result<bool, String> {
    let limit = Duration::from_secs(seconds.unwrap_or(45).clamp(1, MAX_WAIT));
    let started = Instant::now();
    loop {
        let item = store::get_session_index_item(session_id)
            .await
            .map_err(|e| format!("{e:#}"))?
            .ok_or_else(|| format!("no session {session_id} on this machine"))?;
        // A send moments ago can still read idle; give it a beat to start.
        let settled = status_of(&item) != "in_progress" && started.elapsed() > Duration::from_secs(3);
        let blocked = match bot {
            Some(bot) => !bot_cards(bot).await.is_empty(),
            None => waiting(&serve::open_asks(), session_id),
        };
        if blocked || (settled && idle(session_id).await) {
            return Ok(false);
        }
        if started.elapsed() >= limit {
            return Ok(true);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Whether a wait is to be asked again. The card that ended it may be answered
/// by someone else before the read that follows, which then finds a turn under
/// way and nothing to decide.
fn still_working(timed_out: bool, answer: &Value) -> bool {
    timed_out || (answer["status"] == "in_progress" && answer["open_cards"].as_array().is_some_and(Vec::is_empty))
}

async fn wait_for_session(session_id: &str, seconds: Option<u64>) -> Result<Value, String> {
    let timed_out = wait_on(session_id, seconds, None).await?;
    let mut answer = read_session(session_id).await?;
    answer["timed_out"] = json!(still_working(timed_out, &answer));
    Ok(answer)
}

async fn find_bot(key: &str) -> Result<Bot, String> {
    bots::find_bot(key).await.map_err(|e| format!("{e:#}"))
}

/// Every open card in a bot's tree, its chat's or any task's under it at any
/// depth, keyed by bot id and naming the session `answer_card` takes. A bot's
/// tasks run hidden, so this is the only place an assistant sees them.
async fn bots_cards() -> Vec<(String, Value)> {
    let asks = serve::open_asks();
    let mut ids: Vec<&str> = asks.iter().filter_map(|a| a["sessionId"].as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut found = Vec::new();
    for id in ids {
        let Ok(Some(item)) = store::get_session_index_item(id).await else { continue };
        let Some(chat) = bots::bot_chat_of(&item).await else { continue };
        let Some(bot) = bots::bot_at(&chat.cwd).await else { continue };
        for mut card in cards(&asks, id) {
            card["session_id"] = json!(id);
            card["session_title"] = json!(item.title);
            found.push((bot.id.clone(), card));
        }
    }
    found
}

fn cards_of(all: &[(String, Value)], bot: &Bot) -> Vec<Value> {
    all.iter().filter(|(id, _)| *id == bot.id).map(|(_, card)| card.clone()).collect()
}

async fn bot_cards(bot: &Bot) -> Vec<Value> {
    cards_of(&bots_cards().await, bot)
}

async fn list_bots() -> Result<Value, String> {
    let all = bots::list_bots().await.map_err(|e| format!("{:#}", anyhow::Error::from(e)))?;
    let every_card = bots_cards().await;
    let index = store::read_index().await.map_err(|e| format!("{e:#}"))?;
    let mut listed = Vec::new();
    for bot in all {
        let chat = bots::chat_of(&bot).await;
        let cards = cards_of(&every_card, &bot);
        let summary = bots::listing(bot.clone(), &index).await;
        listed.push(json!({
            "bot_id": bot.id,
            "name": bot.name,
            "role": summary.role,
            "session_id": chat.as_ref().map(|c| &c.session_id),
            "working": summary.working,
            "waiting": !cards.is_empty(),
            "modified": chat.as_ref().map(|c| &c.modified),
            "open_cards": cards,
            "open_tasks": summary.tasks.iter().map(|t| json!({
                "session_id": t.session_id,
                "title": t.title,
                "working": t.working,
                "needs": index.iter().find(|i| i.session_id == t.session_id).and_then(crate::stalls::need_line),
            })).collect::<Vec<_>>(),
        }));
    }
    Ok(json!({ "bots": listed }))
}

/// A bot's chat is an ordinary session in its folder, so this is
/// `read_session` on its newest, with the tasks' cards added.
async fn read_bot(bot: &Bot) -> Result<Value, String> {
    let mut answer = match bots::chat_of(bot).await {
        Some(chat) => read_session(&chat.session_id).await?,
        None => json!({ "status": "idle", "reply": null, "note": "No chat yet: send_to_bot starts one." }),
    };
    if let Some(fields) = answer.as_object_mut() {
        // The bot's folder and no branch: neither is a project.
        fields.remove("project");
        fields.remove("branch");
    }
    answer["bot_id"] = json!(bot.id);
    answer["name"] = json!(bot.name);
    answer["open_cards"] = json!(bot_cards(bot).await);
    Ok(answer)
}

async fn wait_for_bot(bot: &Bot, seconds: Option<u64>) -> Result<Value, String> {
    let timed_out = match bots::chat_of(bot).await {
        Some(chat) => wait_on(&chat.session_id, seconds, Some(bot)).await?,
        None => false,
    };
    let mut answer = read_bot(bot).await?;
    answer["timed_out"] = json!(still_working(timed_out, &answer));
    Ok(answer)
}

/// `dray bot send` with no sender, so it lands as the user's own message, the
/// way the app's composer sends one, and starts the bot's chat where it has none.
async fn send_to_bot(bot: &str, message: &str, sink: &Sink) -> Result<Value, String> {
    let send = SendToBot { bot: bot.into(), prompt: message.into(), ..Default::default() };
    match orchestrate(Request::SendToBot(send), sink).await? {
        Response::BotSent { bot, queued } => Ok(json!({ "sent": true, "queued": queued, "session_id": bot.session_id })),
        other => Err(format!("unexpected answer: {other:?}")),
    }
}

pub(super) async fn orchestrate(request: Request, sink: &Sink) -> Result<Response, String> {
    match orchestration::answer_assistant(request, sink).await {
        Response::Error { message } => Err(message),
        answer => Ok(answer),
    }
}

/// An optional string argument, blank read as absent: models fill in fields
/// they mean to leave out.
pub(super) fn given(args: &Value, key: &str) -> Option<String> {
    args[key].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Whether a model left an argument blank rather than out.
pub(super) fn blank(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty())
}

async fn start_session(args: &Value, machine: Option<String>, sink: &Sink) -> Result<Value, String> {
    let no_project = args["no_project"].as_bool().unwrap_or_default();
    let project = match no_project {
        true if given(args, "project").is_some() => return Err("Give project or no_project, not both.".into()),
        true => None,
        false => {
            let asked = given(args, "project");
            let there = match &machine {
                Some(machine) => match projects_there(machine).await {
                    Some(theirs) => project_there(machine, theirs, asked.as_deref())?,
                    None => None,
                },
                None => None,
            };
            match (there, resolve_project(asked.as_deref()).await, asked) {
                (Some(path), ..) => Some(path),
                // It may be a folder only that machine has.
                (None, Err(_), Some(theirs)) if machine.is_some() => Some(theirs),
                (None, found, _) => Some(found?),
            }
        }
    };
    let permission_mode = given(args, "permission_mode");
    if permission_mode.as_deref().is_some_and(|m| !["auto", "manual", "plan"].contains(&m)) {
        return Err("permission_mode is auto, manual or plan. Running without asking is the user's to turn on, in Dray.".into());
    }
    let create = CreateSession {
        prompt: text(args, "prompt")?.to_string(),
        project_path: project,
        no_project,
        base: given(args, "base"),
        harness: given(args, "harness"),
        model: given(args, "model"),
        effort: given(args, "effort"),
        title: given(args, "title"),
        issues: args["issues"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(str::to_string)).collect(),
        permission_mode,
        fast: args["fast"].as_bool(),
        no_worktree: args["no_worktree"].as_bool().unwrap_or_default(),
        size: given(args, "size"),
        ..Default::default()
    };
    let request = Request::CreateSession(create);
    let request = match &machine {
        Some(machine) => Request::OnMachine(OnMachine { machine: machine.clone(), request: Box::new(request) }),
        None => request,
    };
    match orchestrate(request, sink).await? {
        Response::Created { session, warning, .. } => Ok(json!({
            "session_id": session.session_id,
            "machine": session.machine.or(machine),
            "warning": warning,
            "title": session.title,
            "branch": session.branch,
            // The summary is taken from the index before the tracker flips it,
            // so it reads idle; the prompt has gone out and a turn is running.
            "status": "in_progress",
            "next": "Call wait_for_session with this session_id to follow it.",
        })),
        other => Err(format!("unexpected answer: {other:?}")),
    }
}

async fn send_message(args: &Value, sink: &Sink) -> Result<Value, String> {
    let (session_id, message) = (text(args, "session_id")?, text(args, "message")?);
    let send = SendMessage { session_id: session_id.into(), prompt: message.into(), from_session_id: None };
    match orchestrate(Request::SendMessage(send), sink).await? {
        Response::Sent { queued } => {
            if let Some(question) = given(args, "question_id") {
                questions::close_question(session_id, &question, sink);
            }
            Ok(json!({ "sent": true, "queued": queued }))
        }
        other => Err(format!("unexpected answer: {other:?}")),
    }
}

async fn stop_session(session_id: &str, sink: &Sink) -> Result<Value, String> {
    orchestrate(Request::StopSession(SessionRef { session_id: session_id.into() }), sink).await?;
    Ok(json!({ "stopped": true }))
}

async fn answer_card(args: &Value, sink: &Sink) -> Result<Value, String> {
    let session_id = text(args, "session_id")?;
    let request_id = text(args, "request_id")?;
    text(args, "user_said").map_err(|_| "Ask your user about this card first, then pass their reply as user_said.")?;
    let manager = crate::session::manager();
    let answered = if let Some(option) = args["option_id"].as_str() {
        manager.respond_permission(session_id, request_id, option, sink).await
    } else if let Some(answers) = args["answers"].as_object() {
        let answers = answers.iter().filter_map(|(q, a)| Some((q.clone(), a.as_str()?.to_string()))).collect();
        manager.answer_questions(session_id, request_id, answers, sink).await
    } else {
        return Err("Give option_id for a permission, or answers for questions.".into());
    };
    answered.map_err(|e| format!("{e:#}"))?;
    Ok(json!({ "answered": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list lives where the service reads it too, and can't see `Harness`.
    #[test]
    fn the_shared_list_names_every_agent() {
        let ours: Vec<_> = crate::harness::Harness::ALL.into_iter().map(|h| h.wire_name()).collect();
        assert_eq!(dray_mcp::catalog::AGENTS.to_vec(), ours);
    }

    #[tokio::test]
    async fn the_service_never_lists_another_machines_sessions_through_this_one() {
        let sink = Sink::new(|_, _| {});
        let args = json!({ "machine": "all" });
        assert!(place("list_sessions", &args, Access::Full, &sink).await.unwrap_err().contains("Leave machine out"));
    }

    #[test]
    fn a_stop_reads_as_stopped_never_as_a_crash() {
        let claude = json!({ "type": "turn_completed", "status": "error", "stopReason": "aborted_tools", "finalText": null });
        assert_eq!(turn_outcome(&claude)["outcome"], "stopped");
        let codex = json!({ "type": "turn_completed", "status": "success", "stopReason": "interrupted" });
        assert_eq!(turn_outcome(&codex)["outcome"], "stopped");
        let fx_or_grok = json!({ "type": "turn_completed", "status": "success", "stopReason": "cancelled" });
        assert_eq!(turn_outcome(&fx_or_grok)["outcome"], "stopped");
    }

    #[test]
    fn a_project_is_found_by_path_then_name_then_folder() {
        let projects = [("App", "/a/one"), ("Other", "/a/app")];
        let find = |asked| named(projects.into_iter(), asked);
        assert_eq!(find("/a/app"), Some("/a/app"));
        assert_eq!(find("app"), Some("/a/one"), "a name beats a folder's");
        assert_eq!(find("one"), Some("/a/one"));
        assert_eq!(find("two"), None);
    }

    #[test]
    fn a_task_on_another_machine_takes_that_machines_project() {
        let one = || Ok(vec![("App".to_string(), "/srv/app".to_string())]);
        assert_eq!(project_there("vps", one(), None), Ok(Some("/srv/app".into())));
        assert_eq!(project_there("vps", one(), Some("app")), Ok(Some("/srv/app".into())));
        assert_eq!(project_there("vps", one(), Some("mine")), Ok(None));
        let two = Ok(vec![("App".into(), "/a".into()), ("Api".into(), "/b".into())]);
        assert!(project_there("vps", two, None).unwrap_err().contains("Which project on vps? One of: App, Api."));
        // Never this machine's own in its place.
        assert!(project_there("vps", Err("offline".into()), None).unwrap_err().contains("Say which project"));
        assert_eq!(project_there("vps", Err("offline".into()), Some("app")), Ok(None));
    }

    #[tokio::test]
    async fn a_card_is_never_answered_without_the_users_words() {
        let sink = Sink::new(|_, _| {});
        for said in [Value::Null, json!("  ")] {
            let args = json!({ "session_id": "s", "request_id": "r", "option_id": "allow", "user_said": said });
            assert!(answer_card(&args, &sink).await.unwrap_err().contains("Ask your user"));
        }
        let asks = [json!({ "sessionId": "s", "payload": { "type": "permission_requested", "requestId": "r", "input": {}, "options": [
            { "id": "0", "label": "Allow", "behavior": "allow" }, { "id": "1", "label": "Deny", "behavior": "deny" },
        ] } })];
        let card = &cards(&asks, "s")[0];
        assert!(card["ask_your_user"].as_str().unwrap().contains("not yours"));
        assert_eq!((&card["options"][0]["allows"], &card["options"][1]["allows"]), (&json!(true), &json!(false)));
    }

    #[test]
    fn a_failure_always_says_why() {
        let bare = json!({ "type": "turn_completed", "status": "error", "stopReason": "stop_sequence", "finalText": null });
        assert_eq!(turn_outcome(&bare), json!({ "outcome": "failed", "error": "The turn failed." }));
        let said = json!({ "type": "turn_completed", "status": "error", "finalText": "Credit balance is too low" });
        assert_eq!(turn_outcome(&said)["error"], "Credit balance is too low");
        assert_eq!(turn_outcome(&json!({ "status": "success" }))["outcome"], "finished");
    }
}
