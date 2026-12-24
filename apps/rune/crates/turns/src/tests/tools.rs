//! `lib/tools.test.ts`.

use dray_core::events::ToolType::{self, FileRead, Other, Search, SubagentSpawn};
use serde_json::{Value, json};

use crate::tools::*;

fn sum(name: &str, kind: ToolType, input: Value) -> Option<String> {
    summary(name, kind, &input)
}

fn named(kind: ToolType, input: Value, pending: bool) -> String {
    label(&verb_name("subagent", kind, &input), pending)
}

#[test]
fn run_settings_read_a_codex_spawn_and_an_fx_request_alike() {
    let read = |v: Value| run_settings(&v);
    assert_eq!(
        read(json!({"description": "Say words", "model": "gpt-6-luna", "effort": "low"})),
        "gpt 6 luna low"
    );
    assert_eq!(
        read(json!({"request": {"task": "x", "model": "gpt-5.6-luna", "effort": "high"}})),
        "gpt 5.6 luna high"
    );
    assert_eq!(
        read(json!({"description": "Say words", "model": null, "effort": null})),
        ""
    );
}

#[test]
fn a_skill_call_names_the_skill() {
    assert_eq!(
        sum("Skill", Other, json!({"skill": "caveman-commit"})).as_deref(),
        Some("caveman-commit")
    );
    let input = json!({"args": "screenshot localhost:1420", "skill": "agent-browser"});
    assert_eq!(sum("Skill", Other, input).as_deref(), Some("agent-browser"));
}

#[test]
fn a_skill_reads_as_a_read_and_a_count_drops_the_noun() {
    assert_eq!(label("Skill", true), "Reading Skill");
    assert_eq!(label("Skill", false), "Read Skill");
    assert_eq!(group_label("Skill", 2, false), "Read 2 skills");
    assert_eq!(streaming_label("Skill"), "Reading a skill");
}

#[test]
fn a_todo_call_has_a_verb_where_it_is_counted_or_streaming() {
    assert_eq!(label("TodoWrite", false), "Todo");
    assert_eq!(streaming_label("TodoWrite"), "Updating a todo list");
    assert_eq!(group_label("todo_write", 2, false), "Updated 2 todo lists");
}

#[test]
fn a_skill_brief_is_taken_only_where_one_was_written() {
    let brief = |v: Value| skill_brief(&v);
    let asked = brief(json!({"args": "screenshot localhost:1420", "skill": "agent-browser"}));
    assert_eq!(asked.as_deref(), Some("screenshot localhost:1420"));
    assert_eq!(brief(json!({"skill": "caveman-commit"})), None);
    assert_eq!(brief(json!({"args": "   ", "skill": "caveman-commit"})), None);
}

#[test]
fn routine_errors_pass_and_real_failures_do_not() {
    for text in [
        "This session is isolated in the worktree /Users/y/p/.claude/worktrees/ivory-gold-fjord, but this command is too complex to verify that it stays inside the worktree.",
        "Exit code 1\n(eval):cd:1: no such file or directory: apps/desktop",
        "Exit code 1\nsed: src/components/ChatInput.tsx: No such file or directory",
        "Exit code 2\nugrep: warning: src/App.tsx: No such file or directory",
        "Exit code 1\n(eval):1: no matches found: *.tgz",
        "Exit code 127\n(eval):1: command not found: claude",
        "Blocked: sleep 60 followed by: gh pr view 7",
    ] {
        assert!(routine_error(Some(text)), "{text}");
    }
    for text in [
        "Exit code 1\ntar: Option --one-top-level=dlg is not supported",
        "Exit code 1\nTraceback (most recent call last):\n  File \"<string>\", line 1",
        "Exit code 1\n(eval):1: === not found",
        "",
    ] {
        assert!(!routine_error(Some(text)), "{text}");
    }
    assert!(!routine_error(None));
}

#[test]
fn mcp_labels_never_show_the_wire_id() {
    assert_eq!(
        group_label("mcp__computer__click", 2, false),
        "MCP Computer Click 2 calls"
    );
    assert_eq!(
        streaming_label("mcp__computer__get_window_state"),
        "MCP Computer Get Window State"
    );
    assert_eq!(
        label("mcp__linear-server__save_issue", true),
        "MCP Linear Server Save Issue"
    );
    assert_eq!(group_label("ToolSearch", 4, false), "ToolSearch 4 calls");
}

#[test]
fn an_mcp_call_splits_however_its_harness_spells_it() {
    let split = |name, title| {
        let call = mcp_call(name, title);
        (call.server.unwrap_or_default(), call.label, call.detail)
    };
    let of = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
    assert_eq!(
        split("mcp__linear-server__save_issue", None),
        of("Linear Server", "Save Issue", "linear-server · save_issue")
    );
    assert_eq!(
        split(
            "list_document_sessions",
            Some("codex_apps · codex_document_control.list_document_sessions")
        ),
        of(
            "Codex Apps",
            "List Document Sessions",
            "codex_apps · codex_document_control.list_document_sessions"
        )
    );
    assert_eq!(split("mcp__srv__a__b", None).2, "srv · a__b");
    assert_eq!(split("query", None), of("", "Query", "query"));
    assert_eq!(
        split("supermemory-ai__search_memory", None),
        of("Supermemory Ai", "Search Memory", "supermemory-ai · search_memory")
    );
}

