//! Compacts a bot's chat while its prompt cache is still warm (#1720).
//!
//! A bot chat lives for days and grows to hundreds of thousands of tokens. The
//! provider caches the prompt for an hour on a subscription, and the first
//! message after that lapses re-reads the whole context at full rate plus a
//! cache write, roughly 10-20x a cached turn. Compacting shortly before the
//! cache lapses is cheap, and keeps the next turn small.
//!
//! Judged off the chat's own log, not the live child: the idle reaper stops a
//! child after 15 minutes, long before a chat counts as idle here, and the
//! send path resumes it like any other.

use crate::{
    events::{AgentEvent, AgentEventPayload},
    harness::Harness,
    sink::Sink,
    store::SessionIndexItem,
};
use std::time::Duration;

/// How long a Claude Code chat sits untouched before it is compacted: inside
/// the hour a subscription keeps the prompt cached, with room for the
/// compaction itself.
pub const CLAUDE_IDLE: Duration = Duration::from_secs(50 * 60);
/// The same for every other harness, compacted sooner since their providers
/// promise no hour-long cache.
pub const OTHER_IDLE: Duration = Duration::from_secs(25 * 60);
/// Claude Code's threshold, in tokens.
pub const CLAUDE_TOKENS: u64 = 250_000;
/// Every other harness's threshold, as a share of its model's window.
pub const WINDOW_SHARE: f64 = 0.5;

/// What the bot is sent. Every harness that compacts takes it as its own
/// command; Codex, pi and fx are routed to their own compaction in the send path.
pub const COMPACT: &str = "/compact";

/// Lowers both limits for testing: `DRAY_AUTO_COMPACT_IDLE_SECS` replaces
/// every harness's idle time, `DRAY_AUTO_COMPACT_TOKENS` every harness's
/// threshold, each with one value.
const IDLE_ENV: &str = "DRAY_AUTO_COMPACT_IDLE_SECS";
const TOKENS_ENV: &str = "DRAY_AUTO_COMPACT_TOKENS";

/// The idle and token overrides in force, if any.
fn limits() -> (Option<Duration>, Option<u64>) {
    let read = |key: &str| std::env::var(key).ok().and_then(|v| v.trim().parse::<u64>().ok());
    (read(IDLE_ENV).map(Duration::from_secs), read(TOKENS_ENV))
}

/// How long `harness` sits idle before it is compacted.
fn idle_for(harness: Harness, idle: Option<Duration>) -> Duration {
    idle.unwrap_or(match harness {
        Harness::ClaudeCode => CLAUDE_IDLE,
        _ => OTHER_IDLE,
    })
}

/// Whether `harness` can be compacted on request. fx's is a child of its own,
/// started at its lowest threshold ([`crate::harness::fx::compact`]).
pub fn compacts(harness: Harness) -> bool {
    matches!(
        harness,
        Harness::ClaudeCode
            | Harness::Codex
            | Harness::Pi
            | Harness::Omp
            | Harness::Grok
            | Harness::OpenCode
            | Harness::Fx
            | Harness::Antigravity
    )
}

/// The occupancy a chat's log last read, as the composer's ring reads it.
pub async fn occupancy(session_id: &str) -> Option<u64> {
    crate::store::find_newest(session_id, |page| Some(read(page))).await.ok().flatten()?.used
}

/// The tokens above which `harness` is compacted, given its window.
fn threshold(harness: Harness, max: Option<u64>, tokens: Option<u64>) -> Option<u64> {
    if let Some(tokens) = tokens {
        return Some(tokens);
    }
    match harness {
        Harness::ClaudeCode => Some(CLAUDE_TOKENS),
        _ => max.map(|max| (max as f64 * WINDOW_SHARE) as u64),
    }
}

/// What a chat's log says about compacting it.
#[derive(Debug, PartialEq)]
struct Reading {
    /// When anything last happened in the chat. A routine's outcome is not the
    /// chat's doing, and one failing every half hour would never let it idle.
    last: Option<chrono::DateTime<chrono::Utc>>,
    /// A compaction is the newest thing the chat did, whoever asked for it:
    /// this idle stretch has had its one.
    compacted: bool,
    used: Option<u64>,
    max: Option<u64>,
}

/// Whether an event is the chat doing something, as opposed to what a
/// compaction writes on its way through. Dray's own compact prompt is not.
fn is_activity(payload: &AgentEventPayload) -> bool {
    match payload {
        AgentEventPayload::UserMessage { text, kickoff, .. } => !(*kickoff && text == COMPACT),
        AgentEventPayload::AssistantText { .. } | AgentEventPayload::ToolCallStarted { .. } => true,
        _ => false,
    }
}

