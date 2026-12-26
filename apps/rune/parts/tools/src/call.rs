//! What one tool call's row says and what it opens onto (`ToolCall.tsx`), worked
//! out with nothing drawn.

use std::borrow::Cow;

use ui_base::Value;
use ui_base::dray_core::events::{AgentEventPayload as P, FileEdit, ImageRef, ToolResult, ToolType};
use ui_base::turns::todos::{Todo, is_todo_call, todo_list};
use ui_base::turns::{Event, thin::is_cut, tools};
use ui_code::{Counts, ReadRange, Sides, count_unified_changes, edit_sides, read_range};

/// In the header already. `timeout` and `backend` are dials on the call and say
/// nothing of what it does; `location` and `request` are fx's.
const SUMMARY_FIELDS: [&str; 12] = [
    "file_path",
    "path",
    "notebook_path",
    "command",
    "pattern",
    "query",
    "url",
    "description",
    "timeout",
    "backend",
    "location",
    "request",
];
/// Both sides are in the diff.
const EDIT_FIELDS: [&str; 8] = [
    "old_string",
    "new_string",
    "oldText",
    "newText",
    "content",
    "new_source",
    "edits",
    "replace_all",
];
const READ_FIELDS: [&str; 2] = ["offset", "limit"];
const SKILL_FIELDS: [&str; 2] = ["skill", "args"];
const TODO_FIELDS: [&str; 7] = ["todos", "merge", "op", "list", "task", "phase", "items"];

/// How much of a result is shown.
const PREVIEW: usize = 4000;

/// A call, its result and its edits.
#[derive(Clone, Copy)]
pub struct Call<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub kind: ToolType,
    pub input: &'a Value,
    pub raw: Option<&'a str>,
    pub title: Option<&'a str>,
    /// `None` while it runs.
    pub result: Option<&'a ToolResult>,
    pub edits: &'a [FileEdit],
}

impl<'a> Call<'a> {
    /// `None` for any event but the start of a call.
    pub fn new(event: &'a Event, result: Option<&'a ToolResult>, edits: &'a [FileEdit]) -> Option<Call<'a>> {
        let P::ToolCallStarted {
            call_id,
            name,
            tool_type,
            input,
            raw_input,
            title,
        } = &event.payload
        else {
            return None;
        };
        Some(Call {
            id: call_id,
            name,
            kind: *tool_type,
            input,
            raw: raw_input.as_deref(),
            title: title.as_deref(),
            result,
            edits,
        })
    }

    /// Whether the server left a body out, so nothing here may be counted.
    pub fn cut(&self) -> bool {
        is_cut(self.input) || self.result.and_then(|r| r.structured.as_ref()).is_some_and(is_cut)
    }

    /// Whether the call has to be read whole: opened, or an edit, whose shut row
    /// says how much it changed.
    pub fn wants_whole(&self, open: bool) -> bool {
        self.cut() && (open || (self.kind == ToolType::FileEdit && is_cut(self.input)))
    }

    fn failed(&self) -> bool {
        self.result.is_some_and(|r| r.is_error)
    }

    fn output(&self) -> &'a str {
        self.result.map_or("", |r| r.text.trim())
    }

    /// What an edit's diff compares. Not for one still being written, whose
    /// arguments don't parse yet.
    pub fn sides(&self) -> Option<Sides> {
        if self.kind != ToolType::FileEdit || self.raw.is_some() || self.cut() {
            return None;
        }
        edit_sides(self.input)
    }

    fn reads(&self) -> bool {
        self.kind == ToolType::FileRead && self.raw.is_none() && !self.failed()
    }

    /// The part of a file a read asked for.
    pub fn range(&self) -> Option<ReadRange> {
        self.reads().then(|| read_range(self.input, self.output())).flatten()
    }

    /// The task and settings of a run it hands on, which only fx nests.
    fn brief(&self) -> Option<tools::Brief> {
        (self.kind == ToolType::SubagentSpawn && self.raw.is_none())
            .then(|| tools::subagent_brief(self.input))
            .flatten()
    }
}

