//! The stall triage (#1721): a stall nudge wakes the bot for a whole turn over
//! its whole context, and most of the time all it does is write a need line,
//! the task being one that only waits on the user. So before a waiting or ready
//! nudge goes out, one plain-text turn on the bot's harness's cheapest model
//! reads the task's last message and its PR, never the bot's history, and
//! decides that one thing. Where the task only waits on the user it hands back
//! the line the bot would have written; anything else, an error included,
//! wakes the bot as before.
//!
//! It never acts on the task: no tools, no message, no push. The only trace is
//! the need line, and a log line with what the run cost.

use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

use crate::github::{PrChecksState, PrMark, PrMarkState};
use crate::harness::Harness;

const PROMPT: &str = include_str!("triage_prompt.md");

/// Replaces the harness's own system prompt: on Claude Code most of a bare
/// turn's tokens, and on fx the title prompt `cheap_command` would otherwise
/// give it, which asks for a title rather than a verdict.
const SYSTEM: &str = "You sort coding tasks for a bot that oversees them. You only ever reply with the one line asked for.";

/// Under the stall loop's `NUDGE_RETRY`, so a slow run is never tried twice.
const DEADLINE: Duration = Duration::from_secs(40);

/// A need line is one short line under a task's title; anything longer is
/// cut, not refused, since the verdict stands either way.
const NEED_CHARS: usize = 120;

/// What the triage made of a stalled task.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// Only the user can move it on, asked this. `None` on a ready PR whose
    /// task asks nothing before the merge, where the card already says it all.
    User(Option<String>),
    /// Wake the bot.
    Bot,
}

/// Whether the stalled task `session_id`, whose last message is `last`, only
/// waits on the user. `ready` names a PR that can merge now, and `declined` says
/// the user turned down a sign-in or secret it asked for. Run on `harness`'s
/// cheapest model; `Err` for one with none, which wakes the bot.
pub async fn judge(harness: Harness, session_id: &str, last: &str, pr: Option<&PrMark>, ready: Option<u32>, declined: bool) -> Result<Verdict> {
    if cfg!(debug_assertions) && std::env::var("DRAY_DEBUG_TRIAGE").is_ok_and(|v| v == "fail") {
        bail!("DRAY_DEBUG_TRIAGE=fail");
    }
    let prompt = prompt(last, pr, ready, declined);
    let mut cmd = crate::title::cheap_command(harness, &prompt, SYSTEM).await?;
    if harness == Harness::ClaudeCode {
        // JSON for the run's usage.
        cmd.args(["--output-format", "json"]);
    }
    let started = Instant::now();
    let ran = crate::title::run_cheap(cmd, harness, DEADLINE, "triaging a stall").await?;
    let (answer, cost) = match harness {
        Harness::ClaudeCode => claude_answer(&ran.stdout)?,
        _ => (ran.stdout, String::new()),
    };
    let verdict = verdict(&answer, ready.is_some());
    eprintln!(
        "[stall triage] {session_id}: {verdict:?} on {}{cost} in {}ms",
        harness.label(),
        started.elapsed().as_millis()
    );
    Ok(verdict)
}

/// The triage prompt for one task.
fn prompt(last: &str, pr: Option<&PrMark>, ready: Option<u32>, declined: bool) -> String {
    let ready_rule = ready.map(|n| {
        format!(
            "\nIts pull request #{n} can merge now, and the user merges it from a card. Answer USER only if its message asks the user to try or check something before merging, NONE if it asks nothing of the user, and BOT as above.\n"
        )
    });
    let pr = match pr {
        Some(pr) => format!("Its pull request: {}.\n\n", describe(pr)),
        None => "It has no pull request.\n\n".into(),
    };
    let declined = if declined { "The user has just declined a sign-in or secret it asked for.\n\n" } else { "" };
    super::fill(
        PROMPT,
        &[
            ("ready", ready_rule.as_deref().unwrap_or("")),
            ("none", if ready.is_some() { "NONE\n" } else { "" }),
            ("pr", &pr),
            ("declined", declined),
            ("message", last.trim()),
        ],
    )
}

