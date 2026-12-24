//! What a tool call is called, and what it acted on (`lib/tools.ts`).

use std::sync::LazyLock;

use dray_core::events::ToolType;
use regex::Regex;
use serde_json::{Map, Value};

fn field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key)?.as_str()
}

fn nested<'a>(input: &'a Value, key: &str) -> Option<&'a Value> {
    input.get(key).filter(|v| v.is_object())
}

fn filled(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

/// The path a call carries, whatever its harness calls the field.
fn path_field(input: &Value) -> Option<&str> {
    ["file_path", "path", "notebook_path", "target_file", "target_directory"]
        .iter()
        .find_map(|k| field(input, k))
}

/// The interesting argument, shown beside the tool's name.
pub fn summary(name: &str, kind: ToolType, input: &Value) -> Option<String> {
    let own = |s: Option<&str>| s.map(str::to_string);
    match name {
        "Skill" => return own(field(input, "skill")),
        "skill" => {
            let tail = field(input, "location").and_then(|l| l.rsplit('/').next());
            return own(tail.or_else(|| field(input, "name")));
        }
        "toolbox" => return own(field(input, "search").or_else(|| field(input, "open"))),
        "subagent" if kind != ToolType::SubagentSpawn && field(input, "action") != Some("wait") => {
            return own(field(input, "agent"));
        }
        "use_tool" => return own(field(input, "tool_name")),
        _ => {}
    }
    // Ahead of the path: a search names a directory too, and that is only its scope.
    if let Some(pattern) = filled(field(input, "pattern")) {
        return Some(pattern.into());
    }
    if let Some(path) = filled(path_field(input)) {
        return Some(shorten_path(path));
    }
    if let Some(request) = nested(input, "request") {
        return own(field(request, "task").or_else(|| field(request, "query")));
    }
    match kind {
        ToolType::Shell => own(field(input, "command")),
        ToolType::Search => own(field(input, "query")),
        ToolType::Web => own(field(input, "url").or_else(|| field(input, "query"))),
        ToolType::SubagentSpawn => own(field(input, "description"))
            .or_else(|| subagent_brief(input).map(|b| b.task))
            .or_else(|| own(field(input, "subagent_type"))),
        _ => own(["description", "command", "query", "prompt"]
            .iter()
            .find_map(|k| field(input, k))),
    }
}

/// How many questions a call asks. `None` for one that asks none.
pub fn question_count(name: &str, input: &Value) -> Option<usize> {
    let (_, [.., noun]) = VERBS.iter().find(|(n, _)| *n == name)?;
    let questions = input.get("questions").filter(|_| *noun == "question")?;
    questions.as_array().map(Vec::len)
}

/// `[running, done, noun]` by the name the harness sends. The noun is what a
/// collapsed run counts.
#[rustfmt::skip]
const VERBS: &[(&str, [&str; 3])] = &[
    ("Read", ["Reading", "Read", "file"]),
    ("NotebookRead", ["Reading", "Read", "notebook"]),
    ("Edit", ["Editing", "Edited", "file"]),
    ("NotebookEdit", ["Editing", "Edited", "notebook"]),
    ("Write", ["Writing", "Wrote", "file"]),
    ("Bash", ["Bash", "Bash", "command"]),
    ("BashOutput", ["Reading output", "Read output", "output"]),
    ("KillShell", ["Killing shell", "Killed shell", "shell"]),
    ("Grep", ["Searching", "Searched", "pattern"]),
    ("Glob", ["Searching", "Searched", "pattern"]),
    ("WebFetch", ["Fetching", "Fetched", "page"]),
    ("WebSearch", ["Searching web", "Searched web", "query"]),
    ("AskUserQuestion", ["Asking", "Asked", "question"]),
    ("Skill", ["Reading Skill", "Read Skill", "skill"]),
    ("shell", ["Bash", "Bash", "command"]),
    ("apply_patch", ["Editing", "Edited", "file"]),
    ("web_search", ["Searching web", "Searched web", "query"]),
    ("view_image", ["Viewing", "Viewed", "image"]),
    ("image_generation", ["Generating image", "Generated image", "image"]),
    ("sleep", ["Waiting", "Waited", "pause"]),
    ("bash", ["Bash", "Bash", "command"]),
    ("powershell", ["PowerShell", "PowerShell", "command"]),
    ("read", ["Reading", "Read", "file"]),
    ("write", ["Writing", "Wrote", "file"]),
    ("edit", ["Editing", "Edited", "file"]),
    ("grep", ["Searching", "Searched", "pattern"]),
    ("find", ["Searching", "Searched", "pattern"]),
    ("ls", ["Listing", "Listed", "directory"]),
    ("read_file", ["Reading", "Read", "file"]),
    ("write_file", ["Writing", "Wrote", "file"]),
    ("edit_file", ["Editing", "Edited", "file"]),
    ("glob_files", ["Searching", "Searched", "pattern"]),
    ("grep_files", ["Searching", "Searched", "pattern"]),
    ("web_fetch", ["Fetching", "Fetched", "page"]),
    ("skill", ["Reading Skill", "Read Skill", "skill"]),
    ("subagent", ["Delegating", "Delegated", "task"]),
    ("subagent_wait", ["Waiting for subagents", "Waited for subagents", "wait"]),
    ("subagent_message", ["Messaging", "Messaged", "subagent"]),
    ("subagent_status", ["Checking", "Checked", "subagent"]),
    ("subagent_stop", ["Stopping", "Stopped", "subagent"]),
    ("subagent_close", ["Closing", "Closed", "subagent"]),
    ("capability_search", ["Searching", "Searched", "capability"]),
    ("toolbox", ["Using toolbox", "Used toolbox", "call"]),
    ("toolbox_search", ["Searching tools", "Searched tools", "search"]),
    ("toolbox_open", ["Opening", "Opened", "entry"]),
    ("read_tool_result", ["Reading output", "Read output", "result"]),
    ("run_terminal_command", ["Bash", "Bash", "command"]),
    ("search_replace", ["Editing", "Edited", "file"]),
    ("list_dir", ["Listing", "Listed", "directory"]),
    ("todo_write", ["Todo", "Todo", "todo list"]),
    ("TodoWrite", ["Todo", "Todo", "todo list"]),
    ("ask_user_question", ["Asking", "Asked", "question"]),
    ("get_command_or_subagent_output", ["Reading output", "Read output", "output"]),
    ("spawn_subagent", ["Delegating", "Delegated", "task"]),
    ("kill_command_or_subagent", ["Stopping", "Stopped", "task"]),
    ("monitor", ["Watching", "Watched", "command"]),
    ("search", ["Searching web", "Searched web", "query"]),
    ("search_tool", ["Finding tool", "Found tool", "tool"]),
    ("use_tool", ["Running", "Ran", "tool"]),
    ("workflow", ["Running workflow", "Ran workflow", "workflow"]),
    ("scheduler_create", ["Scheduling", "Scheduled", "task"]),
    ("scheduler_list", ["Reading schedule", "Read schedule", "schedule"]),
    ("scheduler_delete", ["Unscheduling", "Unscheduled", "task"]),
    ("enter_plan_mode", ["Entering plan mode", "Entered plan mode", "plan"]),
    ("exit_plan_mode", ["Presenting plan", "Presented plan", "plan"]),
    ("glob", ["Searching", "Searched", "pattern"]),
    ("list", ["Listing", "Listed", "directory"]),
    ("patch", ["Editing", "Edited", "file"]),
    ("webfetch", ["Fetching", "Fetched", "page"]),
    ("websearch", ["Searching web", "Searched web", "query"]),
    ("todowrite", ["Todo", "Todo", "todo list"]),
    ("task", ["Delegating", "Delegated", "task"]),
    ("run_command", ["Bash", "Bash", "command"]),
    ("view_file", ["Reading", "Read", "file"]),
    ("write_to_file", ["Writing", "Wrote", "file"]),
    ("replace_file_content", ["Editing", "Edited", "file"]),
    ("multi_replace_file_content", ["Editing", "Edited", "file"]),
    ("sed_file", ["Editing", "Edited", "file"]),
    ("grep_search", ["Searching", "Searched", "pattern"]),
    ("find_by_name", ["Searching", "Searched", "pattern"]),
    ("search_web", ["Searching web", "Searched web", "query"]),
    ("read_url_content", ["Fetching", "Fetched", "page"]),
    ("ask_question", ["Asking", "Asked", "question"]),
    ("invoke_subagent", ["Delegating", "Delegated", "task"]),
    ("browser_subagent", ["Browsing", "Browsed", "task"]),
    ("command_status", ["Reading output", "Read output", "output"]),
];

/// Verbs that differ where a run is counted: ones that say their object twice,
/// and Bash, which reads better conjugated there.
#[rustfmt::skip]
const GROUP_VERBS: &[(&str, [&str; 2])] = &[
    ("Bash", ["Running", "Ran"]),
    ("TodoWrite", ["Updating", "Updated"]),
    ("todo_write", ["Updating", "Updated"]),
    ("BashOutput", ["Reading", "Read"]),
    ("KillShell", ["Killing", "Killed"]),
    ("WebSearch", ["Searching", "Searched"]),
    ("shell", ["Running", "Ran"]),
    ("web_search", ["Searching", "Searched"]),
    ("run_command", ["Running", "Ran"]),
    ("search_web", ["Searching", "Searched"]),
    ("image_generation", ["Generating", "Generated"]),
    ("Skill", ["Reading", "Read"]),
    ("skill", ["Reading", "Read"]),
    ("read_tool_result", ["Reading", "Read"]),
];

fn verbs(name: &str) -> Option<&'static [&'static str; 3]> {
    VERBS.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
}