/// How the summary is drawn.
#[derive(Debug, PartialEq)]
pub enum Face<'a> {
    Plain,
    /// A file, by name, which opens.
    File(&'a str),
    /// A server, dim, and its method.
    Named(String, String),
    /// A run's whole brief, in one flow with the label.
    Brief,
}

/// One block under an open row, top to bottom.
#[derive(Debug)]
pub enum Body<'a> {
    Diff(Sides),
    Edits(&'a [FileEdit]),
    Code(ReadRange),
    /// A sentence somebody wrote, so no box.
    Prose(String),
    Command(String),
    Fields(String),
    Output(String),
    /// Read at the row's own size: it is the reason to look at the row.
    Error(String),
    /// The harness's sentence on what the reader answered.
    Answer(String),
}

/// Everything a row says.
#[derive(Debug)]
pub struct Row<'a> {
    /// `None` inside a group, whose header says it.
    pub label: Option<String>,
    /// The model and effort of a run handed on.
    pub settings: String,
    pub summary: Option<Cow<'a, str>>,
    pub face: Face<'a>,
    pub help: Option<String>,
    pub changes: Option<Counts>,
    pub pending: bool,
    /// Failed, in a way worth the red.
    pub alarming: bool,
    /// Waits on a whole agent, and not on a call.
    pub orb: bool,
    pub exit: Option<i32>,
    pub images: &'a [ImageRef],
    pub todos: Option<Vec<Todo>>,
    pub body: Vec<Body<'a>>,
    pub opens: bool,
}

/// `s` to `max` UTF-16 units, as JavaScript counts them.
fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max || s.encode_utf16().count() <= max {
        return s.into();
    }
    let mut units = 0;
    let kept = s.chars().take_while(|c| {
        units += c.len_utf16();
        units <= max
    });
    format!("{}…", kept.collect::<String>())
}