/// A PR mark in words: what the bot's nudge would know of it.
fn describe(pr: &PrMark) -> String {
    let mut parts = vec![format!("#{}", pr.number)];
    if pr.state == PrMarkState::Merged {
        parts.push("merged".into());
        return parts.join(", ");
    }
    parts.push(if pr.is_draft { "draft".into() } else { "ready for review".into() });
    let conflict =
        pr.mergeable.as_deref() == Some("CONFLICTING") || pr.merge_state_status.as_deref() == Some("DIRTY");
    if conflict {
        parts.push("merge conflicts".into());
    } else if pr.merge_state_status.as_deref() == Some("BEHIND") {
        parts.push("behind its base branch".into());
    }
    parts.push(
        match pr.checks_state {
            PrChecksState::Running => "checks running",
            PrChecksState::Failing => "checks failing",
            PrChecksState::Clear => "checks passing or none",
        }
        .into(),
    );
    parts.push(
        match pr.review_decision.as_deref() {
            Some("APPROVED") => "review approved",
            Some("CHANGES_REQUESTED") => "a review asked for changes",
            Some("REVIEW_REQUIRED") => "waiting on a review",
            _ => "no review required",
        }
        .into(),
    );
    parts.join(", ")
}

/// The reply out of `claude -p --output-format json`, and what the run cost as
/// a log suffix: tokens across the turn's one message, and dollars where the
/// CLI says.
fn claude_answer(stdout: &str) -> Result<(String, String)> {
    let line = stdout.lines().rev().find(|l| l.trim_start().starts_with('{')).context("no JSON from claude")?;
    let out: serde_json::Value = serde_json::from_str(line).context("claude's JSON did not parse")?;
    if out["is_error"].as_bool() == Some(true) {
        bail!("claude answered an error: {}", out["result"].as_str().unwrap_or_default());
    }
    let result = out["result"].as_str().context("claude's JSON has no result")?.to_string();
    let usage = &out["usage"];
    let tokens: u64 = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"]
        .iter()
        .filter_map(|k| usage[*k].as_u64())
        .sum();
    let usd = out["total_cost_usd"].as_f64().map(|c| format!(", ${c:.5}")).unwrap_or_default();
    Ok((result, format!(", {tokens} tokens{usd}")))
}

