//! How a tool call reads on the transcript's live line: the desktop's
//! `tools.ts` as the iOS app and the Mac island restate it (`Tools.swift`).
//! Keep them in step: one act should read the same on every screen.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

fn field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key)?.as_str().filter(|s| !s.is_empty())
}

fn first<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| field(input, k))
}

/// The last two segments: enough to recognise a file beside the verb.
fn shorten_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() <= 2 { path.into() } else { parts[parts.len() - 2..].join("/") }
}

/// The interesting argument, drawn beside the verb.
pub fn summary(name: &str, tool_type: &str, input: &Value) -> Option<String> {
    match name {
        "Skill" => return field(input, "skill").map(str::to_string),
        "skill" => return field(input, "location")?.split('/').rfind(|p| !p.is_empty()).map(str::to_string),
        "use_tool" => return field(input, "tool_name").map(str::to_string),
        _ => {}
    }
    // A search scopes itself with a directory; its subject is the pattern.
    if let Some(pattern) = field(input, "pattern") {
        return Some(pattern.into());
    }
    if let Some(path) = first(input, &["file_path", "path", "notebook_path", "target_file", "target_directory"]) {
        return Some(shorten_path(path));
    }
    if let Some(request) = input.get("request").filter(|r| r.is_object()) {
        return first(request, &["task", "query"]).map(str::to_string);
    }
    let keys: &[&str] = match tool_type {
        "shell" => &["command"],
        "search" => &["query"],
        "web" => &["url", "query"],
        "subagent_spawn" => &["description", "subagent_type"],
        _ => &["description", "command", "query", "prompt"],
    };
    first(input, keys).map(str::to_string)
}

/// "Reading" live, "Read" once settled. An MCP tool reads "MCP", as a shell reads "Bash".
pub fn label(name: &str, pending: bool) -> &str {
    if name.starts_with("mcp__") {
        return "MCP";
    }
    let (running, done) = match name {
        "Read" | "read" | "read_file" | "NotebookRead" | "view_file" => ("Reading", "Read"),
        "Edit" | "edit" | "edit_file" | "apply_patch" | "search_replace" | "NotebookEdit" | "patch" | "replace_file_content"
        | "multi_replace_file_content" | "sed_file" => ("Editing", "Edited"),
        "Write" | "write" | "write_file" | "write_to_file" => ("Writing", "Wrote"),
        "Bash" | "shell" | "bash" | "run_terminal_command" | "run_command" => ("Bash", "Bash"),
        "powershell" => ("PowerShell", "PowerShell"),
        "BashOutput" | "get_command_or_subagent_output" | "read_tool_result" | "command_status" => ("Reading output", "Read output"),
        "KillShell" => ("Killing shell", "Killed shell"),
        "Grep" | "Glob" | "grep" | "find" | "glob_files" | "grep_files" | "capability_search" | "glob" | "grep_search" | "find_by_name" => {
            ("Searching", "Searched")
        }
        "WebFetch" | "web_fetch" | "webfetch" | "read_url_content" => ("Fetching", "Fetched"),
        "WebSearch" | "web_search" | "search" | "websearch" | "search_web" => ("Searching web", "Searched web"),
        "AskUserQuestion" | "ask_user_question" | "ask_question" => ("Asking", "Asked"),
        "Skill" | "skill" => ("Reading Skill", "Read Skill"),
        "view_image" => ("Viewing", "Viewed"),
        "ls" | "list_dir" | "list" => ("Listing", "Listed"),
        "subagent" | "spawn_subagent" | "task" | "invoke_subagent" => ("Delegating", "Delegated"),
        "todo_write" | "TodoWrite" | "todowrite" => ("Todo", "Todo"),
        "kill_command_or_subagent" => ("Stopping", "Stopped"),
        "monitor" => ("Watching", "Watched"),
        "search_tool" => ("Finding tool", "Found tool"),
        "use_tool" => ("Running", "Ran"),
        "workflow" => ("Running workflow", "Ran workflow"),
        "scheduler_create" => ("Scheduling", "Scheduled"),
        "scheduler_list" => ("Reading schedule", "Read schedule"),
        "scheduler_delete" => ("Unscheduling", "Unscheduled"),
        "enter_plan_mode" => ("Entering plan mode", "Entered plan mode"),
        "exit_plan_mode" => ("Presenting plan", "Presented plan"),
        "browser_subagent" => ("Browsing", "Browsed"),
        other => return other,
    };
    if pending { running } else { done }
}

/// An MCP call's method, readable: `mcp__linear__save_issue` → "Linear · Save Issue".
pub fn mcp_summary(name: &str) -> Option<String> {
    let (server, method) = name.split_once("__")?.1.split_once("__")?;
    let human = |s: &str| {
        s.split(['_', '-'])
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                chars.next().map(|c| c.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect::<String>()).unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some(format!("{} · {}", human(server), human(method)))
}

/// An error the agent recovers from on its own — a guessed path, a missing
/// binary — so the line reports it without the red.
pub fn is_routine_error(text: &str) -> bool {
    static ROUTINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)is isolated in the worktree|too complex to verify that it stays inside the worktree|no such file or directory|no matches found:|command not found:").unwrap()
    });
    text.lines().any(|l| l.starts_with("Blocked:")) || ROUTINE.is_match(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_call_reads_as_it_does_in_dray() {
        assert_eq!(summary("Edit", "file_edit", &json!({ "file_path": "/a/b/src/main.rs" })).as_deref(), Some("src/main.rs"));
        assert_eq!(summary("Read", "file_read", &json!({ "file_path": "/etc/hosts" })).as_deref(), Some("/etc/hosts"));
        assert_eq!(summary("Grep", "search", &json!({ "pattern": "fn a", "path": "/x" })).as_deref(), Some("fn a"));
        assert_eq!(summary("Bash", "shell", &json!({ "command": "ls", "description": "List" })).as_deref(), Some("ls"));
        assert_eq!(summary("Task", "subagent_spawn", &json!({ "subagent_type": "Explore" })).as_deref(), Some("Explore"));
        assert_eq!(summary("TodoWrite", "other", &json!({ "todos": [] })), None);
        assert_eq!((label("Edit", true), label("Edit", false), label("mcp__a__b", true), label("Odd", true)), ("Editing", "Edited", "MCP", "Odd"));
        assert_eq!(mcp_summary("mcp__linear__save_issue").as_deref(), Some("Linear · Save Issue"));
        assert_eq!(mcp_summary("mcp__linear"), None);
    }

    #[test]
    fn an_error_the_agent_shrugs_off_is_not_red() {
        assert!(is_routine_error("cat: x: No such file or directory"));
        assert!(is_routine_error("hook\nBlocked: use rg"));
        assert!(!is_routine_error("error[E0425]: cannot find value"));
    }
}