/// What a delegated run was asked to do, and with what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    pub task: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The child's own name, where its harness gives it one.
    pub agent: Option<String>,
}

/// The brief a spawning call carries, in either of fx's two shapes.
pub fn subagent_brief(input: &Value) -> Option<Brief> {
    let own = |v: &Value, k: &str| field(v, k).map(str::to_string);
    let task = |s: Option<&str>| filled(s.map(str::trim)).map(str::to_string);
    if let Some(request) = nested(input, "request") {
        return Some(Brief {
            task: task(field(request, "task"))?,
            model: own(request, "model"),
            effort: own(request, "effort"),
            agent: None,
        });
    }
    let message = (field(input, "action") == Some("message")).then(|| field(input, "message"))?;
    Some(Brief {
        task: task(message)?,
        model: own(input, "model"),
        effort: own(input, "effort"),
        agent: own(input, "agent"),
    })
}

/// The model and effort a child runs on, as words: "gpt 6 luna low".
pub fn run_settings(input: &Value) -> String {
    let request = nested(input, "request").unwrap_or(input);
    let model = field(request, "model").map(|m| m.replace('-', " "));
    let effort = field(request, "effort").map(str::to_string);
    let said: Vec<_> = [model, effort]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    said.join(" ")
}

/// The sentence a `Skill` call was given, where the model wrote one.
pub fn skill_brief(input: &Value) -> Option<String> {
    filled(field(input, "args").map(str::trim)).map(str::to_string)
}