/// A path's last part.
pub fn basename(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

/// `count` is how an edit is measured, so a caller can keep the answer. `bare`
/// drops the label, for a row in a group.
pub fn read<'a>(call: &Call<'a>, bare: bool, count: impl Fn(&Sides) -> Counts) -> Row<'a> {
    let Call {
        name,
        kind,
        input,
        raw,
        title,
        result,
        edits,
        ..
    } = *call;
    let (failed, output) = (call.failed(), call.output());
    let mcp = (kind == ToolType::Mcp).then(|| tools::mcp_call(name, title));
    let own = || tools::summary(name, kind, input).map(Cow::Owned);
    let titled = title.map(Cow::Borrowed);
    let summary = match &mcp {
        Some(mcp) => Some(Cow::Owned(mcp.label.clone())),
        // An older log titles one with the command that read it.
        None if name == "Skill" => own().or(titled),
        None => titled.or_else(own),
    };
    let summary = summary.filter(|s| !s.is_empty());

    let pending = result.is_none();
    let alarming = failed && !tools::routine_error(result.map(|r| r.text.as_str()));
    let label = (!bare || summary.is_none()).then(|| match &mcp {
        Some(_) => "MCP".into(),
        None => tools::label(&tools::verb_name(name, kind, input), pending),
    });

    let sides = call.sides();
    let changes = match &sides {
        Some(sides) => Some(count(sides)),
        None => (!edits.is_empty()).then(|| count_unified_changes(edits.iter().map(|e| e.unified_diff.as_deref()))),
    };
    let target = raw.is_none().then(|| tools::file_target(kind, input)).flatten();
    let range = call.range();
    // A whole file read is the agent loading it, so there is nothing to open.
    let inert = call.reads() && range.is_none();
    let asked = name == "AskUserQuestion" && raw.is_none();
    let skill = (name == "Skill" && raw.is_none())
        .then(|| tools::skill_brief(input))
        .flatten();
    let brief = call.brief();
    let todo = is_todo_call(name);
    let structured = result.and_then(|r| r.structured.as_ref());
    let todos = raw.is_none().then(|| todo_list(name, input, structured)).flatten();

    let face = match (&mcp, target, &summary) {
        _ if brief.is_some() => Face::Brief,
        (_, Some(path), _) => Face::File(path),
        (Some(mcp), ..) => match &mcp.server {
            Some(server) => Face::Named(server.clone(), mcp.label.clone()),
            None => named(&mcp.label),
        },
        (None, None, Some(s)) => named(s),
        _ => Face::Plain,
    };

    let more: &[&str] = if sides.is_some() {
        &EDIT_FIELDS
    } else if range.is_some() {
        &READ_FIELDS
    } else if name == "Skill" {
        &SKILL_FIELDS
    } else if todo {
        &TODO_FIELDS
    } else {
        &[]
    };
    let omit = [SUMMARY_FIELDS.as_slice(), more].concat();
    let fields = match raw {
        _ if inert || asked => None,
        Some(raw) => Some(raw.to_string()),
        None => tools::format_input(input, &omit),
    };
    // What a good result only says again: the diff, the code, the header, the list.
    // A page fetched or a run's report is the agent's to read, not the reader's.
    let echoes = sides.is_some()
        || range.is_some()
        || inert
        || brief.is_some()
        || todo
        || matches!(name, "Skill" | "web_fetch" | "exit_plan_mode" | "enter_plan_mode");
    let shown = if echoes && !failed {
        String::new()
    } else {
        truncate(output, PREVIEW)
    };

    let mut body = Vec::new();
    body.extend(sides.map(Body::Diff));
    body.extend((!edits.is_empty()).then_some(Body::Edits(edits)));
    body.extend(range.map(Body::Code));
    body.extend(skill.map(Body::Prose));
    // The header may cut it, and it has to be readable somewhere.
    let command = summary.as_deref().filter(|_| kind == ToolType::Shell);
    body.extend(command.map(|c| Body::Command(c.into())));
    body.extend(fields.filter(|f| !f.is_empty()).map(Body::Fields));
    body.extend((!shown.is_empty()).then_some(match () {
        () if failed => Body::Error(shown),
        () if asked => Body::Answer(shown),
        () => Body::Output(shown),
    }));

    Row {
        settings: if brief.is_some() {
            tools::run_settings(input)
        } else {
            String::new()
        },
        help: mcp.map(|m| m.detail).or_else(|| target.map(Into::into)),
        changes: changes.filter(|c| c.added + c.removed > 0),
        orb: pending && kind == ToolType::SubagentSpawn,
        exit: result.and_then(|r| r.exit_code).filter(|code| *code != 0),
        images: result.map_or(&[], |r| &r.images),
        // Opening a run's row unfolds its brief in place, with nothing under it.
        opens: !body.is_empty() || brief.is_some(),
        label,
        summary,
        face,
        pending,
        alarming,
        todos,
        body,
    }
}

