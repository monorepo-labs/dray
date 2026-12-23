//! The rest of the `dray` command as tools: what an agent on this machine can
//! ask of it, its assistant can too. Each tool builds the request the CLI
//! would send and answers what the CLI would print as JSON, so neither can
//! drift from the other. Verbs of one kind share a tool, reads apart from
//! changes, since clients let their user allow the two separately.
//!
//! Left out, and why, in MCP-PLAN.md: whatever hands out a secret, moves this
//! server's own reach or link, or speaks as an agent in its own chat.

use dray_proto::*;
use serde_json::{json, Map, Value};

use super::tools::{blank, given, orchestrate, resolve_project, text};
use crate::sink::Sink;

/// The most of a page, a terminal or a log one answer hands back.
const OUTPUT_CHARS: usize = 20_000;
/// A picture bigger than this is named by its path instead of sent.
const IMAGE_BYTES: u64 = 4 << 20;

/// Runs one of the CLI's verbs; `None` for a name that is none of them.
pub async fn run(name: &str, args: &Value, sink: &Sink) -> Option<Result<Value, String>> {
    Some(match name {
        "update_session" => update_session(args, sink).await,
        "use_browser" => browser(args, sink).await,
        _ => match request(name, args).await {
            Ok(Some(request)) => orchestrate(request, sink).await.map(answer),
            Ok(None) => return None,
            Err(why) => Err(why),
        },
    })
}

/// What `bot_memory` looks for.
pub fn bot_memory(args: &Value) -> BotMemory {
    BotMemory {
        from_session_id: None,
        query: given(args, "query").unwrap_or_default(),
        bots: strings(&args["bots"]),
        file: given(args, "file"),
    }
}

