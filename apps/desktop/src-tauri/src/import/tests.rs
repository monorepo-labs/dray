use super::*;
use crate::events::{AgentEventPayload as P, ToolType};

const CLAUDE: &str = include_str!("fixtures/claude.jsonl");
const CODEX: &str = include_str!("fixtures/codex.jsonl");
const PI: &str = include_str!("fixtures/pi.jsonl");
const OMP: &str = include_str!("fixtures/omp.jsonl");
const OPENCODE: &str = include_str!("fixtures/opencode.json");
const OPENCODE_SUBAGENT: &str = include_str!("fixtures/opencode_subagent.json");
/// fx 0.0.18 through `fx ask`: tools, a failing command, a cut 16 KiB result,
/// a Stop mid-command, and a turn on a model that does not exist.
const FX: &str = include_str!("fixtures/fx.jsonl");
/// fx 0.0.18 over ACP at effort low, its reasoning in the clear.
const FX_ACP: &str = include_str!("fixtures/fx_acp.jsonl");
// Grok Build 1.0.106 against a stand-in model: the files are grok's own, the
// replies canned. The parent spawned the child as a subagent.
const GROK: &str = include_str!("fixtures/grok.jsonl");
const GROK_SUMMARY: &str = include_str!("fixtures/grok_summary.json");
const GROK_CHILD: &str = include_str!("fixtures/grok_child.jsonl");
const GROK_CHILD_SUMMARY: &str = include_str!("fixtures/grok_child_summary.json");
const GROK_ID: &str = "01a28b02-15b6-76c0-b424-c632e5666fdb";
const GROK_CHILD_ID: &str = "01a28b02-15f7-7a70-82a6-24b9de131a93";

/// grok's store as grok lays it out, the parent and its subagent child.
fn grok_store(s: &Scratch) -> PathBuf {
    let group = "grok/%2Fhome%2Fdev%2Falpha";
    s.write(&format!("{group}/{GROK_CHILD_ID}/updates.jsonl"), GROK_CHILD);
    s.write(&format!("{group}/{GROK_CHILD_ID}/summary.json"), GROK_CHILD_SUMMARY);
    s.write(&format!("{group}/{GROK_ID}/summary.json"), GROK_SUMMARY);
    s.write("grok/session_search.sqlite", "");
    s.write(&format!("{group}/{GROK_ID}/updates.jsonl"), GROK)
}

/// A folder of its own under the temp dir, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("dray-import-{}", uuid::Uuid::now_v7().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dunce::canonicalize(dir).unwrap())
    }

    fn write(&self, rel: &str, body: &str) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn kinds(c: &Converted) -> Vec<&'static str> {
    c.events
        .iter()
        .map(|(_, p)| match p {
            P::UserMessage { .. } => "user",
            P::AssistantText { .. } => "text",
            P::Reasoning { .. } => "reasoning",
            P::ToolCallStarted { .. } => "call",
            P::ToolCallCompleted { .. } => "result",
            P::TurnCompleted { .. } => "done",
            _ => "other",
        })
        .collect()
}

fn calls(c: &Converted) -> Vec<(String, ToolType, Option<String>)> {
    c.events
        .iter()
        .filter_map(|(_, p)| match p {
            P::ToolCallStarted { name, tool_type, title, .. } => Some((name.clone(), *tool_type, title.clone())),
            _ => None,
        })
        .collect()
}

/// Every call answered by a result on its own id, so no row is left pending.
fn assert_answered(c: &Converted) {
    for (_, p) in &c.events {
        if let P::ToolCallStarted { call_id, .. } = p {
            assert!(
                c.events.iter().any(|(_, r)| matches!(r, P::ToolCallCompleted { call_id: id, .. } if id == call_id)),
                "{call_id} has no result"
            );
        }
    }
}

#[test]
fn a_claude_session_reads_as_one_turn_with_its_calls_and_title() {
    let s = Scratch::new();
    let c = claude::convert(&s.write("c.jsonl", CLAUDE)).unwrap();
    assert_eq!(c.first_prompt.as_deref(), Some("Read README.md and then create hello.txt containing the word hello. Reply in one short sentence."));
    assert_eq!(c.title.as_deref(), Some("Read the alpha readme"));
    assert_eq!(kinds(&c), ["user", "call", "result", "call", "result", "text", "done"]);
    assert_eq!(calls(&c).iter().map(|(n, t, _)| (n.as_str(), *t)).collect::<Vec<_>>(), [("Read", ToolType::FileRead), ("Write", ToolType::FileEdit)]);
    assert_answered(&c);
    assert_eq!(model_for(Harness::ClaudeCode, c.model.as_deref()).as_str(), "haiku");
    assert!(c.created.as_deref().is_some_and(|t| t.starts_with("2026-12-18")));
}

