//! The ACP wire types and helpers fx and grok share. Framing is Codex's
//! [`rpc`](super::codex::rpc); what each agent adds on top stays in its own
//! directory.

use crate::events::{
    AgentEvent, AgentEventPayload, BlockRef, BlockType, DeltaEvent, PermissionBehavior,
    PermissionOption, PermissionOptionKind, ToolType,
};
use crate::harness::claude_code::permissions::{withdraw_all, PendingPermissions, PendingRequest, Reply, ResolvedOption};
use crate::harness::codex::rpc::{Incoming, RpcClient};
use crate::harness::rpc::AgentLines;
use anyhow::{bail, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::AsyncRead;

/// An ACP content block. Only text is drawn; anything else is kept from failing
/// the line and drawn as nothing.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        #[serde(default)]
        text: String,
    },
    #[serde(other)]
    Other,
}

impl ContentBlock {
    pub fn text(&self) -> Option<&str> {
        match self {
            ContentBlock::Text { text } => Some(text),
            ContentBlock::Other => None,
        }
    }
}

/// What a tool call reports back, tagged on `type`.
///
/// grok sends `diff` on both `write` and `search_replace`; fx never does, its
/// editor naming the sides in `rawInput` instead. Only its presence is read.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolContent {
    Content {
        content: ContentBlock,
    },
    Diff,
    #[serde(other)]
    Other,
}

/// ACP's closed set of tool kinds, which is what makes classifying a call
/// possible without knowing the agent's tool names.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    SwitchMode,
    #[default]
    #[serde(other)]
    Other,
}

impl ToolKind {
    /// Dray's row type, the fallback once each agent's own name checks miss.
    pub fn tool_type(self) -> ToolType {
        match self {
            ToolKind::Read => ToolType::FileRead,
            ToolKind::Edit | ToolKind::Delete | ToolKind::Move => ToolType::FileEdit,
            ToolKind::Search => ToolType::Search,
            ToolKind::Execute => ToolType::Shell,
            ToolKind::Fetch => ToolType::Web,
            ToolKind::Think | ToolKind::SwitchMode | ToolKind::Other => ToolType::Other,
        }
    }

    /// A name for a call that arrived without one — both agents name every
    /// call on every capture, so this is the line-survives-anything fallback.
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::Read => "read",
            ToolKind::Edit => "edit",
            ToolKind::Delete => "delete",
            ToolKind::Move => "move",
            ToolKind::Search => "search",
            ToolKind::Execute => "shell",
            ToolKind::Fetch => "fetch",
            ToolKind::Think => "think",
            ToolKind::SwitchMode => "switch_mode",
            ToolKind::Other => "tool",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
    Failed,
    #[serde(other)]
    Unknown,
}