/// Reads the newest page of a chat's log, newest first. Occupancy follows the
/// composer's ring (`contextUsage` in useSessions.ts): a compaction settles
/// `used` on what it kept, else the newest turn's window does.
fn read(events: &[AgentEvent]) -> Reading {
    let last = events
        .iter()
        .rfind(|e| !matches!(e.payload, AgentEventPayload::RoutineOutcome { .. }))
        .and_then(|e| chrono::DateTime::parse_from_rfc3339(&e.ts).ok())
        .map(|t| t.with_timezone(&chrono::Utc));
    let mut reading = Reading { last, compacted: false, used: None, max: None };
    let mut active = false;
    let mut used_settled = false;
    for event in events.iter().rev().filter(|e| e.subagent.is_none()) {
        match &event.payload {
            AgentEventPayload::ContextCompacted { post_tokens, .. } => {
                if !active {
                    reading.compacted = true;
                }
                if !used_settled {
                    reading.used = *post_tokens;
                    used_settled = true;
                }
            }
            AgentEventPayload::TurnCompleted { usage: Some(usage), .. } => {
                if let Some(window) = &usage.context_window {
                    if !used_settled {
                        reading.used = Some(window.used_tokens);
                        used_settled = true;
                    }
                    reading.max = reading.max.or(Some(window.max_tokens));
                }
            }
            payload if is_activity(payload) => active = true,
            _ => {}
        }
        if used_settled && reading.max.is_some() && (active || reading.compacted) {
            break;
        }
    }
    reading
}

/// Whether a chat whose log reads `reading` is due now.
fn due(harness: Harness, reading: &Reading, now: chrono::DateTime<chrono::Utc>, idle: Option<Duration>, tokens: Option<u64>) -> bool {
    if reading.compacted || !compacts(harness) {
        return false;
    }
    let Some(last) = reading.last else { return false };
    let quiet = (now - last).to_std().unwrap_or_default();
    let over = match (reading.used, threshold(harness, reading.max, tokens)) {
        (Some(used), Some(limit)) => used > limit,
        _ => false,
    };
    quiet >= idle_for(harness, idle) && over
}

/// How often chats are judged: a minute, or quicker where the idle time was
/// lowered for a test.
fn tick(idle: Option<Duration>) -> Duration {
    (idle.unwrap_or(OTHER_IDLE.min(CLAUDE_IDLE)) / 4).clamp(Duration::from_secs(5), Duration::from_secs(60))
}

/// Judges every bot chat here on a timer, for the life of the server.
pub async fn run(sink: Sink) {
    let (idle, _) = limits();
    loop {
        tokio::time::sleep(tick(idle)).await;
        pass(&sink).await;
    }
}

async fn pass(sink: &Sink) {
    let (idle, tokens) = limits();
    let live = crate::serve::live_flags();
    for bot in super::bots_here().await {
        let Some(chat) = super::chat_of(&bot).await else { continue };
        if let Err(e) = consider(&chat, &live, idle, tokens, sink).await {
            eprintln!("[auto compact {}] {e:#}", chat.session_id);
        }
    }
}

