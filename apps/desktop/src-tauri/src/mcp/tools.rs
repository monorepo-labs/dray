//! What an assistant can do here: following sessions and bots and answering
//! their cards, which the CLI has no verb for, with the CLI's own verbs in
//! [`commands`]. Whatever the CLI does goes through its path
//! ([`orchestration::answer_assistant`]), so a session started from a chat gets
//! its worktree, its defaults and its sidebar row exactly as one started by an
//! agent does.

use std::time::{Duration, Instant};

use dray_proto::{CreateSession, ListSessions, OnMachine, Request, Response, SendMessage, SendToBot, SessionRef};
use serde_json::{json, Value};

use super::{auth::Access, commands};
use crate::bots::{self, Bot};
use crate::{harness::Harness, orchestration, questions, serve, sink::Sink, store};

/// Under the ~100s at which edges and clients drop a request that has sent
/// nothing; T3 Code splits its waits at the same mark for the same reason.
const MAX_WAIT: u64 = 50;
/// The most of an agent's reply one read hands back. A turn's text can run to
/// pages, and the assistant's own context pays for every character.
const REPLY_CHARS: usize = 6000;
const LIST_LIMIT: usize = 30;

/// Where a tool's answer carries a picture, sent as one rather than as text.
pub const IMAGE: &str = "_image";
/// Tools about this machine itself, or that reach the others on their own.
const HERE_ONLY: [&str; 4] = ["list_machines", "change_machine", "list_secrets", "bot_memory"];

/// Every agent `start_session` takes, as the schema's one line about them.
fn agents() -> String {
    let names: Vec<_> = Harness::ALL.into_iter().map(Harness::wire_name).collect();
    format!("Which agent: {}, or acp:<id> for one added on this machine. The machine's default when left out.", names.join(", "))
}