#[test]
fn fx_names_a_skill_by_the_tail_of_its_location() {
    let input = json!({"location": "skill:68130a4a3e6c5614:0/find-skills"});
    assert_eq!(sum("skill", Other, input).as_deref(), Some("find-skills"));
    assert_eq!(sum("skill", Other, json!({})), None);
}

#[test]
fn fx_nests_a_calls_subject_under_request() {
    let input = json!({"request": {"action": "run", "task": "Run only `pwd`"}});
    assert_eq!(sum("subagent", SubagentSpawn, input).as_deref(), Some("Run only `pwd`"));
    let input = json!({"request": {"handle": "fx-command-replay-abc.bin", "query": "37"}});
    assert_eq!(sum("read_tool_result", Other, input).as_deref(), Some("37"));
    assert_eq!(
        sum("subagent", SubagentSpawn, json!({"request": {"action": "run"}})),
        None
    );
}

#[test]
fn a_search_is_named_by_its_pattern_not_its_directory() {
    let input = json!({"pattern": "needle", "path": ".", "include": "*.md"});
    assert_eq!(sum("grep_files", Search, input).as_deref(), Some("needle"));
    assert_eq!(
        sum("glob_files", FileRead, json!({"pattern": "*.txt", "path": "src"})).as_deref(),
        Some("*.txt")
    );
    assert_eq!(
        sum("read_file", FileRead, json!({"path": "src/app.ts"})).as_deref(),
        Some("src/app.ts")
    );
}

#[test]
fn wire_names_are_conjugated() {
    assert_eq!(label("grep_files", true), "Searching");
    assert_eq!(label("web_fetch", false), "Fetched");
    assert_eq!(label("subagent", false), "Delegated");
    assert_eq!(label("read_tool_result", false), "Read output");
    assert_eq!(group_label("skill", 2, false), "Read 2 skills");
    assert_eq!(group_label("capability_search", 3, false), "Searched 3 capabilities");
}

#[test]
fn a_toolbox_call_is_named_by_what_it_did() {
    let search = json!({"search": "echo"});
    assert_eq!(label(&verb_name("toolbox", Other, &search), false), "Searched tools");
    assert_eq!(summary("toolbox", Other, &search).as_deref(), Some("echo"));
    let skill = json!({"open": "caveman-help", "kind": "skill"});
    assert_eq!(label(&verb_name("toolbox", Other, &skill), false), "Read Skill");
    assert_eq!(summary("toolbox", Other, &skill).as_deref(), Some("caveman-help"));
    assert_eq!(
        label(&verb_name("toolbox", Other, &json!({"open": "mcp_echo_echo"})), true),
        "Opening"
    );
    assert_eq!(group_label("toolbox", 2, false), "Used toolbox 2 calls");
}

fn brief(task: &str, model: Option<&str>, effort: Option<&str>, agent: Option<&str>) -> Option<Brief> {
    let own = |s: Option<&str>| s.map(str::to_string);
    Some(Brief {
        task: task.into(),
        model: own(model),
        effort: own(effort),
        agent: own(agent),
    })
}

#[test]
fn a_brief_is_read_out_of_either_fx_shape() {
    let read = |v: Value| subagent_brief(&v);
    let request = json!({"request": {"action": "run", "effort": "high", "model": "gpt-5.6-luna", "task": "Say hi"}});
    assert_eq!(read(request), brief("Say hi", Some("gpt-5.6-luna"), Some("high"), None));
    assert_eq!(
        read(json!({"request": {"action": "run", "task": "Run `pwd`"}})),
        brief("Run `pwd`", None, None, None)
    );
    let named = json!({"action": "message", "agent": "worker", "message": "List the files", "report": "final"});
    assert_eq!(read(named), brief("List the files", None, None, Some("worker")));
}

#[test]
fn a_call_that_names_no_task_has_no_brief() {
    for input in [
        json!({"action": "wait"}),
        json!({"prompt": "Review the diff"}),
        json!({"request": {"action": "run", "task": "   "}}),
        json!({"request": "run"}),
        json!(null),
    ] {
        assert_eq!(subagent_brief(&input), None, "{input}");
    }
}

#[test]
fn fx_subagent_actions_are_named_for_what_they_do() {
    assert_eq!(
        named(Other, json!({"action": "wait", "agent": "files"}), false),
        "Waited for subagents"
    );
    assert_eq!(
        verb_name("subagent", SubagentSpawn, &json!({"action": "message"})),
        "subagent"
    );
    let message = json!({"action": "message", "agent": "w", "message": "List"});
    assert_eq!(sum("subagent", SubagentSpawn, message).as_deref(), Some("List"));
    let stop = json!({"action": "stop", "agent": "sleeper"});
    assert_eq!(sum("subagent", Other, stop.clone()).as_deref(), Some("sleeper"));
    assert_eq!(named(Other, stop, false), "Stopped");
    assert_eq!(
        named(Other, json!({"action": "status", "agent": "s"}), false),
        "Checked"
    );
    assert_eq!(
        named(Other, json!({"action": "message", "agent": "s", "message": "m"}), true),
        "Messaging"
    );
    assert_eq!(sum("subagent", Other, json!({"action": "wait", "agent": "s"})), None);
}