#[test]
fn a_codex_rollout_keeps_the_prompt_and_drops_codexs_own_context() {
    let s = Scratch::new();
    let c = codex::convert(&s.write("r.jsonl", CODEX)).unwrap();
    assert_eq!(c.first_prompt.as_deref(), Some("Run ls, then append the line codex-was-here to notes.txt. Reply in one short sentence."));
    assert_eq!(kinds(&c).iter().filter(|k| **k == "user").count(), 1);
    let shells: Vec<_> = calls(&c).into_iter().map(|(n, t, title)| (n, t, title.unwrap_or_default())).collect();
    assert_eq!(shells.len(), 2);
    assert!(shells.iter().all(|(n, t, _)| n == "shell" && *t == ToolType::Shell));
    assert_eq!(shells[0].2, "ls");
    assert_eq!(shells[1].2, "printf '%s\\n' 'codex-was-here' >> notes.txt");
    assert_answered(&c);
    assert_eq!(c.model.as_deref(), Some("gpt-6-luna"));
    assert_eq!(kinds(&c).last(), Some(&"done"));
}

#[test]
fn a_pi_session_follows_its_chain_and_names_its_model_as_pi_takes_it() {
    let s = Scratch::new();
    let c = pi::convert(&s.write("p.jsonl", PI), Harness::Pi).unwrap();
    assert_eq!(c.first_prompt.as_deref(), Some("Read README.md and reply with one short sentence about it."));
    assert_eq!(calls(&c).iter().map(|(n, t, _)| (n.as_str(), *t)).collect::<Vec<_>>(), [("read", ToolType::FileRead)]);
    assert_answered(&c);
    assert_eq!(model_for(Harness::Pi, c.model.as_deref()).as_str(), "vercel-ai-gateway/anthropic/claude-haiku-4.5");
    assert_eq!(kinds(&c).last(), Some(&"done"));
}

#[test]
fn an_omp_session_reads_through_pis_reader() {
    let s = Scratch::new();
    let c = pi::convert(&s.write("o.jsonl", OMP), Harness::Omp).unwrap();
    assert_eq!(c.first_prompt.as_deref(), Some("Read README.md and reply with one short sentence about it."));
    assert_eq!(calls(&c).len(), 1);
    assert_answered(&c);
    assert!(kinds(&c).contains(&"text"));
}

#[test]
fn a_grok_session_reads_through_the_live_mapper() {
    let s = Scratch::new();
    let c = grok::convert(&grok_store(&s)).unwrap();
    assert_eq!(c.first_prompt.as_deref(), Some("SPAWN a helper, and remember the codeword PELICAN-42"));
    // The turn grok opened itself when the subagent finished is no prompt: its
    // work stays in the turn before it.
    let prompts: Vec<_> = c.events.iter().filter_map(|(_, p)| match p { P::UserMessage { text, .. } => Some(text.as_str()), _ => None }).collect();
    assert_eq!(prompts, ["SPAWN a helper, and remember the codeword PELICAN-42", "What was the codeword?"]);
    assert_eq!(
        calls(&c).iter().map(|(n, t, _)| (n.as_str(), *t)).collect::<Vec<_>>(),
        [("spawn_subagent", ToolType::SubagentSpawn), ("run_terminal_command", ToolType::Shell), ("run_terminal_command", ToolType::Shell)]
    );
    assert_answered(&c);
    assert!(c.events.iter().any(|(_, p)| matches!(p, P::ToolCallCompleted { result, .. } if result.exit_code == Some(0) && result.text.contains(".git"))));
    assert_eq!(kinds(&c).iter().filter(|k| **k == "done").count(), 2);
    assert_eq!(kinds(&c).last(), Some(&"done"));
    assert_eq!(kinds(&c).iter().filter(|k| **k == "other").count(), 0, "no previews, markers or subagent runs");
    assert_eq!((c.model.as_deref(), c.effort.as_deref()), (Some("grok-4.6"), Some("low")));
    assert_eq!(c.title.as_deref(), Some("Hello from the stub."));
    assert!(c.created.as_deref().is_some_and(|t| t.starts_with("2026-12-18T21:14")));
}

#[test]
fn a_grok_scan_leaves_out_subagent_children() {
    let s = Scratch::new();
    grok_store(&s);
    let found = grok::scan(&s.0.join("grok"));
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].id.as_str(), found[0].cwd.as_str(), found[0].harness), (GROK_ID, "/home/dev/alpha", Harness::Grok));
}

#[test]
fn a_grok_turn_that_was_refused_closes_failed() {
    let s = Scratch::new();
    let line = |update: serde_json::Value| serde_json::json!({"method": "session/update", "params": {"sessionId": "g1", "update": update}}).to_string();
    let body = [
        line(serde_json::json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "do it"}, "_meta": {"promptIndex": 0}})),
        line(serde_json::json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "no"}})),
        line(serde_json::json!({"sessionUpdate": "turn_completed", "stop_reason": "refusal"})),
    ]
    .join("\n");
    let c = grok::convert(&s.write("g/g1/updates.jsonl", &body)).unwrap();
    assert!(matches!(c.events.last(), Some((_, P::TurnCompleted { status: TurnStatus::Error, .. }))));
    assert!(c.events.iter().any(|(_, p)| matches!(p, P::AssistantText { text, .. } if text == "no")));
}