/// Every tool, and whether a read-only grant may call it.
fn catalog() -> Vec<(bool, Value)> {
    let read = json!({ "readOnlyHint": true, "openWorldHint": false });
    let write = json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false });
    let session_id = json!({ "type": "string", "description": "The session's id, from list_sessions or start_session." });
    let bot = json!({ "type": "string", "description": "The bot's name or id, from list_bots." });
    let mut tools = vec![
        (true, json!({
            "name": "list_projects",
            "title": "List projects",
            "description": "The git repositories Dray works in on this machine. start_session takes one of these, by name or path.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read,
        })),
        (true, json!({
            "name": "list_sessions",
            "title": "List sessions",
            "description": "Recent coding-agent sessions on this machine, newest first: id, title, project, branch and status (in_progress, completed = finished and unread, idle). waiting=true means the agent is blocked on a question or permission for the user. open_questions counts what it asked the user in its chat and still wants answered. project is null for a task that belongs to none. Bots' chats are in list_bots.",
            "inputSchema": { "type": "object", "properties": {
                "project": { "type": "string", "description": "Only this project, by name or path." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "How many, 30 by default." },
            } },
            "annotations": read,
        })),
        (true, json!({
            "name": "read_session",
            "title": "Read a session",
            "description": "Where a session stands: its status, the latest prompt, what the agent has said since, waiting (true while it is blocked on the user), any open card (a permission or question the agent is blocked on, with the options answer_card takes), and open_questions: what it asked the user in its chat and is still waiting to hear, which send_message answers.",
            "inputSchema": { "type": "object", "properties": { "session_id": session_id }, "required": ["session_id"] },
            "annotations": read,
        })),
        (true, json!({
            "name": "wait_for_session",
            "title": "Wait for a session",
            "description": "Waits up to 50 seconds for a running session to finish or to need the user, then answers what read_session does. timed_out=true means it is still working: call again to keep waiting. An open card means it waits on your user: show it to them and wait for their answer.",
            "inputSchema": { "type": "object", "properties": {
                "session_id": session_id,
                "seconds": { "type": "integer", "minimum": 1, "maximum": MAX_WAIT, "description": "How long to wait, 45 by default." },
            }, "required": ["session_id"] },
            "annotations": read,
        })),
        (false, json!({
            "name": "start_session",
            "title": "Start a session",
            "description": "Starts an agent on a task, in its own git worktree and branch of the project, or in an empty folder with no_project for work that belongs to no repository. Returns at once; follow it with wait_for_session. The agent may stop to ask permission: wait_for_session reports the open card, which is your user's to decide.",
            "inputSchema": { "type": "object", "properties": {
                "prompt": { "type": "string", "description": "The task, written as you would brief an engineer." },
                "project": { "type": "string", "description": "Project name or path from list_projects. May be left out when there is only one." },
                "no_project": { "type": "boolean", "description": "true to run in a fresh empty folder with no repository: research, planning, questions. Leave project out." },
                "base": { "type": "string", "description": "What the branch starts from: another session's id, to build on its committed work, or a branch, tag or commit. The project's default branch when left out." },
                "harness": { "type": "string", "description": agents() },
                "model": { "type": "string", "description": "A model the harness takes. Its default when left out." },
                "effort": { "type": "string", "description": "How hard it thinks: low, medium, high, xhigh or max, where the model has that level. Its default when left out." },
                "title": { "type": "string", "description": "A short title for the sidebar. Generated when left out." },
                "issues": { "type": "array", "items": { "type": "string" }, "description": "Tracker issues it works on: ENG-123, or owner/repo#123." },
                "permission_mode": { "type": "string", "enum": ["auto", "manual", "plan"], "description": "auto, the default, asks the user about what looks risky; manual asks every time; plan only plans. Running without asking is the user's to turn on, in Dray." },
                "fast": { "type": "boolean", "description": "true for the agent's faster tier, which costs more. Only when the user asked for speed." },
                "no_worktree": { "type": "boolean", "description": "true to run in the project's own folder, with no branch: for work that changes no files of the repository." },
                "size": { "type": "string", "description": "With a sandbox provider as machine: its size, like 8cpu-16gb." },
            }, "required": ["prompt"] },
            "annotations": write,
        })),
        (false, json!({
            "name": "send_message",
            "title": "Message a session",
            "description": "Sends a follow-up to a session, as your user. Starts a turn when it is idle; queued until the current turn ends when it is running.",
            "inputSchema": { "type": "object", "properties": {
                "session_id": session_id,
                "message": { "type": "string" },
                "question_id": { "type": "string", "description": "When this answers one of the session's open_questions: its question_id, so it stops waiting. The answer must be your user's." },
            }, "required": ["session_id", "message"] },
            "annotations": write,
        })),
        (false, json!({
            "name": "stop_session",
            "title": "Stop a session",
            "description": "Stops the session's running turn. The session stays and can be messaged again.",
            "inputSchema": { "type": "object", "properties": { "session_id": session_id }, "required": ["session_id"] },
            "annotations": json!({ "readOnlyHint": false, "destructiveHint": true, "openWorldHint": false }),
        })),
        (false, json!({
            "name": "answer_card",
            "title": "Pass on the user's answer to a card",
            "description": "Passes your user's decision on an open card to the agent that is blocked on it. The decision is theirs, never yours: show them the card (what the agent wants to do, with its input, or what it asks, and every option), end your turn, and call this only after they reply. Do it for each card, even when the answer looks obvious, an earlier one was allowed, or the user is slow. If they haven't answered, leave the card open. A permission takes option_id, one of the card's options, some of which decline. Questions take answers: each question's text mapped to the chosen option's label, several labels comma-separated for multi-select, or free text.",
            "inputSchema": { "type": "object", "properties": {
                "session_id": session_id,
                "request_id": { "type": "string", "description": "The card's request_id." },
                "user_said": { "type": "string", "description": "Your user's reply about this card, in their own words. Without one you have nothing to pass on: ask them." },
                "option_id": { "type": "string", "description": "For a permission: the option your user chose." },
                "answers": { "type": "object", "additionalProperties": { "type": "string" }, "description": "For questions: question text → your user's answer." },
            }, "required": ["session_id", "request_id", "user_said"] },
            // Destructive, so a client that asks before such a call asks here too.
            "annotations": json!({ "readOnlyHint": false, "destructiveHint": true, "openWorldHint": false }),
        })),
        (true, json!({
            "name": "list_bots",
            "title": "List bots",
            "description": "The bots on this machine. A bot is one ongoing chat with instructions and memory of its own; the tasks it starts run hidden and report back to it. role is what it is for, and open_tasks what it has running, each readable with read_session. working=true means its chat is mid-turn. waiting=true means it or one of its tasks is blocked on the user, and open_cards says on what, each card naming the session answer_card takes.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read,
        })),
        (true, json!({
            "name": "read_bot",
            "title": "Read a bot",
            "description": "Where a bot's chat stands, as read_session tells it: the latest message into the chat (yours, or a task's report), what the bot has said since, and any open card in its chat or its tasks.",
            "inputSchema": { "type": "object", "properties": { "bot": bot }, "required": ["bot"] },
            "annotations": read,
        })),
        (true, json!({
            "name": "wait_for_bot",
            "title": "Wait for a bot",
            "description": "Waits up to 50 seconds for a bot to finish its turn or to need the user, then answers what read_bot does. timed_out=true means it is still working: call again to keep waiting.",
            "inputSchema": { "type": "object", "properties": {
                "bot": bot,
                "seconds": { "type": "integer", "minimum": 1, "maximum": MAX_WAIT, "description": "How long to wait, 45 by default." },
            }, "required": ["bot"] },
            "annotations": read,
        })),
        (false, json!({
            "name": "send_to_bot",
            "title": "Message a bot",
            "description": "Sends a message into a bot's chat as the user, starting its chat if it has none. Starts a turn when it is idle; queued until the current turn ends when it is running. Follow it with wait_for_bot.",
            "inputSchema": { "type": "object", "properties": {
                "bot": bot,
                "message": { "type": "string" },
            }, "required": ["bot", "message"] },
            "annotations": write,
        })),
    ];
    tools.extend(commands::catalog());
    tools
}