async fn consider(
    chat: &SessionIndexItem,
    live: &crate::serve::LiveFlags,
    idle: Option<Duration>,
    tokens: Option<u64>,
    sink: &Sink,
) -> anyhow::Result<()> {
    let id = &chat.session_id;
    if chat.archived || !compacts(chat.harness) {
        return Ok(());
    }
    // Never mid-turn, never ahead of a queued message, never under a card.
    if live.queued.contains(id) || live.asking.contains(id) || crate::session::manager().turn_in_flight(id).await {
        return Ok(());
    }
    // fx compacts in a child of its own, and replacing the live one would stop
    // its background tasks.
    if chat.harness == Harness::Fx && live.tasks.contains(id) {
        return Ok(());
    }
    let Some(reading) = crate::store::find_newest(id, |page| Some(read(page))).await? else { return Ok(()) };
    if !due(chat.harness, &reading, chrono::Utc::now(), idle, tokens) {
        return Ok(());
    }
    eprintln!(
        "[auto compact {id}] {} tokens, idle since {}",
        reading.used.unwrap_or_default(),
        reading.last.map(|t| t.to_rfc3339()).unwrap_or_default()
    );
    crate::orchestration::send_review(id.clone(), COMPACT.to_string(), sink.clone()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{ContextWindow, TurnStatus, Usage};

    fn event(seq: u64, ts: &str, payload: AgentEventPayload) -> AgentEvent {
        let mut e = AgentEvent::mint("s".into(), Harness::ClaudeCode, seq, None, None, payload);
        e.ts = ts.into();
        e
    }

    fn user(text: &str, kickoff: bool) -> AgentEventPayload {
        serde_json::from_value(serde_json::json!({
            "type": "user_message", "text": text, "images": [], "issues": [], "kickoff": kickoff
        }))
        .unwrap()
    }

    fn turn(used: u64, max: u64) -> AgentEventPayload {
        AgentEventPayload::TurnCompleted {
            status: TurnStatus::Success,
            stop_reason: None,
            final_text: None,
            usage: Some(Usage { context_window: Some(ContextWindow { used_tokens: used, max_tokens: max }), ..Default::default() }),
            duration_ms: None,
            head: None,
            auth_failed: false,
        }
    }

    fn compacted(post: u64) -> AgentEventPayload {
        AgentEventPayload::ContextCompacted { trigger: Some("manual".into()), pre_tokens: None, post_tokens: Some(post), duration_ms: None, aborted: false }
    }

    fn at(ts: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(ts).unwrap().with_timezone(&chrono::Utc)
    }

    fn chat(used: u64, max: u64) -> Vec<AgentEvent> {
        vec![
            event(1, "2026-11-29T10:00:00Z", user("hi", false)),
            event(2, "2026-11-29T10:00:05Z", AgentEventPayload::AssistantText { block: None, text: "hello".into() }),
            event(3, "2026-11-29T10:00:06Z", turn(used, max)),
        ]
    }

    #[test]
    fn a_big_chat_is_due_once_idle() {
        let reading = read(&chat(300_000, 1_000_000));
        assert_eq!(reading.used, Some(300_000));
        assert!(!due(Harness::ClaudeCode, &reading, at("2026-11-29T10:40:00Z"), None, None));
        assert!(due(Harness::ClaudeCode, &reading, at("2026-11-29T10:51:00Z"), None, None));
    }

    #[test]
    fn a_routine_that_keeps_failing_does_not_keep_a_chat_awake() {
        let mut events = chat(300_000, 1_000_000);
        for (seq, ts) in [(4, "2026-11-29T10:30:00Z"), (5, "2026-11-29T10:50:30Z")] {
            let outcome = AgentEventPayload::RoutineOutcome {
                routine_id: "r".into(),
                name: "Morning scan".into(),
                outcome: "failed".into(),
                minutes: None,
            };
            events.push(event(seq, ts, outcome));
        }
        assert!(due(Harness::ClaudeCode, &read(&events), at("2026-11-29T10:51:00Z"), None, None));
    }

    #[test]
    fn claude_is_held_to_tokens_and_others_to_half_their_window() {
        let later = at("2026-11-29T12:00:00Z");
        let reading = read(&chat(200_000, 1_000_000));
        assert!(!due(Harness::ClaudeCode, &reading, later, None, None));
        assert!(!due(Harness::Codex, &reading, later, None, None));
        let reading = read(&chat(150_000, 258_000));
        assert!(due(Harness::Codex, &reading, later, None, None));
        assert!(due(Harness::Fx, &reading, later, None, None));
    }

    #[test]
    fn claude_waits_50_minutes_and_others_25() {
        let reading = read(&chat(300_000, 400_000));
        let (before, after) = (at("2026-11-29T10:24:00Z"), at("2026-11-29T10:26:00Z"));
        for harness in [Harness::Codex, Harness::Grok, Harness::OpenCode, Harness::Pi, Harness::Fx] {
            assert!(!due(harness, &reading, before, None, None), "{harness:?}");
            assert!(due(harness, &reading, after, None, None), "{harness:?}");
        }
        assert!(!due(Harness::ClaudeCode, &reading, after, None, None));
        assert!(due(Harness::ClaudeCode, &reading, at("2026-11-29T10:51:00Z"), None, None));
    }

    /// The compaction writes events of its own, which must not read as the
    /// chat waking up: one idle stretch gets one compaction.
    #[test]
    fn a_compacted_stretch_is_left_alone() {
        let mut events = chat(300_000, 1_000_000);
        events.push(event(4, "2026-11-29T10:51:00Z", user(COMPACT, true)));
        events.push(event(5, "2026-11-29T10:51:30Z", compacted(9_000)));
        events.push(event(6, "2026-11-29T10:51:31Z", turn(0, 0)));
        let reading = read(&events);
        assert!(reading.compacted);
        assert!(!due(Harness::ClaudeCode, &reading, at("2026-11-29T13:00:00Z"), None, Some(1)));

        // A message after it starts a new stretch, judged on what is left.
        events.push(event(7, "2026-11-29T13:00:00Z", user("back", false)));
        events.push(event(8, "2026-11-29T13:00:05Z", turn(12_000, 1_000_000)));
        let reading = read(&events);
        assert!(!reading.compacted);
        assert_eq!(reading.used, Some(12_000));
        assert!(!due(Harness::ClaudeCode, &reading, at("2026-11-29T14:00:00Z"), None, None));
    }

    #[test]
    fn the_test_override_lowers_both_limits() {
        let reading = read(&chat(5_000, 200_000));
        let idle = Some(Duration::from_secs(60));
        assert!(!due(Harness::ClaudeCode, &reading, at("2026-11-29T10:00:30Z"), idle, Some(1_000)));
        assert!(due(Harness::ClaudeCode, &reading, at("2026-11-29T10:01:10Z"), idle, Some(1_000)));
    }
}