/// The request a one-request tool makes.
async fn request(name: &str, args: &Value) -> Result<Option<Request>, String> {
    let action = args["action"].as_str().unwrap_or_default();
    let need = |key: &str| text(args, key).map(str::to_string);
    let on = |key: &str| args[key].as_bool().unwrap_or_default();
    Ok(Some(match (name, action) {
        ("settle_session", _) => Request::SettleSession(SettleSession {
            session_id: need("session_id")?,
            settled: args["settled"].as_bool().unwrap_or(true),
            delete_worktree: on("delete_worktree"),
            from_session_id: None,
        }),
        ("link_issues", _) => Request::LinkIssues(LinkIssues {
            session_id: need("session_id")?,
            issues: issues(&args["issues"])?,
            unlink: on("unlink"),
        }),
        ("change_bot", "create") => Request::CreateBot(CreateBot {
            name: need("name")?,
            shape: given(args, "shape"),
            hue: None,
            colour: given(args, "colour"),
            harness: given(args, "harness"),
            model: given(args, "model"),
            effort: given(args, "effort"),
            parent_session_id: None,
        }),
        ("change_bot", "rename") => Request::RenameBot(RenameBot { bot: need("bot")?, name: need("name")? }),
        ("change_bot", "remove") => Request::RemoveBot(BotRef { bot: need("bot")? }),
        ("bot_memory", _) => Request::BotMemory(bot_memory(args)),
        ("list_routines", _) => Request::ListRoutines(RoutineScope { bot: given(args, "bot"), from_session_id: None }),
        ("change_routine", "add") => Request::AddRoutine(AddRoutine {
            bot: Some(need("bot")?),
            from_session_id: None,
            name: need("name")?,
            prompt: need("prompt")?,
            every: given(args, "every"),
            at: given(args, "at"),
            days: given(args, "days"),
            check: given(args, "check"),
        }),
        ("change_routine", "pause" | "resume") => Request::SetRoutinePaused(SetRoutinePaused {
            routine: need("routine")?,
            paused: action == "pause",
            from_session_id: None,
        }),
        ("change_routine", "run") => Request::RunRoutine(RoutineRef { routine: need("routine")?, from_session_id: None }),
        ("change_routine", "remove") => Request::RemoveRoutine(RoutineRef { routine: need("routine")?, from_session_id: None }),
        ("list_library", _) => Request::ListLibrary(RoutineScope { bot: Some(need("bot")?), from_session_id: None }),
        ("change_library", "add") => Request::AddLibraryItem(AddLibraryItem {
            bot: Some(need("bot")?),
            from_session_id: None,
            target: need("target")?,
            title: given(args, "title"),
        }),
        ("change_library", "remove") => Request::RemoveLibraryItem(LibraryItemRef {
            item: need("target")?,
            bot: Some(need("bot")?),
            from_session_id: None,
        }),
        ("list_drafts", _) => {
            let project_path = match given(args, "project") {
                Some(p) => Some(resolve_project(Some(&p)).await?),
                None => None,
            };
            Request::ListDrafts(ListSessions { all: project_path.is_none(), project_path, parent_session_id: None })
        }
        ("change_draft", "create") => Request::CreateDraft(CreateDraft {
            prompt: need("prompt")?,
            project_path: Some(resolve_project(args["project"].as_str()).await?),
            model: given(args, "model"),
            effort: given(args, "effort"),
            harness: given(args, "harness"),
            base: given(args, "base"),
            ..Default::default()
        }),
        ("change_draft", "start") => Request::StartDraft(StartDraft { id: need("draft_id")?, parent_session_id: None }),
        ("change_draft", "remove") => Request::RemoveDraft(DraftId { id: need("draft_id")? }),
        ("list_machines", _) => Request::ListServers,
        ("change_machine", "add") => {
            let address = need("address")?;
            if address.contains("://") {
                return Err("That address needs a token, and tokens stay out of chats. Add it in the Dray app, under Settings, Servers.".into());
            }
            Request::AddServer(AddServer { name: need("name")?, address, token: None })
        }
        ("change_machine", "rename") => Request::RenameServer(RenameServer { name: need("name")?, new_name: need("new_name")? }),
        ("change_machine", "connect" | "disconnect") => {
            Request::SetServerOn(SetServerOn { name: need("name")?, on: action == "connect" })
        }
        ("change_machine", "remove") => Request::RemoveServer(ServerRef { name: need("name")? }),
        ("read_sandboxes" | "change_sandboxes", _) => Request::Sandbox(SandboxCall {
            verb: sandbox(name, args)?,
            account: given(args, "account"),
        }),
        ("list_plugins", _) => Request::Plugin(match given(args, "name") {
            Some(name) => PluginRequest::Listing { name },
            None => PluginRequest::List,
        }),
        ("change_plugin", "add") => Request::Plugin(PluginRequest::Add { source: need("source")? }),
        ("change_plugin", "remove") => Request::Plugin(PluginRequest::Remove { id: need("id")? }),
        ("use_terminal", _) => Request::Terminal(TerminalRequest {
            session_id: need("session_id")?,
            action: terminal(args)?,
            tab: given(args, "tab"),
        }),
        ("share_port", _) => {
            let port = || {
                let port = args["port"].as_u64().and_then(|p| u16::try_from(p).ok());
                port.filter(|p| *p > 0).ok_or("port is required")
            };
            Request::Share(ShareRequest {
                session_id: need("session_id")?,
                action: match action {
                    "start" => ShareAction::Start { port: port()? },
                    "stop" => ShareAction::Stop { port: port()? },
                    "list" => ShareAction::List,
                    _ => return Err(unknown(name, action)),
                },
            })
        }
        ("dictation_models", "list") => Request::ListTranscription,
        ("dictation_models", "download") => Request::DownloadTranscription(TranscriptionModelRef { model: need("model")? }),
        ("dictation_models", "cancel") => Request::CancelTranscriptionDownload(TranscriptionModelRef { model: need("model")? }),
        ("dictation_models", "use") => Request::SelectTranscription(TranscriptionModelRef { model: need("model")? }),
        ("dictation_models", "delete") => Request::DeleteTranscription(TranscriptionModelRef { model: need("model")? }),
        ("list_secrets", _) => Request::ListSecrets,
        _ if dray_mcp::catalog::reads(name).is_some() => return Err(unknown(name, action)),
        _ => return Ok(None),
    }))
}

fn unknown(name: &str, action: &str) -> String {
    let listed = dray_mcp::catalog::catalog().into_iter().find(|(_, t)| t["name"] == name).map(|(_, t)| t["inputSchema"]["properties"]["action"]["enum"].clone());
    let takes = listed.as_ref().and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
    match action {
        "" => format!("action is required: {takes}"),
        _ => format!("{name} has no action {action}. It takes {takes}."),
    }
}