#[test]
fn a_pi_file_with_a_branch_reads_only_the_branch_last_taken() {
    let s = Scratch::new();
    let body = [
        r#"{"type":"session","version":3,"id":"s1","cwd":"/x"}"#,
        r#"{"type":"message","id":"a","parentId":null,"message":{"role":"user","content":"first"}}"#,
        r#"{"type":"message","id":"b","parentId":"a","message":{"role":"assistant","content":[{"type":"text","text":"abandoned"}]}}"#,
        r#"{"type":"message","id":"c","parentId":"a","message":{"role":"assistant","content":[{"type":"text","text":"kept"}]}}"#,
    ]
    .join("\n");
    let c = pi::convert(&s.write("b.jsonl", &body), Harness::Pi).unwrap();
    let texts: Vec<_> = c.events.iter().filter_map(|(_, p)| match p { P::AssistantText { text, .. } => Some(text.as_str()), _ => None }).collect();
    assert_eq!(texts, ["kept"]);
}

#[test]
fn scans_find_each_agents_files_where_it_keeps_them() {
    let s = Scratch::new();
    s.write("claude/-home-user-import-test-alpha/a86fe64b-53bb-4eaa-96b0-4e107cc77045.jsonl", CLAUDE);
    s.write("claude/-home-user-import-test-alpha/agent-1234.jsonl", CLAUDE);
    s.write("codex/2026/12/18/rollout-2026-12-18T12-11-06-01a28910-1cba-7ba1-93b4-080d66939881.jsonl", CODEX);
    s.write("pi/--home-user-import-test-alpha--/2026_01a288fc.jsonl", PI);

    let claude = claude::scan(&s.0.join("claude"));
    assert_eq!(claude.len(), 1, "agent- sidechains are not sessions");
    assert_eq!(claude[0].id, "a86fe64b-53bb-4eaa-96b0-4e107cc77045");
    assert_eq!(claude[0].cwd, "/home/user/import-test/alpha");

    let codex = codex::scan(&s.0.join("codex"));
    assert_eq!(codex.len(), 1);
    assert_eq!(codex[0].id, "01a28910-1cba-7ba1-93b4-080d66939881");
    assert_eq!(codex[0].cwd, "/home/user/import-test/beta");

    let pi = pi::scan(&s.0.join("pi"), Harness::Pi);
    assert_eq!((pi[0].id.as_str(), pi[0].harness), ("01a288fc-7637-7019-9775-b7a4648ad44e", Harness::Pi));
}

#[test]
fn a_session_with_no_prompt_of_the_readers_is_not_offered() {
    let s = Scratch::new();
    s.write(
        "claude/-x/0b6b2c1e-1111-4222-8333-944455556666.jsonl",
        r#"{"type":"user","cwd":"/x","sessionId":"0b6b2c1e-1111-4222-8333-944455556666","message":{"role":"user","content":"<local-command-stdout>ok</local-command-stdout>"}}"#,
    );
    assert!(claude::scan(&s.0.join("claude")).is_empty());
}

#[test]
fn claude_command_echoes_read_as_the_command_typed() {
    let line = |text: &str| serde_json::json!({"type": "user", "message": {"role": "user", "content": text}});
    assert_eq!(
        claude::prompt_of(&line("<command-name>/review</command-name>\n<command-message>review</command-message>\n<command-args>42</command-args>")).as_deref(),
        Some("/review 42")
    );
    assert_eq!(claude::prompt_of(&line("[Request interrupted by user]")), None);
    assert_eq!(claude::prompt_of(&line("<local-command-stdout></local-command-stdout>")), None);
    assert_eq!(claude::prompt_of(&line("fix the bug")).as_deref(), Some("fix the bug"));
}

#[test]
fn only_the_newest_twenty_per_agent_per_project_are_kept() {
    let s = Scratch::new();
    let project = s.0.to_string_lossy().into_owned();
    let found = |harness, n: u64| Found {
        harness,
        id: format!("{harness:?}-{n}"),
        path: PathBuf::new(),
        cwd: project.clone(),
        modified: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 - n),
    };
    let mut all: Vec<Found> = (0..25).map(|n| found(Harness::ClaudeCode, n)).collect();
    all.extend((0..3).map(|n| found(Harness::Codex, n)));
    all.push(Found { cwd: "/no/such/folder/anywhere".into(), ..found(Harness::Pi, 0) });

    let groups = group(all);
    assert_eq!(groups.len(), 1, "a folder gone from disk is no project");
    let sessions = &groups[&project];
    assert_eq!(sessions.iter().filter(|f| f.harness == Harness::ClaudeCode).count(), 20);
    assert_eq!(sessions.iter().filter(|f| f.harness == Harness::Codex).count(), 3);
    assert!(sessions.iter().all(|f| f.id != "ClaudeCode-24"), "the oldest are left");
}

#[test]
fn a_claude_worktree_session_lands_under_its_repo() {
    let s = Scratch::new();
    let tree = s.0.join(".claude").join("worktrees").join("calm-owl");
    std::fs::create_dir_all(&tree).unwrap();
    assert_eq!(place(&tree.to_string_lossy()).unwrap(), s.0.to_string_lossy());
}

#[test]
fn model_ids_dray_cannot_spell_fall_back_to_the_default() {
    assert_eq!(model_for(Harness::ClaudeCode, Some("claude-sonnet-5-5")).as_str(), "sonnet");
    assert_eq!(model_for(Harness::ClaudeCode, Some("<synthetic>")).as_str(), "opus");
    assert_eq!(model_for(Harness::Codex, Some("openai/gpt-5-nano")), crate::models::default_model_for(Harness::Codex).unwrap());
    assert_eq!(model_for(Harness::Codex, Some("gpt-5.5")).as_str(), "gpt55", "Codex records the CLI's argument, not Dray's id");
    assert_eq!(model_for(Harness::Omp, Some("vercel-ai-gateway/x")).as_str(), "vercel-ai-gateway/x");
    assert!(model_for(Harness::Acp("other"), Some("x")).is_unset());
}