impl ToolStatus {
    /// Whether this update closes the call.
    pub fn is_final(self) -> bool {
        matches!(self, ToolStatus::Completed | ToolStatus::Failed)
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionChoice {
    pub option_id: String,
    #[serde(default)]
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once`, `reject_always`. A string
    /// rather than an enum so a kind added later reaches [`build_options`]'s
    /// own fallback instead of failing the request — and an unanswered request
    /// stalls the turn.
    #[serde(default)]
    pub kind: String,
}

/// A streamed block still open, and the text it has accumulated — the
/// committed event supersedes the deltas, so the whole text is kept.
pub struct OpenBlock {
    pub id: String,
    pub kind: BlockType,
    pub text: String,
}

/// Neither agent has a message/block split — one run of chunks is one block —
/// so the index is always zero.
pub fn block_ref(id: &str) -> BlockRef {
    BlockRef {
        message_id: id.to_string(),
        index: 0,
    }
}

/// Closes a streaming block, committing its whole text: the deltas were a
/// preview and this is what the transcript keeps.
///
/// The commit goes ahead of the stop, as Claude Code sends them: the frontend
/// retires the preview inside the commit's own render, while a stop first
/// retired it alone and left a frame with the block drawn nowhere.
pub fn commit(block: OpenBlock, mut event: impl FnMut(AgentEventPayload) -> AgentEvent) -> Vec<AgentEvent> {
    let id = block.id.clone();
    let committed = match block.kind {
        BlockType::Thinking => event(AgentEventPayload::Reasoning {
            block: Some(block_ref(&block.id)),
            encrypted: block.text.is_empty(),
            text: block.text,
        }),
        _ => event(AgentEventPayload::AssistantText {
            block: Some(block_ref(&block.id)),
            text: block.text,
        }),
    };
    let stop = event(AgentEventPayload::Delta(DeltaEvent::BlockStop { block: block_ref(&id) }));
    vec![committed, stop]
}

/// Builds a held `session/request_permission` and its buttons in one pass.
///
/// **The options are the agent's own**: ACP names each with an `optionId` and
/// a `kind`, and the button carries the id back untouched inside the outcome
/// envelope, so a decision Dray never composes is one it can never compose
/// wrongly. `prefix` keeps one agent's button ids apart from another's.
pub fn pending_for(
    prefix: &str,
    tool_use_id: &str,
    tool_name: &str,
    choices: &[PermissionChoice],
    rpc_id: i64,
) -> (PendingRequest, Vec<PermissionOption>) {
    let resolved = build_options(prefix, choices);
    let offered = resolved.iter().map(|r| r.option.clone()).collect();

    let pending = PendingRequest {
        tool_use_id: tool_use_id.to_string(),
        tool_name: tool_name.to_string(),
        // The agent rebuilds nothing from the answer — it is the option alone.
        input: Value::Null,
        options: resolved
            .into_iter()
            .map(|r| (r.option.id.clone(), r))
            .collect(),
        reply: Reply::Rpc(rpc_id),
    };

    (pending, offered)
}

/// ACP's notification for an agent taking back a request it sent. OpenCode 2
/// sends it for an open permission or question card when the turn is stopped.
pub const CANCEL_REQUEST: &str = "$/cancel_request";

/// Drops the card a `$/cancel_request` withdraws and answers the event that
/// retires it, or `None` where nothing waits on that id — already answered, the
/// race with a button press being real. No reply is written: the agent has
/// stopped waiting, which is what makes the card's buttons dead.
pub fn withdraw(client: &RpcClient, pending: &PendingPermissions, params: &Value) -> Option<AgentEventPayload> {
    let rpc_id = client.withdrawn_id(params)?;
    let mut guard = pending.lock().expect("pending permissions mutex poisoned");
    let request_id = guard
        .iter()
        .find(|(_, p)| p.reply == Reply::Rpc(rpc_id))
        .map(|(id, _)| id.clone())?;
    let withdrawn = guard.remove(&request_id)?;
    Some(withdrawn.withdrawn(request_id))
}

/// Answers every open card as cancelled and takes it down, for a turn the
/// reader stopped. ACP asks this of the client: an agent that waits for the
/// answer never ends the turn without it, and one that doesn't (grok) says
/// nothing that would take the card down.
pub fn cancel_cards(client: &RpcClient, pending: &PendingPermissions) -> Vec<AgentEventPayload> {
    for card in pending.lock().expect("pending permissions mutex poisoned").values() {
        let Reply::Rpc(id) = card.reply else { continue };
        let consent = card.options.values().any(|o| o.decision.as_ref().is_some_and(|d| d["outcome"].is_object()));
        let _ = if consent {
            client.respond(id, json!({"outcome": {"outcome": "cancelled"}}))
        } else if card.input.is_null() {
            // grok's question and plan: no cancelled shape, and an error is
            // measured to fail the tool alone.
            client.respond_err(id, -32800, "Cancelled")
        } else {
            client.respond(id, json!({"action": "cancel"}))
        };
    }
    withdraw_all(pending)
}

/// How long a turn the agent opened with no prompt of Dray's may go quiet
/// before it is closed.
const WAKE_QUIET: std::time::Duration = std::time::Duration::from_millis(if cfg!(test) { 300 } else { 10_000 });

/// What a read loop hears next.
pub enum Heard {
    Line(String),
    /// A turn with no prompt behind it went quiet, so it is over.
    Quiet,
    Ended,
}

/// The next line off an agent's stdout. `promptless` is a turn that opened with
/// no `session/prompt` running, whose answer would end it: a background
/// subagent reporting back, or words landing after a Stop was answered. Nothing
/// on the wire ends one, so it is closed once it goes quiet.
// ponytail: a quiet timer; a slow first token past it splits a wake-up into two
// turns. An end marker from the agent would replace it.
pub async fn hear(lines: &mut AgentLines, name: &str, promptless: bool) -> Heard {
    let next = if promptless {
        match tokio::time::timeout(WAKE_QUIET, lines.next_line()).await {
            Ok(next) => next,
            Err(_) => return Heard::Quiet,
        }
    } else {
        lines.next_line().await
    };
    match next {
        Ok(Some(line)) => Heard::Line(line),
        Ok(None) => Heard::Ended,
        Err(err) => {
            eprintln!("[{name} stdout err] {err}");
            Heard::Ended
        }
    }
}

/// The reply `session/request_permission` wants for a picked option.
fn selected(option_id: &str) -> Value {
    json!({"outcome": {"outcome": "selected", "optionId": option_id}})
}

/// One button per option offered, in the order the card reads: allow first,
/// standing grants in the middle, refusal last. A kind this build cannot spell
/// is dropped rather than drawn generically. Labels are the agent's own words.
fn build_options(prefix: &str, choices: &[PermissionChoice]) -> Vec<ResolvedOption> {
    use PermissionBehavior::{Allow, Deny};
    use PermissionOptionKind as Kind;

    let mut options: Vec<ResolvedOption> = choices
        .iter()
        .filter_map(|choice| {
            let (kind, behavior) = match choice.kind.as_str() {
                "allow_once" => (Kind::Once, Allow),
                "allow_always" => (Kind::AlwaysRule, Allow),
                "reject_once" | "reject_always" => (Kind::Deny, Deny),
                _ => return None,
            };
            Some(ResolvedOption {
                option: PermissionOption {
                    id: format!("{prefix}-{}", choice.option_id),
                    label: choice.name.clone(),
                    kind,
                    behavior,
                },
                updates: Vec::new(),
                decision: Some(selected(&choice.option_id)),
            })
        })
        .collect();

    options.sort_by_key(|o| match o.option.kind {
        Kind::Once => 0,
        Kind::AlwaysRule | Kind::AlwaysDirectory | Kind::SwitchMode => 1,
        Kind::Deny => 2,
    });

    // A card with no way to say no cannot be answered honestly. ACP's
    // `cancelled` outcome is always a legal answer, whatever was offered.
    if !options.iter().any(|o| o.option.behavior == Deny) {
        options.push(ResolvedOption {
            option: PermissionOption {
                id: format!("{prefix}-cancelled"),
                label: "Deny".to_string(),
                kind: Kind::Deny,
                behavior: Deny,
            },
            updates: Vec::new(),
            decision: Some(json!({"outcome": {"outcome": "cancelled"}})),
        });
    }

    options
}

/// How long an agent may keep refusing a message for a turn it is still in.
const STEER_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// Hands `prompt` to the running turn through `_session/steering`, which the
/// agent reads at the turn's next step. `false` where the turn is over, which
/// leaves the prompt to open the next.
///
/// `running` says whether our own `session/prompt` is still unanswered. An agent
/// answers "promptRequired" to one it has yet to begin as well as to one that
/// ended (about 50ms on OpenCode 2.6.7), and a second prompt sent then is
/// refused and lost, so it is asked again until one of the two is true (#2399).
pub async fn steer(client: &RpcClient, session_id: &str, prompt: Vec<Value>, running: impl Fn() -> bool) -> Result<bool> {
    let began = std::time::Instant::now();
    loop {
        let answer = client.request("_session/steering", json!({"sessionId": session_id, "prompt": prompt})).await?;
        match answer.get("outcome").and_then(Value::as_str) {
            Some("injected") => return Ok(true),
            Some("failed") => {
                let reason = answer.get("reason").and_then(Value::as_str).unwrap_or("no reason given");
                bail!("the agent couldn't take this message into its turn: {reason}")
            }
            _ if !running() => return Ok(false),
            _ if began.elapsed() > STEER_WITHIN => bail!("the agent wouldn't take this message into its turn"),
            _ => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
        }
    }
}

/// Routes the handshake's answers until a read loop learns its session, which
/// a warm spare's waits on for as long as it is parked. `None` where the
/// sender was dropped, a spare discarded unused.
///
/// An exit before the session is known still waits for it, so a session bound
/// to a dead child is closed by its read loop as any other is.
pub async fn await_bind<R: AsyncRead + Unpin, B>(
    lines: &mut AgentLines<R>,
    client: &RpcClient,
    mut bound: tokio::sync::oneshot::Receiver<B>,
) -> Option<B> {
    loop {
        tokio::select! {
            biased;
            bound = &mut bound => return bound.ok(),
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    // Nothing can be asked of a session that does not exist
                    // yet, but silence would stall the agent all the same.
                    if let Incoming::Request { id, .. } = client.accept(&line).await {
                        let _ = client.respond_err(id, -32601, "This client cannot answer that request yet.");
                    }
                }
                _ => {
                    client.fail_pending();
                    return bound.await.ok();
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::rpc::Outbound;
    use tokio::io::{AsyncWriteExt, DuplexStream};
    use tokio::sync::{mpsc, oneshot};

    /// A client, the agent's end of its stdout, and a read loop waiting for
    /// its session.
    fn parked() -> (
        RpcClient,
        mpsc::UnboundedReceiver<Outbound>,
        DuplexStream,
        oneshot::Sender<&'static str>,
        tokio::task::JoinHandle<Option<&'static str>>,
    ) {
        let (tx, out) = mpsc::unbounded_channel();
        let client = RpcClient::over(tx);
        let (agent, ours) = tokio::io::duplex(4096);
        let (bind, bound) = oneshot::channel();
        let reader = tokio::spawn({
            let client = client.clone();
            async move { await_bind(&mut AgentLines::new(ours), &client, bound).await }
        });
        (client, out, agent, bind, reader)
    }

    async fn sent(out: &mut mpsc::UnboundedReceiver<Outbound>) -> String {
        match out.recv().await {
            Some(Outbound::Line(line)) => line,
            _ => panic!("nothing was written"),
        }
    }

    /// A spare's handshake is answered before it has a session, and the loop
    /// then waits for one, refusing anything asked of it meanwhile.
    #[tokio::test]
    async fn a_parked_reader_answers_the_handshake_and_waits_for_its_session() {
        let (client, mut out, mut agent, bind, reader) = parked();
        let hello = tokio::spawn({
            let client = client.clone();
            async move { client.request("initialize", json!({})).await }
        });
        assert!(sent(&mut out).await.contains("initialize"));
        agent.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":1}}\n").await.unwrap();
        assert_eq!(hello.await.unwrap().unwrap()["protocolVersion"], 1);

        agent
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"session/request_permission\",\"params\":{}}\n")
            .await
            .unwrap();
        let refusal = sent(&mut out).await;
        assert!(refusal.contains("\"id\":9") && refusal.contains("-32601"), "{refusal}");
        assert!(!reader.is_finished());

        bind.send("session").unwrap();
        assert_eq!(reader.await.unwrap(), Some("session"));
    }

    /// A child that dies parked fails what waits on it at once, and still
    /// hands its session to the loop, whose cleanup is what closes it.
    #[tokio::test]
    async fn an_exit_before_the_session_still_binds() {
        let (client, mut out, agent, bind, reader) = parked();
        let hello = tokio::spawn(async move { client.request("initialize", json!({})).await });
        sent(&mut out).await;
        drop(agent);
        let error = hello.await.unwrap().unwrap_err();
        assert!(error.to_string().contains("exited"), "{error}");

        bind.send("session").unwrap();
        assert_eq!(reader.await.unwrap(), Some("session"));
    }

    /// A spare discarded unused ends its loop.
    #[tokio::test]
    async fn a_discarded_spare_ends_its_reader() {
        let (_client, _out, _agent, bind, reader) = parked();
        drop(bind);
        assert_eq!(reader.await.unwrap(), None);
    }

    /// A message sent before the agent has begun its turn is asked again, never
    /// left to open a second one; a turn that ended says so at once.
    #[tokio::test]
    async fn a_steer_ahead_of_its_turn_waits_for_it() {
        for (outcomes, running, joins) in
            [(&["promptRequired", "promptRequired", "injected"][..], true, true), (&["promptRequired"][..], false, false)]
        {
            let (tx, mut out) = tokio::sync::mpsc::unbounded_channel();
            let client = RpcClient::over(tx);
            let steering = tokio::spawn({
                let client = client.clone();
                async move { steer(&client, "s", vec![json!({"type": "text", "text": "P2"})], || running).await }
            });
            for outcome in outcomes {
                let asked: Value = serde_json::from_str(&sent(&mut out).await).unwrap();
                assert_eq!((&asked["method"], &asked["params"]["prompt"][0]["text"]), (&json!("_session/steering"), &json!("P2")));
                client.accept(&json!({"jsonrpc": "2.0", "id": asked["id"], "result": {"outcome": outcome}}).to_string()).await;
            }
            assert_eq!(steering.await.unwrap().unwrap(), joins);
            assert!(out.try_recv().is_err(), "asked again after its answer");
        }
    }
}