/// The name a row's verb is looked up by: fx's `subagent` and `toolbox` are one
/// tool each for several acts.
pub fn verb_name(name: &str, kind: ToolType, input: &Value) -> String {
    if name == "toolbox" {
        return if filled(field(input, "search")).is_some() {
            "toolbox_search"
        } else if field(input, "kind") == Some("skill") {
            "skill"
        } else {
            "toolbox_open"
        }
        .into();
    }
    if name != "subagent" || kind == ToolType::SubagentSpawn {
        return name.into();
    }
    match filled(field(input, "action")) {
        Some(action) => format!("subagent_{action}"),
        None => name.into(),
    }
}

/// One row's label: "Reading" while it runs, "Read" once it has.
pub fn label(name: &str, pending: bool) -> String {
    match verbs(name) {
        Some(v) => v[usize::from(!pending)].into(),
        None => mcp_label(name).unwrap_or_else(|| name.into()),
    }
}

fn plural(noun: &str, count: usize) -> String {
    if count == 1 {
        return noun.into();
    }
    let consonant_y = noun
        .strip_suffix('y')
        .filter(|s| s.chars().next_back().is_some_and(|c| !"aeiou".contains(c)));
    match consonant_y {
        Some(stem) => format!("{stem}ies"),
        None => format!("{noun}s"),
    }
}

/// The verb a collapsed run reads under.
pub fn group_verb(name: &str, pending: bool) -> String {
    match GROUP_VERBS.iter().find(|(n, _)| *n == name) {
        Some((_, v)) => v[usize::from(!pending)].into(),
        None => label(name, pending),
    }
}

/// `mcp__computer__click` as "MCP Computer Click".
fn mcp_label(name: &str) -> Option<String> {
    if !name.starts_with("mcp__") {
        return None;
    }
    let call = mcp_call(name, None);
    Some(match call.server {
        Some(server) => format!("MCP {server} {}", call.label),
        None => format!("MCP {}", call.label),
    })
}

/// A collapsed run: "Reading 4 files", then "Read 4 files".
pub fn group_label(name: &str, count: usize, pending: bool) -> String {
    let noun = plural(verbs(name).map_or("call", |v| v[2]), count);
    format!("{} {count} {noun}", group_verb(name, pending))
}

/// A call whose arguments have not arrived: "Writing a file".
pub fn streaming_label(name: &str) -> String {
    let verb = group_verb(name, true);
    match verbs(name) {
        Some([_, _, noun]) => {
            let vowel = noun.starts_with(['a', 'e', 'i', 'o', 'u']);
            format!("{verb} {} {noun}", if vowel { "an" } else { "a" })
        }
        None => verb,
    }
}

/// An MCP call split into the server and method a reader would name it by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpCall {
    pub server: Option<String>,
    pub label: String,
    /// The exact id, for the tooltip.
    pub detail: String,
}