#[test]
fn a_codex_command_that_failed_reads_as_failed() {
    let (text, code) = codex::with_exit_code(r#"{"output":"boom","metadata":{"exit_code":2,"duration_seconds":0.1}}"#.into());
    assert_eq!((text.as_str(), code), ("boom", Some(2)));
    assert_eq!(codex::with_exit_code("Chunk ID: x\nProcess exited with code 1\nOutput:\nno".into()).1, Some(1));
    assert_eq!(codex::with_exit_code("Script completed\nOutput:\nnotes.txt\nexit_code=0".into()).1, Some(0));
    assert_eq!(codex::with_exit_code("just text".into()).1, None);

    // The fixture's code-mode calls all exited 0.
    let s = Scratch::new();
    let c = codex::convert(&s.write("c.jsonl", CODEX)).unwrap();
    assert!(c.events.iter().any(|(_, p)| matches!(p, P::ToolCallCompleted { result, .. } if result.exit_code == Some(0) && !result.is_error)));
}

#[test]
fn a_pi_turn_that_errored_closes_failed_with_its_sentence() {
    let s = Scratch::new();
    let body = [
        r#"{"type":"session","version":3,"id":"s1","cwd":"/x"}"#,
        r#"{"type":"message","id":"a","parentId":null,"message":{"role":"user","content":"first"}}"#,
        r#"{"type":"message","id":"b","parentId":"a","message":{"role":"assistant","content":[],"stopReason":"error","errorMessage":"429 rate limited"}}"#,
        r#"{"type":"message","id":"c","parentId":"b","message":{"role":"user","content":"again"}}"#,
        r#"{"type":"message","id":"d","parentId":"c","message":{"role":"assistant","content":[{"type":"text","text":"done"}],"stopReason":"stop"}}"#,
    ]
    .join("\n");
    let c = pi::convert(&s.write("e.jsonl", &body), Harness::Pi).unwrap();
    let ends: Vec<_> = c
        .events
        .iter()
        .filter_map(|(_, p)| match p {
            P::TurnCompleted { status, final_text, .. } => Some((*status, final_text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(ends, [(TurnStatus::Error, Some("429 rate limited".into())), (TurnStatus::Success, Some("done".into()))]);
}

#[test]
fn imported_sessions_hold_their_place_among_the_newest_twenty() {
    let s = Scratch::new();
    let project = s.0.to_string_lossy().into_owned();
    let all: Vec<Found> = (0..23)
        .map(|n| Found {
            harness: Harness::ClaudeCode,
            id: format!("c{n}"),
            path: PathBuf::new(),
            cwd: project.clone(),
            modified: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 - n),
        })
        .collect();
    let mut known = Known::default();
    known.imported.extend((0..20).map(|n| format!("c{n}")));
    assert!(offered(all.clone(), &known).is_empty(), "the three older ones stay behind the twenty brought in");

    let mut known = Known::default();
    known.imported.extend((0..5).map(|n| format!("c{n}")));
    assert_eq!(offered(all, &known)[&project].len(), 15);
}

#[test]
fn a_prompt_dray_sent_loses_the_device_tag_it_was_given() {
    assert_eq!(without_device_tag("What file?\n\n[sent from Linux app]"), "What file?");
    assert_eq!(without_device_tag("hi\n[sent from iPhone, 14:32]"), "hi");
    assert_eq!(without_device_tag("see [sent from x] here"), "see [sent from x] here");
}

#[test]
fn an_opencode_export_reads_with_its_calls_model_and_effort() {
    let c = opencode::convert(&serde_json::from_str(OPENCODE).unwrap()).unwrap();
    assert!(c.first_prompt.as_deref().is_some_and(|p| p.starts_with("Do these steps one at a time")));
    assert_eq!(c.title.as_deref(), Some("notes.txt edit and false command"));
    assert_eq!(
        calls(&c).iter().map(|(n, t, _)| (n.as_str(), *t)).collect::<Vec<_>>(),
        [
            ("shell", ToolType::Shell),
            ("write", ToolType::FileEdit),
            ("edit", ToolType::FileEdit),
            ("read", ToolType::FileRead),
            ("shell", ToolType::Shell),
        ]
    );
    assert_answered(&c);
    // Read off the same spelling the live mapper renames to, so rows draw alike.
    let edit = c.events.iter().find_map(|(_, p)| match p {
        P::ToolCallStarted { name, input, .. } if name == "edit" => Some(input.clone()),
        _ => None,
    });
    let edit = edit.unwrap();
    assert_eq!((edit["file_path"].as_str(), edit["old_string"].as_str(), edit["new_string"].as_str()), (Some("/home/user/oc-probe/repo/notes.txt"), Some("alpha"), Some("beta")));
    let failed: Vec<_> = c.events.iter().filter_map(|(_, p)| match p {
        P::ToolCallCompleted { result, .. } if result.exit_code.is_some() => Some((result.exit_code, result.is_error)),
        _ => None,
    }).collect();
    assert_eq!(failed, [(Some(0), false), (Some(1), true)]);
    assert!(!c.events.iter().any(|(_, p)| matches!(p, P::FileEdits { .. })), "an edit draws its diff off its input alone");
    assert_eq!(model_for(Harness::OpenCode, c.model.as_deref()).as_str(), "opencode/deepseek-v4.1-flash-free");
    assert_eq!(c.effort.as_deref(), Some("low"));
    assert!(c.created.as_deref().is_some_and(|t| t.starts_with("2026-12-18")));
    assert_eq!(kinds(&c).last(), Some(&"done"));
}

#[test]
fn an_opencode_childs_report_is_no_prompt_and_a_failed_turn_says_why() {
    let export = serde_json::json!({
        "info": {"id": "ses_x", "title": "New session - 2026-12-18T21:00:00.000Z", "model": {"providerID": "openai", "id": "gpt-5-nano", "variant": "default"}},
        "messages": [
            {"type": "user", "text": "hello", "time": {"created": 1797628198537u64}},
            {"type": "idle", "outcome": "failed", "error": {"message": "Model unavailable: openai/gpt-5-nano"}},
            {"type": "user", "text": "again"},
            {"type": "assistant", "content": [{"type": "text", "text": "hi"}]},
            {"type": "synthetic", "text": "<background-result kind=\"subagent\">done</background-result>", "metadata": {"source": "subagent"}},
            {"type": "idle", "outcome": "succeeded"},
        ],
    });
    let c = opencode::convert(&export).unwrap();
    assert_eq!(kinds(&c).iter().filter(|k| **k == "user").count(), 2);
    let ends: Vec<_> = c.events.iter().filter_map(|(_, p)| match p {
        P::TurnCompleted { status, final_text, .. } => Some((*status, final_text.clone())),
        _ => None,
    }).collect();
    assert_eq!(ends, [(TurnStatus::Error, Some("Model unavailable: openai/gpt-5-nano".into())), (TurnStatus::Success, Some("hi".into()))]);
    assert_eq!(c.title, None, "OpenCode's placeholder title is no title");
    assert_eq!(c.effort.as_deref().and_then(crate::models::Effort::from_arg), None, "a variant Dray has no level for is none");
}

#[test]
fn opencodes_list_offers_only_root_sessions_that_ran() {
    let row = |extra: serde_json::Value| {
        let mut row = serde_json::json!({
            "id": "ses_a", "location": {"directory": "/x"},
            "tokens": {"input": 10, "output": 2},
            "time": {"created": 1000, "updated": 2000, "busy": 1500},
        });
        for (k, v) in extra.as_object().unwrap() {
            row[k] = v.clone();
        }
        row
    };
    let found = opencode::found(&row(serde_json::json!({}))).unwrap();
    assert_eq!((found.id.as_str(), found.cwd.as_str(), found.harness), ("ses_a", "/x", Harness::OpenCode));
    assert_eq!(found.modified, SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(2000));
    assert!(opencode::found(&row(serde_json::json!({"parentID": "ses_p"}))).is_none(), "a child resumes through its parent");
    assert!(opencode::found(&row(serde_json::json!({"time": {"updated": 2, "archived": 3}}))).is_none());
    assert!(opencode::found(&row(serde_json::json!({"time": {"updated": 2}, "tokens": {"input": 0, "output": 0}}))).is_none(), "never prompted");
}

#[test]
fn an_opencode_subagent_call_answers_with_its_childs_report() {
    let c = opencode::convert(&serde_json::from_str(OPENCODE_SUBAGENT).unwrap()).unwrap();
    assert_eq!(kinds(&c).iter().filter(|k| **k == "user").count(), 1, "the report is no prompt");
    assert_eq!(calls(&c).iter().map(|(n, t, _)| (n.as_str(), *t)).collect::<Vec<_>>(), [("subagent", ToolType::SubagentSpawn)]);
    assert_answered(&c);
    let answer = c.events.iter().find_map(|(_, p)| match p {
        P::ToolCallCompleted { result, .. } => Some(result.text.clone()),
        _ => None,
    });
    let answer = answer.unwrap();
    assert!(answer.starts_with("The current working directory is essentially empty"), "{answer}");
    assert!(!answer.contains("background-result") && !answer.contains("working in the background"));
}

#[test]
fn an_fx_session_reads_each_ended_turn_with_its_calls_and_title() {
    let s = Scratch::new();
    let c = fx::convert(&s.write("S/log.jsonl", FX)).unwrap();
    assert_eq!(
        c.first_prompt.as_deref(),
        Some("Read README.md, then create hello.txt containing the word hello, then run 'wc -l README.md'. Reply in one short sentence.")
    );
    assert_eq!(c.title.as_deref(), Some("Create hello.txt and count README lines"));
    assert_eq!(kinds(&c).iter().filter(|k| **k == "user").count(), 6);
    let names: Vec<_> = calls(&c).iter().map(|(n, t, _)| (n.clone(), *t)).collect();
    assert_eq!(names[..3], [("read_file".into(), ToolType::FileRead), ("write_file".into(), ToolType::FileEdit), ("shell".into(), ToolType::Shell)]);
    let wc = c.events.iter().find_map(|(_, p)| match p {
        P::ToolCallStarted { input, .. } if input["command"] == "wc -l README.md" => Some(input),
        _ => None,
    });
    assert!(wc.is_some_and(|i| i.get("action").is_none()), "a shell row takes the live mapper's input");
    let failed = c.events.iter().any(|(_, p)| matches!(p, P::ToolCallCompleted { result, .. } if result.exit_code == Some(1) && result.is_error));
    assert!(failed, "`false` reads as failed");

    let ends: Vec<_> = c
        .events
        .iter()
        .filter_map(|(_, p)| match p {
            P::TurnCompleted { status, .. } => Some(*status),
            _ => None,
        })
        .collect();
    use TurnStatus::{Error as E, Success as S};
    assert_eq!(ends, [S, S, S, S, S, E], "Stop is no failure; a model call that failed is");
    let texts: Vec<_> = c.events.iter().filter_map(|(_, p)| match p { P::AssistantText { text, .. } => Some(text.as_str()), _ => None }).collect();
    assert!(texts.contains(&"I’ll run `sleep 20` and then confirm when it finishes."), "a stopped reply keeps what it said");
    assert_eq!(c.model.as_deref(), Some("openai/gpt-5.4-nano"), "the model a call answered on, not the one that failed");
    assert_eq!(c.effort.as_deref(), Some("auto"));
    assert_eq!(crate::models::Effort::from_arg("auto"), None, "`auto` is no rung, so the row records none");
}

#[test]
fn an_fx_result_reads_whole_from_its_blob() {
    let s = Scratch::new();
    let path = s.write("S/log.jsonl", FX);
    let blob = "6634973027c2ebac84e3e3c8cd32903ba5fb2ba29277733fea044864583258bf";
    let whole: String = (1..=3000).map(|n| format!("{n}\n")).collect();
    s.write(&format!("S/blobs/{blob}"), &serde_json::json!({"state": "completed", "exit_code": 0, "output_delta": whole}).to_string());
    let c = fx::convert(&path).unwrap();
    assert!(c.events.iter().any(|(_, p)| matches!(p, P::ToolCallCompleted { result, .. } if result.text.ends_with("2999\n3000\n"))));
}

#[test]
fn an_fx_session_carries_its_model_effort_and_reasoning() {
    let s = Scratch::new();
    let c = fx::convert(&s.write("S/log.jsonl", FX_ACP)).unwrap();
    assert_eq!(c.model.as_deref(), Some("openai/gpt-5.4-nano"));
    assert_eq!(c.effort.as_deref(), Some("low"));
    assert!(!c.fast);
    assert_eq!(kinds(&c)[..3], ["user", "reasoning", "text"]);
    assert_answered(&c);
    assert_eq!(model_for(Harness::Fx, c.model.as_deref()).as_str(), "openai/gpt-5.4-nano");
}

#[test]
fn an_fx_scan_finds_root_sessions_alone() {
    let s = Scratch::new();
    s.write("fx/SLTQQDlDj4C3/log.jsonl", FX);
    s.write("fx/index.jsonl", r#"{"op":"put","id":"SLTQQDlDj4C3","crc":"00"}"#);
    let child = FX_ACP.replacen(r#""role":"root""#, r#""role":"subagent""#, 1);
    s.write("fx/child/log.jsonl", &child);
    let found = fx::scan(&s.0.join("fx"));
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].id.as_str(), found[0].cwd.as_str()), ("SLTQQDlDj4C3", "/home/user/fxprobe/fix"));
}

#[test]
fn an_older_machine_is_offered_only_the_agents_it_reads() {
    let older: Known = serde_json::from_str(r#"{"dray":["d1"],"imported":[]}"#).unwrap();
    let onto = landing_on(Known::default(), Some(older));
    assert!(onto.dray.contains("d1"));
    assert!(onto.lands(Harness::Codex) && onto.lands(Harness::Grok), "main before fx reads Grok");
    assert!(!onto.lands(Harness::Fx), "a pack holding fx fails whole there");
    assert!(!onto.lands(Harness::OpenCode), "nor one holding OpenCode");

    let newer: Known = serde_json::from_str(&serde_json::to_string(&Known { agents: Some(["fx".to_string()].into()), ..Known::default() }).unwrap()).unwrap();
    assert!(landing_on(Known::default(), Some(newer)).lands(Harness::Fx));
    assert!(landing_on(Known::default(), None).lands(Harness::Fx), "a local import reads every agent");
}

#[test]
fn a_claude_session_carries_the_effort_its_main_requests_ran_at() {
    // Claude Code 2.1.339's `api-request` line, as `claude -p --effort` wrote it,
    // with a side request on another model that must not set the level.
    let s = Scratch::new();
    let body = [
        r#"{"type":"user","message":{"role":"user","content":"hi"},"timestamp":"2026-12-19T03:22:31.000Z"}"#,
        r#"{"type":"api-request","querySource":"sdk","params":{"model":"claude-haiku-5-5","output_config":{"effort":"high"}}}"#,
        r#"{"type":"api-request","querySource":"sdk","params":{"model":"claude-haiku-5-5","output_config":{"effort":"low"}}}"#,
        r#"{"type":"assistant","message":{"model":"claude-haiku-5-5","content":[{"type":"text","text":"hello"}]}}"#,
        r#"{"type":"api-request","querySource":"title","params":{"model":"claude-sonnet-5-5","output_config":{"effort":"max"}}}"#,
    ]
    .join("\n");
    let c = claude::convert(&s.write("c.jsonl", &body)).unwrap();
    assert_eq!(c.effort.as_deref(), Some("low"));
    assert_eq!(on_ladder(&model_for(Harness::ClaudeCode, c.model.as_deref()), Some(Effort::Low)), Some(Effort::Low));
    // 2.1.339's replies carry the level too, and the fixture logs no requests.
    let plain = claude::convert(&s.write("d.jsonl", CLAUDE)).unwrap();
    assert_eq!(plain.effort.as_deref(), Some("low"));
}

#[test]
fn a_codex_rollout_carries_its_newest_turns_effort() {
    // `turn_context` as Codex 0.174 writes it under `-c model_reasoning_effort=low`,
    // then a turn at the model's default, which writes no `effort`.
    let s = Scratch::new();
    let low = r#"{"type":"turn_context","payload":{"cwd":"/x","model":"gpt-6-luna","effort":"low","summary":"none"}}"#;
    let default = r#"{"type":"turn_context","payload":{"cwd":"/x","model":"gpt-6-luna"}}"#;
    let c = codex::convert(&s.write("a.jsonl", &format!("{CODEX}\n{low}"))).unwrap();
    assert_eq!(c.effort.as_deref(), Some("low"));
    let c = codex::convert(&s.write("b.jsonl", &format!("{CODEX}\n{low}\n{default}"))).unwrap();
    assert_eq!(c.effort, None);
    // Luna stops at max; a newer model the table does not know keeps any level.
    assert_eq!(on_ladder(&ModelId::new("gpt-6-luna"), Some(Effort::Ultra)), None);
    assert_eq!(on_ladder(&ModelId::new("gpt-6-luna"), Some(Effort::Low)), Some(Effort::Low));
    assert_eq!(on_ladder(&ModelId::new("gpt-99"), Some(Effort::Ultra)), Some(Effort::Ultra));
}

#[test]
fn pi_and_omp_carry_the_thinking_level_on_the_branch_taken() {
    let s = Scratch::new();
    assert_eq!(pi::convert(&s.write("p.jsonl", PI), Harness::Pi).unwrap().effort.as_deref(), Some("medium"));
    assert_eq!(pi::convert(&s.write("o.jsonl", OMP), Harness::Omp).unwrap().effort.as_deref(), Some("high"));
    let body = [
        r#"{"type":"session","version":3,"id":"s1","cwd":"/x"}"#,
        r#"{"type":"thinking_level_change","id":"t","parentId":null,"thinkingLevel":"low"}"#,
        r#"{"type":"message","id":"a","parentId":"t","message":{"role":"user","content":"first"}}"#,
        r#"{"type":"thinking_level_change","id":"u","parentId":"a","thinkingLevel":"xhigh"}"#,
        r#"{"type":"message","id":"c","parentId":"a","message":{"role":"assistant","content":[{"type":"text","text":"kept"}]}}"#,
    ]
    .join("\n");
    let c = pi::convert(&s.write("b.jsonl", &body), Harness::Pi).unwrap();
    assert_eq!(c.effort.as_deref(), Some("low"), "a level on an abandoned branch is not the session's");
}

const AGY: &str = include_str!("fixtures/antigravity.jsonl");
const AGY_TWO_CALLS: &str = include_str!("fixtures/antigravity_two_calls.jsonl");
const AGY_ID: &str = "243291c3-f73a-4f13-abfc-24f79330db35";

/// `body` as agy keeps a conversation's log, under `root`'s `brain/`.
fn agy_log(s: &Scratch, id: &str, body: &str) -> PathBuf {
    s.write(&format!("agy/brain/{id}/.system_generated/logs/transcript_full.jsonl"), body)
}

#[test]
fn an_antigravity_log_pairs_each_call_with_the_step_after_it() {
    let s = Scratch::new();
    let c = antigravity::convert(&agy_log(&s, AGY_ID, AGY)).unwrap();
    assert_eq!(
        c.first_prompt.as_deref(),
        Some("Fix the bug in calc.py by editing it, then run `python3 -c 'import calc; print(calc.add(2,3))'` to check. The codename for this project is MARIGOLD. Reply in one short sentence.")
    );
    // A retried model request that then went through fails nothing.
    assert_eq!(
        kinds(&c),
        ["user", "reasoning", "call", "result", "call", "result", "call", "result", "text", "done", "user", "call", "result", "done"]
    );
    assert_eq!(
        calls(&c).iter().map(|(n, t, _)| (n.as_str(), *t)).collect::<Vec<_>>(),
        [("read_file", ToolType::FileRead), ("edit_file", ToolType::FileEdit), ("run_command", ToolType::Shell), ("run_command", ToolType::Shell)]
    );
    assert_answered(&c);
    let edit = c.events.iter().find_map(|(_, p)| match p {
        P::ToolCallStarted { name, input, .. } if name == "edit_file" => Some(input.clone()),
        _ => None,
    });
    let edit = edit.unwrap();
    assert_eq!(edit["file_path"], "/home/user/agy-probe/beta/calc.py");
    assert_eq!(edit["old_string"], "def add(a, b):\n    return a - b");
    let command = c.events.iter().find_map(|(_, p)| match p {
        P::ToolCallCompleted { result, .. } if result.exit_code.is_some() => Some(result.clone()),
        _ => None,
    });
    let command = command.unwrap();
    assert_eq!((command.exit_code, command.is_error), (Some(0), false));
    assert!(command.text.starts_with("Command exited with code 0."), "timestamps dropped: {}", command.text);
    assert!(c.events.iter().all(|(ts, _)| ts.as_deref().is_some_and(|t| t.starts_with("2026-12-19"))));
    // The model and level ride one slug, `gemini-3.6-flash-high`.
    assert_eq!((c.model.as_deref(), c.effort.as_deref()), (Some("gemini-3.6-flash"), Some("high")));
}

#[test]
fn an_antigravity_prompt_is_the_readers_words_alone() {
    let s = Scratch::new();
    let c = antigravity::convert(&agy_log(&s, "2f7e3c93-5759-42e7-9ba7-8f79860af4e4", AGY_TWO_CALLS)).unwrap();
    let prompts: Vec<_> = c.events.iter().filter_map(|(_, p)| match p { P::UserMessage { text, .. } => Some(text.as_str()), _ => None }).collect();
    assert_eq!(prompts[0], "Read README.md and create hello.txt containing the word hello. Reply in one short sentence.");
    assert!(prompts.iter().all(|p| !p.contains("ADDITIONAL_METADATA") && !p.contains("USER_SETTINGS_CHANGE")));
    // Two calls in one response, answered by the two steps after it in order.
    let results: Vec<_> = c.events.iter().filter_map(|(_, p)| match p { P::ToolCallCompleted { call_id, result } => Some((call_id.as_str(), result.text.as_str())), _ => None }).collect();
    let starts: Vec<_> = c.events.iter().filter_map(|(_, p)| match p { P::ToolCallStarted { call_id, .. } => Some(call_id.as_str()), _ => None }).collect();
    assert_eq!(results.iter().map(|(id, _)| *id).collect::<Vec<_>>(), starts);
    assert!(results[0].1.contains("PERIWINKLE") && results[1].1 == "Created file.");
    assert_eq!((c.model.as_deref(), c.effort.as_deref()), (Some("gemini-3.6-flash"), Some("low")));
    assert_eq!(model_for(Harness::Antigravity, c.model.as_deref()).as_str(), "gemini-3.6-flash");
}

#[test]
fn an_antigravity_turn_that_never_got_past_its_errors_closes_failed() {
    let s = Scratch::new();
    let body = [
        r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2026-12-19T04:00:00Z","content":"<USER_REQUEST>\nhi\n</USER_REQUEST>"}"#,
        r#"{"step_index":1,"source":"SYSTEM","type":"ERROR_MESSAGE","status":"DONE","error":"API error (attempt 1): Error 503","created_at":"2026-12-19T04:00:01Z"}"#,
        r#"{"step_index":2,"source":"SYSTEM","type":"ERROR_MESSAGE","status":"DONE","error":"API error (attempt 2): Error 503","created_at":"2026-12-19T04:00:02Z"}"#,
        r#"{"step_index":3,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2026-12-19T04:01:00Z","content":"<USER_REQUEST>\nagain\n</USER_REQUEST>"}"#,
        r#"{"step_index":4,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-19T04:01:01Z","model":"gemini-4-hydrogen-xhigh","content":"hello"}"#,
    ]
    .join("\n");
    let c = antigravity::convert(&agy_log(&s, "a", &body)).unwrap();
    let closes: Vec<_> = c.events.iter().filter_map(|(_, p)| match p { P::TurnCompleted { status, final_text, .. } => Some((*status, final_text.clone())), _ => None }).collect();
    assert_eq!(closes, [(TurnStatus::Error, Some("API error (attempt 2): Error 503".into())), (TurnStatus::Success, Some("hello".into()))]);
    assert_eq!((c.model.as_deref(), c.effort.as_deref()), (Some("gemini-4-hydrogen"), Some("xhigh")));
}

#[test]
fn an_antigravity_scan_offers_what_agy_lists_with_a_prompt_logged_here() {
    let s = Scratch::new();
    agy_log(&s, AGY_ID, AGY);
    agy_log(&s, "no-prompt", r#"{"step_index":0,"source":"SYSTEM","type":"SYSTEM_MESSAGE","content":"x"}"#);
    let listed = |id: &str| crate::harness::antigravity::Listed { id: id.into(), cwd: "/home/user/agy-probe/beta".into() };
    let found = antigravity::scan(&s.0.join("agy"), &[listed(AGY_ID), listed("no-prompt"), listed("no-log")]);
    assert_eq!(found.iter().map(|f| (f.id.as_str(), f.harness, f.cwd.as_str())).collect::<Vec<_>>(), [(AGY_ID, Harness::Antigravity, "/home/user/agy-probe/beta")]);
    assert!(found[0].path.ends_with("transcript_full.jsonl"));
}