fn strings(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

/// Issues to tag. A bare identifier is taken too, being how `start_session`
/// spells them and how a model repeats it here.
fn issues(list: &Value) -> Result<Vec<IssueInput>, String> {
    let one = |issue: &Value| match issue.as_str() {
        Some(id) => Ok(IssueInput { identifier: id.into(), ..Default::default() }),
        None => serde_json::from_value(issue.clone()).map_err(|_| "Each issue needs an identifier: ENG-123, or owner/repo#123.".to_string()),
    };
    match list.as_array() {
        Some(list) if !list.is_empty() => list.iter().map(one).collect(),
        _ => Err("issues is required".into()),
    }
}

fn sandbox(name: &str, args: &Value) -> Result<SandboxRequest, String> {
    let verb = args[if name == "read_sandboxes" { "what" } else { "action" }].as_str().unwrap_or_default();
    let repo = || text(args, "repo").map(str::to_string);
    Ok(match (name, verb) {
        ("read_sandboxes", "status") => SandboxRequest::Status,
        ("read_sandboxes", "base") => SandboxRequest::Show { repo: repo()? },
        ("read_sandboxes", "log") => SandboxRequest::Log { repo: repo()?, app: given(args, "app") },
        ("read_sandboxes", "detect") => SandboxRequest::Detect { repo: repo()?, save: false },
        ("read_sandboxes", "sign_in") => SandboxRequest::SignInProgress,
        ("change_sandboxes", "save_detected") => SandboxRequest::Detect { repo: repo()?, save: true },
        ("change_sandboxes", "set") => {
            let mut change: SandboxSetupChange =
                serde_json::from_value(args["setup"].clone()).map_err(|_| "setup is required: what to change")?;
            // Values belong to the masked card in the app, whatever a model sends.
            change.env.clear();
            SandboxRequest::Set { repo: repo()?, change }
        }
        ("change_sandboxes", "build") => {
            SandboxRequest::Build { repo: repo()?, fresh: args["fresh"].as_bool().unwrap_or_default() }
        }
        ("change_sandboxes", "cancel_build") => SandboxRequest::Cancel { repo: repo()? },
        ("change_sandboxes", "remove_base") => SandboxRequest::Remove { repo: repo()? },
        ("change_sandboxes", "sign_in") => SandboxRequest::SignInStart { agent: text(args, "agent")?.into() },
        ("change_sandboxes", "cancel_sign_in") => SandboxRequest::SignInCancel,
        ("change_sandboxes", "disconnect") => SandboxRequest::Disconnect { provider: text(args, "provider")?.into() },
        ("read_sandboxes", _) => return Err("what is one of status, base, log, detect, sign_in".into()),
        _ => return Err(unknown(name, verb)),
    })
}

/// The arguments as the wire spells an action: its own fields, blanks out.
fn action_fields(args: &Value) -> Map<String, Value> {
    let mut fields = args.as_object().cloned().unwrap_or_default();
    fields.retain(|_, v| !blank(v));
    fields.remove("session_id");
    fields
}

fn terminal(args: &Value) -> Result<TerminalAction, String> {
    let mut fields = action_fields(args);
    // Keystrokes may be blank on purpose: a bare Enter, a space.
    if let Some(typed) = args["text"].as_str() {
        fields.insert("text".into(), json!(typed));
    }
    let cap = args["timeout_ms"].as_u64().unwrap_or(30_000).min(50_000);
    fields.insert("timeout_ms".into(), json!(cap));
    serde_json::from_value(Value::Object(fields)).map_err(|e| format!("use_terminal: {e}"))
}

fn browser_action(args: &Value) -> Result<BrowserAction, String> {
    let mut fields = action_fields(args);
    // Blank on purpose here: it empties the field, or picks the empty option.
    let typed = match args["action"].as_str() {
        Some("fill" | "type") => "text",
        Some("select") => "value",
        _ => "",
    };
    if let Some(text) = args[typed].as_str() {
        fields.insert(typed.into(), json!(text));
    }
    let target = fields.remove("target");
    let find = fields.remove("find");
    if let Some(at) = find.or(target.map(|t| json!({ "by": "target", "target": t }))) {
        fields.insert("at".into(), at);
    }
    // A path would name a file on this machine, which the caller can't open.
    fields.remove("path");
    serde_json::from_value(Value::Object(fields)).map_err(|e| format!("use_browser: {}", e.to_string().replace("`at`", "`target`")))
}

async fn browser(args: &Value, sink: &Sink) -> Result<Value, String> {
    let action = browser_action(args)?;
    let shot = matches!(action, BrowserAction::Screenshot { .. });
    let request = Request::Browser(BrowserRequest { session_id: text(args, "session_id")?.into(), action });
    let Response::Browser { output, data } = orchestrate(request, sink).await? else {
        return Err("unexpected answer from the browser".into());
    };
    let mut said = json!({ "output": cut(&output) });
    if shot {
        let path = data["path"].as_str().unwrap_or(output.trim()).to_string();
        if let Some(image) = picture(&path).await {
            said[dray_mcp::wire::IMAGE] = image;
        }
    }
    Ok(said)
}

/// A screenshot's bytes, so an assistant that can't open this machine's files
/// still sees the page.
async fn picture(path: &str) -> Option<Value> {
    use base64::Engine as _;
    let size = tokio::fs::metadata(path).await.ok()?.len();
    if size > IMAGE_BYTES {
        return None;
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    let kind = if bytes.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
    Some(json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(bytes), "mimeType": kind }))
}