/// The tools a grant sees: a read-only one is never shown what it cannot call,
/// and reads this machine alone.
pub fn list(access: Access) -> Vec<Value> {
    let machine = json!({ "type": "string", "description": "Another machine, from list_machines. This one when left out." });
    catalog()
        .into_iter()
        .filter(|(read, _)| *read || access == Access::Full)
        .map(|(_, mut tool)| {
            let name = tool["name"].as_str().unwrap_or_default().to_string();
            if access == Access::Full && !HERE_ONLY.contains(&name.as_str()) {
                tool["inputSchema"]["properties"]["machine"] = match name.as_str() {
                    "start_session" => json!({ "type": "string", "description": "Where it runs: a machine from list_machines, or boat, instabox, agent37 or e2b for a fresh sandbox of its own. This machine when left out." }),
                    "list_sessions" => json!({ "type": "string", "description": "Another machine, from list_machines, or all. This one when left out." }),
                    _ => machine.clone(),
                };
            }
            tool
        })
        .collect()
}

/// `tools/call`, or `None` for a tool there is none of, which is a protocol
/// error. A tool's own failure is a result with `isError`, so the model reads
/// it and can try again.
pub async fn call(params: &Value, access: Access, sink: &Sink) -> Option<Value> {
    let name = params["name"].as_str().unwrap_or_default();
    let args = &params["arguments"];
    let (read, _) = catalog().into_iter().find(|(_, t)| t["name"] == name)?;
    if !read && access != Access::Full {
        return Some(failed("This assistant was connected read-only. Connect it again with full access to change anything.".into()));
    }
    Some(match place(name, args, access, sink).await {
        Ok(mut value) => {
            let image = value.as_object_mut().and_then(|v| v.remove(IMAGE));
            let mut content = vec![json!({ "type": "text", "text": serde_json::to_string_pretty(&value).unwrap_or_default() })];
            content.extend(image);
            json!({ "content": content, "structuredContent": value })
        }
        Err(why) => failed(why),
    })
}

