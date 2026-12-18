use super::*;
use crate::events::{AgentEventPayload as P, ToolType};

const CLAUDE: &str = include_str!("fixtures/claude.jsonl");
const CODEX: &str = include_str!("fixtures/codex.jsonl");
const PI: &str = include_str!("fixtures/pi.jsonl");
const OMP: &str = include_str!("fixtures/omp.jsonl");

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
    assert_eq!(sessions.iter().filter(|(f, _)| f.harness == Harness::ClaudeCode).count(), 20);
    assert_eq!(sessions.iter().filter(|(f, _)| f.harness == Harness::Codex).count(), 3);
    assert!(sessions.iter().all(|(f, _)| f.id != "ClaudeCode-24"), "the oldest are left");
}

#[test]
fn a_claude_worktree_session_lands_under_its_repo() {
    let s = Scratch::new();
    let tree = s.0.join(".claude").join("worktrees").join("calm-owl");
    std::fs::create_dir_all(&tree).unwrap();
    let (project, worktree) = place(&tree.to_string_lossy()).unwrap();
    assert_eq!(project, s.0.to_string_lossy());
    assert_eq!(worktree.as_deref(), Some("calm-owl"));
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