/// Each change is a request of its own, so what one refuses leaves the ones
/// before it made; the error says which.
async fn update_session(args: &Value, sink: &Sink) -> Result<Value, String> {
    let session_id = text(args, "session_id")?.to_string();
    let mut todo: Vec<(&str, Request)> = Vec::new();
    if let Some(title) = given(args, "title") {
        todo.push(("title", Request::RenameSession(RenameSession { session_id: session_id.clone(), title })));
    }
    let (model, effort) = (given(args, "model"), given(args, "effort"));
    if model.is_some() || effort.is_some() {
        todo.push(("model", Request::SetModel(SetModel { session_id: session_id.clone(), model, effort })));
    }
    if args["detach"].as_bool() == Some(true) {
        todo.push(("detach", Request::DetachSession(SessionRef { session_id: session_id.clone() })));
    }
    if let Some(bot) = given(args, "attach_to_bot") {
        todo.push(("attach_to_bot", Request::AttachSession(AttachSession { session_id: session_id.clone(), bot })));
    }
    if let Some(aside) = args["set_aside"].as_bool() {
        todo.push(("set_aside", Request::SetAside(SetAside { session_id: session_id.clone(), aside })));
    }
    if todo.is_empty() {
        return Err("Nothing to change: give a title, model, effort, set_aside, attach_to_bot or detach.".into());
    }
    let mut changed = Vec::new();
    for (what, request) in todo {
        match orchestrate(request, sink).await {
            Ok(_) => changed.push(what),
            Err(why) if changed.is_empty() => return Err(why),
            Err(why) => return Err(format!("{} changed, but {what} was refused: {why}", changed.join(", "))),
        }
    }
    Ok(json!({ "session_id": session_id, "changed": changed }))
}

/// A response as a tool's answer: its fields without the wire's tag.
pub fn answer(response: Response) -> Value {
    let mut value = serde_json::to_value(response).unwrap_or_default();
    if let Some(fields) = value.as_object_mut() {
        fields.remove("status");
        if let Some(output) = fields.get("output").and_then(Value::as_str).map(cut) {
            fields.insert("output".into(), json!(output));
        }
    }
    if let Some(text) = value["data"]["text"].as_str().map(cut) {
        value["data"]["text"] = json!(text);
    }
    match value {
        Value::Object(fields) if fields.is_empty() => json!({ "done": true }),
        value => snake(value),
    }
}

/// The end of a long output, which is where an error is.
fn cut(output: &str) -> String {
    match output.chars().count().saturating_sub(OUTPUT_CHARS) {
        0 => output.to_string(),
        skip => format!("…{}", output.chars().skip(skip).collect::<String>()),
    }
}