/// Runs a tool on the machine it is about: the one named, else the one its
/// session is on, else here.
async fn place(name: &str, args: &Value, access: Access, sink: &Sink) -> Result<Value, String> {
    let named = given(args, "machine").filter(|_| !HERE_ONLY.contains(&name));
    if named.is_some() && access != Access::Full {
        return Err("This assistant was connected read-only, which covers this machine alone.".into());
    }
    let machine = match named {
        Some(m) if m == crate::projects::RUNS_HERE || m == dray_proto::machine_name() => None,
        // Placed by the CLI's own path, which starts sandboxes too.
        Some(m) if name == "start_session" => return start_session(args, Some(m), sink).await,
        Some(m) if name == "list_sessions" && m == "all" => return everywhere(sink).await,
        Some(m) => Some(m),
        None => match args["session_id"].as_str().filter(|_| access == Access::Full) {
            Some(id) if store::get_session_index_item(id).await.ok().flatten().is_none() => orchestration::holder_of(id).await,
            _ => None,
        },
    };
    let Some(machine) = machine else { return run(name, args, sink).await };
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

async fn everywhere(sink: &Sink) -> Result<Value, String> {
    let all = Request::ListSessions(ListSessions { all: true, ..Default::default() });
    let on = OnMachine { machine: "all".into(), request: Box::new(all) };
    orchestrate(Request::OnMachine(on), sink).await.map(commands::answer)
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

fn failed(why: String) -> Value {
    json!({ "content": [{ "type": "text", "text": why }], "isError": true })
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

/// [`named`] on another machine, off the list it answers itself: what an
/// assistant read there is a name this machine may not have. None for a
/// sandbox provider, which has no projects until it starts one.
async fn named_there(machine: &str, asked: &str) -> Option<String> {
    let saved = crate::machines::on(machine).await.ok()?;
    let listed = crate::machines::call(&saved, "mcp_tool", json!({ "name": "list_projects", "args": {} })).await.ok()?;
    let theirs = listed["projects"].as_array()?.iter().filter_map(|p| Some((p["name"].as_str()?, p["path"].as_str()?)));
    named(theirs, asked).map(str::to_string)
}

/// A project named by path, by name, or by its folder's name.
pub(super) async fn resolve_project(asked: Option<&str>) -> Result<String, String> {
    let projects = projects().await?;
    let Some(asked) = asked.map(str::trim).filter(|a| !a.is_empty()) else {
        return match projects.as_slice() {
            [only] => Ok(only.path.clone()),
            [] => Err("No projects on this machine yet. Add one in Dray first, or pass no_project for work that needs no repository.".into()),
            _ => Err(format!(
                "Which project? One of: {}. Or pass no_project for work that needs no repository.",
                projects.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")
            )),
        };
    };
    named(projects.iter().map(|p| (p.name.as_str(), p.path.as_str())), asked)
        .map(str::to_string)
        .ok_or_else(|| {
            format!(
                "No project {asked}. One of: {}",
                projects.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")
            )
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
    let snapshot = store::get_session_by_id(session_id, Some(2), None, None)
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
        if settled || blocked {
            return Ok(false);
        }
        if started.elapsed() >= limit {
            return Ok(true);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn wait_for_session(session_id: &str, seconds: Option<u64>) -> Result<Value, String> {
    let timed_out = wait_on(session_id, seconds, None).await?;
    let mut answer = read_session(session_id).await?;
    answer["timed_out"] = json!(timed_out);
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
    answer["timed_out"] = json!(timed_out);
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
            let there = match (&machine, &asked) {
                (Some(machine), Some(asked)) => named_there(machine, asked).await,
                _ => None,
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
    fn a_read_only_grant_reads_bots_but_never_messages_one() {
        let names = |access| list(access).iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let read = names(Access::Read);
        assert!(["list_bots", "read_bot", "wait_for_bot"].iter().all(|t| read.contains(&t.to_string())));
        assert!(!read.contains(&"send_to_bot".to_string()));
        assert!(names(Access::Full).contains(&"send_to_bot".to_string()));
    }

    #[test]
    fn no_two_tools_share_a_name_and_every_one_says_what_it_is() {
        let all = catalog();
        let mut names: Vec<_> = all.iter().map(|(_, t)| t["name"].as_str().unwrap()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all.len());
        for (read, tool) in &all {
            let name = &tool["name"];
            assert!(tool["title"].is_string() && tool["description"].as_str().is_some_and(|d| d.len() > 20), "{name}");
            // A client may run a readOnlyHint tool without asking its user.
            assert!(!read || tool["annotations"]["readOnlyHint"] == true, "{name} is offered to read-only grants");
            for needed in tool["inputSchema"]["required"].as_array().into_iter().flatten() {
                assert!(tool["inputSchema"]["properties"][needed.as_str().unwrap()].is_object(), "{name}: {needed}");
            }
        }
    }

    #[test]
    fn a_read_only_grant_stays_on_this_machine() {
        assert!(list(Access::Read).iter().all(|t| t["inputSchema"]["properties"]["machine"].is_null()));
        assert!(list(Access::Full).iter().any(|t| t["name"] == "read_session" && t["inputSchema"]["properties"]["machine"].is_object()));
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