/// Splits a call however its harness spells it: Claude's `mcp__server__tool`,
/// Codex's `server · namespace.tool` title, or a bare `server__tool`.
pub fn mcp_call(name: &str, title: Option<&str>) -> McpCall {
    let split = if let Some(rest) = name.strip_prefix("mcp__") {
        rest.split_once("__")
    } else if let Some(halves) = title.and_then(|t| t.split_once(" · ")) {
        Some(halves)
    } else {
        qualified(name)
    };
    let (server, tool) = match split {
        Some((server, tool)) => (filled(Some(server)), tool),
        None => (None, name),
    };
    let method = tool.rsplit('.').next().unwrap_or(tool);
    McpCall {
        server: server.map(humanize),
        label: humanize(method),
        detail: match server {
            Some(server) => format!("{server} · {tool}"),
            None => tool.into(),
        },
    }
}

/// `<server>__<method>` with nothing around it. Strict, or a path holding a
/// double underscore would split into a server that does not exist.
fn qualified(raw: &str) -> Option<(&str, &str)> {
    static SHAPE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([A-Za-z0-9][0-9A-Za-z_.-]*)__([0-9A-Za-z_.-]+)$").unwrap());
    let found = SHAPE.captures(raw.trim())?;
    Some((found.get(1)?.as_str(), found.get(2)?.as_str()))
}

/// The same split, readable: a row's two coloured halves.
pub fn named_parts(raw: &str) -> Option<(String, String)> {
    qualified(raw).map(|(server, method)| (humanize(server), humanize(method)))
}

/// `list_document_sessions` as `List Document Sessions`.
pub fn humanize(id: &str) -> String {
    static GAPS: LazyLock<Regex> = LazyLock::new(|| Regex::new("[_-]+").unwrap());
    let spaced = GAPS.replace_all(id, " ");
    let words = spaced.trim();
    if words.is_empty() {
        return id.into();
    }
    let mut inside = false;
    words
        .chars()
        .map(|c| {
            let word = c.is_ascii_alphanumeric() || c == '_';
            let first = word && !inside;
            inside = word;
            if first { c.to_ascii_uppercase() } else { c }
        })
        .collect()
}

/// The file a row acted on, exactly as the harness gave it. Only for tools whose
/// subject is a file, and only an absolute path: a row knows no cwd.
pub fn file_target(kind: ToolType, input: &Value) -> Option<&str> {
    if !matches!(kind, ToolType::FileEdit | ToolType::FileRead) {
        return None;
    }
    path_field(input).filter(|p| p.starts_with('/'))
}

/// A path's last two segments.
pub fn shorten_path(path: &str) -> String {
    let parts: Vec<_> = path.split('/').filter(|p| !p.is_empty()).collect();
    match parts.len() {
        0..=2 => path.into(),
        n => parts[n - 2..].join("/"),
    }
}

/// A call's input for the expanded view, without the fields its header shows.
pub fn format_input(input: &Value, omit: &[&str]) -> Option<String> {
    let pretty = |v: &Value| serde_json::to_string_pretty(v).ok();
    let Value::Object(map) = input else {
        return if input.is_null() { None } else { pretty(input) };
    };
    let rest: Map<String, Value> = map
        .iter()
        .filter(|(k, _)| !omit.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if rest.is_empty() {
        None
    } else {
        pretty(&Value::Object(rest))
    }
}

/// The identifying argument of a call whose type isn't to hand: what a
/// permission card sees.
pub fn argument(input: &Value) -> Option<String> {
    if let Some(pattern) = filled(field(input, "pattern")) {
        return Some(pattern.into());
    }
    if let Some(path) = filled(path_field(input)) {
        return Some(shorten_path(path));
    }
    ["command", "query", "url", "skill"]
        .iter()
        .find_map(|k| field(input, k))
        .map(str::to_string)
}

/// The plan in a call that asks to have one approved.
pub fn plan_asked<'a>(tool: &str, input: &'a Value) -> Option<&'a str> {
    if !matches!(tool, "exit_plan_mode" | "ExitPlanMode") {
        return None;
    }
    input.get("plan")?.as_str().filter(|plan| !plan.trim().is_empty())
}

/// Whether a failed call's error is the agent probing (a guessed path, a missing
/// binary, a refusal), which the row reports without the red.
pub fn routine_error(text: Option<&str>) -> bool {
    static ROUTINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i:is isolated in the worktree|too complex to verify that it stays inside the worktree",
            r"|no such file or directory|no matches found:|command not found:)|(?m:^Blocked:)",
        ))
        .unwrap()
    });
    text.is_some_and(|t| ROUTINE.is_match(t))
}