fn named(summary: &str) -> Face<'static> {
    match tools::named_parts(summary) {
        Some((server, method)) => Face::Named(server, method),
        None => Face::Plain,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use ui_base::store::fixture::event_json;
    use ui_code::count_changes;

    use super::*;

    fn started(name: &str, kind: &str, input: Value, more: Value) -> Event {
        let mut p = json!({ "type": "tool_call_started", "callId": "c", "name": name, "toolType": kind,
            "input": input, "rawInput": null, "title": null });
        p.as_object_mut()
            .unwrap()
            .extend(more.as_object().cloned().unwrap_or_default());
        Arc::new(serde_json::from_value(event_json("s", "e", 0, p)).expect("a call"))
    }

    fn result(text: &str, is_error: bool) -> ToolResult {
        serde_json::from_value(json!({ "text": text, "isError": is_error, "structured": null,
            "exitCode": null, "durationMs": 1 }))
        .expect("a result")
    }

    /// The row a finished call draws, as its bodies' names.
    fn bodies(name: &str, kind: &str, input: Value, text: &str, is_error: bool) -> Vec<&'static str> {
        let (event, result) = (started(name, kind, input, Value::Null), result(text, is_error));
        let call = Call::new(&event, Some(&result), &[]).unwrap();
        let row = read(&call, false, count_changes);
        assert_eq!(row.opens, !row.body.is_empty() || row.face == Face::Brief);
        row.body.iter().map(kind_of).collect()
    }

    fn kind_of(body: &Body) -> &'static str {
        match body {
            Body::Diff(_) => "diff",
            Body::Edits(_) => "edits",
            Body::Code(_) => "code",
            Body::Prose(_) => "prose",
            Body::Command(_) => "command",
            Body::Fields(_) => "fields",
            Body::Output(_) => "output",
            Body::Error(_) => "error",
            Body::Answer(_) => "answer",
        }
    }

    #[test]
    fn a_shell_row_opens_to_its_command_over_its_output() {
        let input = json!({ "command": "ls", "description": "List", "timeout": 9 });
        assert_eq!(bodies("Bash", "shell", input, "a\nb", false), ["command", "output"]);
    }

    #[test]
    fn a_whole_file_read_opens_only_where_it_failed() {
        let input = json!({ "file_path": "/a/b.ts" });
        assert!(bodies("Read", "file_read", input.clone(), "1\tlet a;", false).is_empty());
        assert_eq!(bodies("Read", "file_read", input, "No such file", true), ["error"]);
    }

    #[test]
    fn a_ranged_read_opens_to_its_code_alone() {
        let input = json!({ "file_path": "/a/b.ts", "offset": 4, "limit": 2 });
        assert_eq!(bodies("Read", "file_read", input, "4\tlet a;", false), ["code"]);
    }

    #[test]
    fn an_edit_opens_to_its_diff_and_says_why_it_failed() {
        let input = json!({ "file_path": "/a/b.ts", "old_string": "a", "new_string": "b", "replace_all": true });
        assert_eq!(bodies("Edit", "file_edit", input.clone(), "Updated.", false), ["diff"]);
        assert_eq!(
            bodies("Edit", "file_edit", input, "String not found", true),
            ["diff", "error"]
        );
    }

    #[test]
    fn what_a_result_only_repeats_is_left_out() {
        for (name, kind, input) in [
            ("web_fetch", "web", json!({ "url": "https://a.b" })),
            ("Skill", "other", json!({ "skill": "dray" })),
            ("exit_plan_mode", "other", json!({})),
            (
                "todo_write",
                "other",
                json!({ "todos": [{ "id": "1", "status": "completed" }], "merge": true }),
            ),
            ("subagent", "subagent_spawn", json!({ "request": { "task": "Look" } })),
        ] {
            assert!(
                bodies(name, kind, input.clone(), "said again", false).is_empty(),
                "{name}"
            );
            assert_eq!(bodies(name, kind, input, "no", true), ["error"], "{name}");
        }
        let fetched = bodies("WebFetch", "web", json!({ "url": "https://a.b" }), "A summary", false);
        assert_eq!(fetched, ["output"]);
    }

    #[test]
    fn a_question_opens_to_the_answer_and_a_skill_to_its_brief() {
        let asked = bodies(
            "AskUserQuestion",
            "other",
            json!({ "questions": [] }),
            "They said yes",
            false,
        );
        assert_eq!(asked, ["answer"]);
        let skill = json!({ "skill": "dray", "args": "Start three" });
        assert_eq!(bodies("Skill", "other", skill, "Launching", false), ["prose"]);
    }

    fn row_of(event: &Event, result: Option<&ToolResult>, bare: bool, look: impl Fn(Row)) {
        look(read(&Call::new(event, result, &[]).unwrap(), bare, count_changes));
    }

    #[test]
    fn red_is_for_a_failure_worth_it() {
        let event = started("Bash", "shell", json!({ "command": "x" }), Value::Null);
        for (text, red) in [
            ("command not found: x", false),
            ("Blocked: no", false),
            ("Exit code 1", true),
        ] {
            let result = result(text, true);
            row_of(&event, Some(&result), false, |row| {
                assert_eq!(row.alarming, red, "{text}")
            });
        }
    }

    #[test]
    fn a_grouped_row_keeps_its_label_only_with_nothing_else_to_say() {
        let named = started("Bash", "shell", json!({ "command": "ls" }), Value::Null);
        row_of(&named, None, true, |row| assert_eq!(row.label, None));
        let bare = started("Bash", "shell", json!({}), Value::Null);
        row_of(&bare, None, true, |row| assert_eq!(row.label.as_deref(), Some("Bash")));
    }

    #[test]
    fn mcp_calls_read_as_a_server_and_a_method() {
        let event = started("mcp__linear__list_issues", "mcp", json!({}), Value::Null);
        row_of(&event, None, false, |row| {
            assert_eq!(row.label.as_deref(), Some("MCP"));
            assert_eq!(row.face, Face::Named("Linear".into(), "List Issues".into()));
            assert_eq!(row.help.as_deref(), Some("linear · list_issues"));
        });
        let wrapped = started(
            "use_tool",
            "other",
            json!({ "tool_name": "linear__get_issue" }),
            Value::Null,
        );
        row_of(&wrapped, None, false, |row| {
            assert_eq!(row.face, Face::Named("Linear".into(), "Get Issue".into()));
        });
    }

    #[test]
    fn a_run_handed_on_says_its_task_and_settings_on_the_row() {
        let input = json!({ "request": { "task": "Look around", "model": "gpt-5.6-luna", "effort": "high" } });
        let event = started("subagent", "subagent_spawn", input, Value::Null);
        row_of(&event, None, false, |row| {
            assert_eq!(row.settings, "gpt 5.6 luna high");
            assert_eq!(row.summary.as_deref(), Some("Look around"));
            assert!(row.orb && row.opens && row.body.is_empty());
        });
    }

    #[test]
    fn a_cut_call_counts_nothing_and_is_read_when_needed() {
        let input = json!({ "_cut": true, "file_path": "/a/b.ts", "old_string": "a", "new_string": "b" });
        let edit = started("Edit", "file_edit", input, Value::Null);
        row_of(&edit, None, false, |row| assert_eq!(row.changes, None));
        let edit = Call::new(&edit, None, &[]).unwrap();
        assert!(edit.wants_whole(false), "an edit's shut row shows its size");
        let shell = started("Bash", "shell", json!({ "_cut": true, "command": "ls" }), Value::Null);
        let shell = Call::new(&shell, None, &[]).unwrap();
        assert!(!shell.wants_whole(false) && shell.wants_whole(true));
    }

    #[test]
    fn a_patch_counts_and_opens_onto_the_harness_s_own_diff() {
        let edits: Vec<FileEdit> = serde_json::from_value(json!([
            { "path": "/a/b.ts", "change": "update", "unifiedDiff": "@@ -1 +1,2 @@\n a\n+b\n-c\n" }]))
        .unwrap();
        let event = started("apply_patch", "file_edit", json!({}), json!({ "title": "b.ts" }));
        let result = result("Done", false);
        let row = read(&Call::new(&event, Some(&result), &edits).unwrap(), false, count_changes);
        assert_eq!(row.changes, Some(Counts { added: 1, removed: 1 }));
        assert_eq!(kind_of(&row.body[0]), "edits");
    }

    #[test]
    fn a_long_result_is_cut_and_never_through_a_character() {
        assert_eq!(truncate("abcdef", 3), "abc…");
        assert_eq!(truncate("ab🙂cd", 3), "ab…");
        let input = json!({ "command": "ls" });
        let (event, result) = (
            started("Bash", "shell", input, Value::Null),
            result(&"x".repeat(5000), false),
        );
        row_of(&event, Some(&result), false, |row| {
            let Body::Output(shown) = &row.body[1] else { panic!() };
            assert_eq!(shown.chars().count(), PREVIEW + 1);
        });
    }

    #[test]
    fn a_name_is_a_paths_last_part() {
        for (path, name) in [("/a/b.ts", "b.ts"), ("/a/b/", "b"), ("b", "b"), ("/", "/")] {
            assert_eq!(basename(path), name);
        }
    }
}