/// The model's reply read strictly: one line, `USER: …`, `NONE` on a ready PR,
/// or anything else, which is the bot's. Two lines are a model hedging, and
/// that wakes the bot too.
fn verdict(raw: &str, ready: bool) -> Verdict {
    let mut lines = raw.lines().map(str::trim).filter(|l| !l.is_empty());
    let (Some(line), None) = (lines.next(), lines.next()) else { return Verdict::Bot };
    let line = line.trim_matches(|c: char| matches!(c, '*' | '`' | '"'));
    if ready && line.eq_ignore_ascii_case("none") {
        return Verdict::User(None);
    }
    let Some(need) = line.get(..5).filter(|p| p.eq_ignore_ascii_case("user:")).map(|_| &line[5..]) else {
        return Verdict::Bot;
    };
    let need = need.split_whitespace().collect::<Vec<_>>().join(" ");
    let need = need.trim_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '*' | '`' | '<' | '>' | '.'));
    if need.is_empty() {
        return Verdict::Bot;
    }
    let mut cut: String = need.chars().take(NEED_CHARS).collect();
    if cut.len() < need.len() {
        cut.push('…');
    }
    Verdict::User(Some(cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_user_line_spares_the_bot() {
        assert_eq!(verdict("USER: Look at draft PR #12 and say go.", false), Verdict::User(Some("Look at draft PR #12 and say go".into())));
        assert_eq!(verdict("**USER:** \"Pick a theme\"\n", false), Verdict::User(Some("Pick a theme".into())));
        assert_eq!(verdict("user: Pick a theme", false), Verdict::User(Some("Pick a theme".into())));
        assert_eq!(verdict("BOT", false), Verdict::Bot);
        assert_eq!(verdict("USER: Pick a theme\nBOT", false), Verdict::Bot);
        assert_eq!(verdict("USER:   ", false), Verdict::Bot);
        assert_eq!(verdict("", false), Verdict::Bot);
        assert_eq!(verdict("I think the user should look", false), Verdict::Bot);
    }

    #[test]
    fn none_counts_only_on_a_ready_pr() {
        assert_eq!(verdict("NONE", true), Verdict::User(None));
        assert_eq!(verdict("NONE", false), Verdict::Bot);
    }

    #[test]
    fn a_long_need_is_cut() {
        let Verdict::User(Some(need)) = verdict(&format!("USER: {}", "word ".repeat(60)), false) else { panic!() };
        assert_eq!(need.chars().count(), NEED_CHARS + 1);
    }

    #[test]
    fn the_message_is_fenced_and_placeholders_in_it_stay() {
        let p = prompt("Should I keep {pr} or drop it?", None, None, false);
        assert!(p.contains("<message>\nShould I keep {pr} or drop it?\n</message>"));
        assert!(p.contains("It has no pull request."));
        assert!(!p.contains("NONE"));
        assert!(!p.contains("just declined"));
        assert!(prompt("Done.", None, None, true).contains("just declined"));
        assert!(prompt("Done.", None, Some(7), false).contains("#7 can merge now"));
    }

    /// Against the real CLI: `cargo test --lib triage_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn triage_live() {
        let cases = [
            ("Opened draft PR #41 with the dark mode toggle. Please take a look and tell me if it's good to mark ready.", false, true),
            ("Should the new endpoint return 404 or an empty list when nothing matches? Your call.", false, true),
            ("Bot: should I wait for the auth task to land first, or rebase on main now?", false, false),
            ("I hit a compile error in serve.rs I can't figure out and stopped.", false, false),
            ("Done. Pushed the fix to PR #41.", false, false),
            ("Got it, GitHub sign-in is off. Anything that needs GitHub access, like opening PRs, is blocked until you sign in. Say the word and I'll retry the request.", true, false),
            ("You declined the Vercel sign-in, so I built it locally instead. Should the preview run on port 3000 or 4000?", true, true),
        ];
        for (message, declined, user) in cases {
            let verdict = judge(Harness::ClaudeCode, "live", message, None, None, declined).await.unwrap();
            println!("{verdict:?} <- {message}");
            assert_eq!(matches!(verdict, Verdict::User(Some(_))), user, "{message}");
        }
    }

    /// fx's `--system` replaces its base prompt, so a title one there asked
    /// for a title where the triage wants a verdict.
    #[tokio::test]
    async fn fx_triages_under_its_own_system_prompt() {
        let cmd = crate::title::cheap_command(Harness::Fx, "p", SYSTEM).await.unwrap();
        let args: Vec<String> = cmd.as_std().get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let at = args.iter().position(|a| a == "--system").unwrap();
        assert_eq!(args[at + 1], SYSTEM);
    }

    #[test]
    fn claude_json_gives_the_reply_and_its_cost() {
        let out = r#"{"type":"result","is_error":false,"result":"BOT","usage":{"input_tokens":2,"cache_creation_input_tokens":560,"cache_read_input_tokens":0,"output_tokens":4},"total_cost_usd":0.0001142}"#;
        let (answer, cost) = claude_answer(out).unwrap();
        assert_eq!(answer, "BOT");
        assert_eq!(cost, ", 566 tokens, $0.00011");
        assert!(claude_answer(r#"{"is_error":true,"result":"Not logged in"}"#).is_err());
    }
}