/// The wire's camelCase as the snake_case every tool here speaks. A key that
/// is somebody's data, a path or a variable's name, is left as it is.
fn snake(value: Value) -> Value {
    let rename = |key: String| match key.chars().all(|c| c.is_ascii_alphanumeric()) && key.starts_with(|c: char| c.is_ascii_lowercase()) {
        true => key.chars().fold(String::new(), |mut out, c| {
            if c.is_ascii_uppercase() {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
            out
        }),
        false => key,
    };
    match value {
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (rename(k), snake(v))).collect()),
        Value::Array(list) => Value::Array(list.into_iter().map(snake).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_browser_action_offered_is_one_the_wire_has() {
        for action in dray_mcp::catalog::BROWSER_ACTIONS {
            let args = json!({
                "session_id": "s", "action": action, "url": "https://a.test", "target": "@e1", "text": "t", "key": "Enter",
                "value": "v", "direction": "down", "amount": 100, "what": if action == "is" { "visible" } else { "text" },
                "id": 1, "js": "1", "width": 1, "height": 1, "name": "iPhone 15", "percent": 100,
            });
            if let Err(why) = browser_action(&args) {
                panic!("{action}: {why}");
            }
        }
    }

    #[test]
    fn a_missing_element_is_named_as_the_tool_names_it() {
        let why = browser_action(&json!({ "action": "click" })).unwrap_err();
        assert!(why.contains("`target`"), "{why}");
        assert!(browser_action(&json!({ "action": "click", "find": { "by": "text", "text": "Save" } })).is_ok());
    }

    #[test]
    fn a_blank_text_empties_a_field_and_a_blank_elsewhere_is_left_out() {
        let act = |args| browser_action(&args);
        let filled = act(json!({ "action": "fill", "target": "@e1", "text": "" }));
        assert!(matches!(filled, Ok(BrowserAction::Fill { text, .. }) if text.is_empty()));
        assert!(matches!(act(json!({ "action": "type", "target": "@e1", "text": " " })), Ok(BrowserAction::Type { text, .. }) if text == " "));
        assert!(matches!(act(json!({ "action": "select", "target": "@e1", "value": "" })), Ok(BrowserAction::Select { value, .. }) if value.is_empty()));
        assert!(act(json!({ "action": "fill", "target": "@e1" })).is_err());
        assert!(matches!(act(json!({ "action": "wait", "text": "", "ms": 5 })), Ok(BrowserAction::Wait { text: None, .. })));
    }

    #[test]
    fn terminal_actions_read_and_a_wait_stays_inside_a_call() {
        let run = terminal(&json!({ "action": "run", "command": "ls", "timeout_ms": 600_000 })).unwrap();
        assert!(matches!(run, TerminalAction::Run { timeout_ms: Some(50_000), .. }));
        for action in ["read", "list", "wait"] {
            assert!(terminal(&json!({ "action": action })).is_ok(), "{action}");
        }
        let typed = terminal(&json!({ "action": "type", "text": " ", "enter": true })).unwrap();
        assert!(matches!(typed, TerminalAction::Type { text, enter: true } if text == " "));
    }

    #[tokio::test]
    async fn every_action_a_tool_lists_makes_a_request() {
        let all = json!({
            "session_id": "s", "bot": "b", "name": "n", "routine": "r", "prompt": "p", "every": "1h", "target": "t",
            "draft_id": "d", "address": "root@box", "new_name": "m", "repo": "a/b", "setup": {}, "agent": "gh",
            "provider": "boat", "source": "x", "id": "x", "port": 3000, "model": "m", "issues": ["ENG-1"], "command": "ls",
            "text": "t", "key": "enter",
        });
        for (_, tool) in dray_mcp::catalog::catalog() {
            let name = tool["name"].as_str().unwrap();
            // These have a path of their own; a draft's project needs a home.
            const APART: [&str; 14] = [
                "update_session", "use_browser", "list_projects", "list_sessions", "read_session", "wait_for_session",
                "start_session", "send_message", "stop_session", "answer_card", "list_bots", "read_bot", "wait_for_bot", "send_to_bot",
            ];
            if APART.contains(&name) {
                continue;
            }
            let field = if name == "read_sandboxes" { "what" } else { "action" };
            let actions = tool["inputSchema"]["properties"][field]["enum"].as_array().cloned().unwrap_or(vec![json!("")]);
            for action in actions {
                if name == "change_draft" && action == "create" {
                    continue;
                }
                let mut args = all.clone();
                args[field] = action.clone();
                let made = request(name, &args).await;
                assert!(matches!(made, Ok(Some(_))), "{name} {action}: {made:?}");
            }
        }
    }

    #[tokio::test]
    async fn no_secret_goes_in_through_a_tool() {
        let add = json!({ "action": "add", "name": "n", "address": "wss://box.example" });
        assert!(request("change_machine", &add).await.unwrap_err().contains("token"));
        let set = json!({ "action": "set", "repo": "a/b", "setup": { "env": [{ "name": "KEY", "value": "v" }] } });
        let Ok(SandboxRequest::Set { change, .. }) = sandbox("change_sandboxes", &set) else { panic!("not a set") };
        assert!(change.env.is_empty());
    }

    #[test]
    fn an_issue_is_taken_as_an_object_or_its_identifier_alone() {
        let read = issues(&json!([{ "identifier": "ENG-1", "title": "T" }, "a/b#2"])).unwrap();
        assert_eq!((read[0].title.as_deref(), read[1].identifier.as_str()), (Some("T"), "a/b#2"));
        assert!(issues(&json!([{ "title": "T" }])).unwrap_err().contains("identifier"));
    }

    #[test]
    fn answers_speak_snake_case_and_leave_data_alone() {
        let said = snake(json!({ "sessionId": "s", "env": { "API_KEY": true, "apps/web": 1 }, "rows": [{ "nextRun": null }] }));
        assert_eq!(said, json!({ "session_id": "s", "env": { "API_KEY": true, "apps/web": 1 }, "rows": [{ "next_run": null }] }));
    }
}
