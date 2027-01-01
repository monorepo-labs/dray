//! Everything in a turn that is neither a prompt, a reply nor a tool call: a
//! thought, a notice, a failure, and what the agent is doing now (`EventRow.tsx`).

use chrono::{DateTime, Local};
use rune::{Cursor, El, Span, TextStyle, Tx, col, rich, row, text};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::faces::{Orb, OrbState};
use ui_base::store::{Chat, time};
use ui_base::theme::{Theme, fade};
use ui_base::{Action, App, PanelTab, kit, opens, type_};
use ui_markdown::{Markdown, Paths};
use ui_turns::Event;

use crate::State;

/// A thought still being written shows this much of itself.
const PREVIEW: usize = 280;

/// "940", "12k", "1.5M".
fn compact(n: u64) -> String {
    let short = |n: f64, unit: &str| {
        let s = format!("{n:.1}");
        format!("{}{unit}", s.strip_suffix(".0").unwrap_or(&s))
    };
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => short(n as f64 / 1e3, "k"),
        _ => short(n as f64 / 1e6, "M"),
    }
}

/// When a limit lifts: "3:45 PM", "1:00 AM tomorrow", "9:00 AM on Jan 4".
fn reset_time(stamp: &str, now: i64) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(stamp).ok()?.with_timezone(&Local);
    let today = DateTime::from_timestamp_millis(now)?.with_timezone(&Local);
    let time = time::clock(at.naive_local());
    // Calendar days: 11pm to 1am is two hours, and still tomorrow.
    Some(match (at.date_naive() - today.date_naive()).num_days() {
        ..=0 => time,
        1 => format!("{time} tomorrow"),
        _ => format!("{time} on {}", time::day(at.date_naive())),
    })
}

/// `s` to `max` UTF-16 units, as JavaScript counts them.
fn truncate(s: &str, max: usize) -> String {
    if s.encode_utf16().count() <= max {
        return s.into();
    }
    let mut units = 0;
    let kept = s.chars().take_while(|c| {
        units += c.len_utf16();
        units <= max
    });
    format!("{}…", kept.collect::<String>())
}

/// The line a stretch of work folds behind.
pub fn fold(app: &App, key: &str, label: &str, open: bool) -> El {
    let look = app.look();
    let of = key.to_string();
    let words = kit::swept(text(label.to_string()))
        .font(TextStyle {
            features: "'tnum' 1",
            ..type_::CHAT
        })
        .color(look.c.muted_foreground);
    let e = row()
        .key(format!("{key}/fold"))
        .role("button")
        .label(label.to_string())
        .expanded(open)
        .hover_group_pointer()
        .click_slop(kit::STRAY)
        .w_full()
        .gap(8.0)
        .items_center()
        .child(words)
        .child(kit::fold_chevron(look, open))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.part_mut::<State>().fold(&of, !open);
            opens(app, tx);
        });
    kit::focus_ring(look, e)
}

/// "Thought", opening to what it was. `None` where the harness kept it to itself.
pub fn thought(app: &App, id: &str, said: &str, encrypted: bool, streaming: bool) -> Option<El> {
    let said = said.trim();
    if encrypted || said.is_empty() {
        return None;
    }
    let look = app.look();
    let c = &look.c;
    let open = app.part::<State>().is_some_and(|s| s.opened.contains(id));
    let long = !streaming || said.encode_utf16().count() > PREVIEW;
    let word = |s: &'static str| kit::swept(text(s)).font(type_::CHAT).color(c.muted_foreground);
    let head = row().key("head").self_start().gap(6.0).items_center();
    let head = if streaming {
        head.child(Orb::new(OrbState::Reasoning).el(look))
            .child(word("Thinking"))
    } else {
        head.child(word("Thought"))
    };
    let head = if long {
        let of = id.to_string();
        let head = head
            .role("button")
            .label(if streaming { "Thinking" } else { "Thought" })
            .expanded(open)
            .hover_group_pointer()
            .cursor(Cursor::Default)
            .click_slop(kit::STRAY)
            .child(kit::fold_chevron(look, open))
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.part_mut::<State>().toggle(&of);
                opens(app, tx);
            });
        kit::focus_ring(look, head)
    } else {
        head
    };
    let shown = match (open, streaming) {
        (true, _) => Some(said.to_string()),
        (false, true) => Some(truncate(said, PREVIEW)),
        (false, false) => None,
    };
    let body = shown.map(|s| {
        let leaning = Span::new(0, s.len()).italic();
        rich(s, vec![leaning])
            .font(type_::CHAT)
            .color(c.muted_foreground)
            .wrap_anywhere()
            .selectable(true)
            .mt(4.0)
    });
    Some(col().w_full().child(head).children(body))
}

/// What a line says, and how: red where the reader has to act, one line where
/// a cut tail costs nothing.
#[derive(Debug, PartialEq)]
struct Note {
    words: String,
    red: bool,
    wraps: bool,
}

fn note(payload: &P, now: i64) -> Option<Note> {
    let note = |words: String, red, wraps| Some(Note { words, red, wraps });
    match payload {
        P::Error { message, .. } => note(message.clone(), true, true),
        P::Notice { text, .. } => note(text.clone(), false, true),
        P::RateLimited {
            resets_at,
            using_overage,
            overage_disabled_reason,
            ..
        } => {
            let resets = resets_at.as_deref().and_then(|at| reset_time(at, now));
            let resets = resets.map(|at| format!(" Resets {at}.")).unwrap_or_default();
            if *using_overage {
                return note(
                    format!("Plan limit reached — now billed as usage.{resets}"),
                    false,
                    true,
                );
            }
            let off = match overage_disabled_reason.as_deref() {
                Some("org_level_disabled") => " Your organization has overage turned off.",
                _ => "",
            };
            note(format!("Usage limit reached.{resets}{off}"), true, true)
        }
        P::PermissionDenied { message, .. } => {
            let line = message.split('\n').next().unwrap_or_default();
            // Some harnesses open with the word already.
            let led = line
                .chars()
                .take(40)
                .collect::<String>()
                .to_lowercase()
                .contains("denied");
            note(
                if led {
                    line.into()
                } else {
                    format!("Permission denied. {line}")
                },
                false,
                false,
            )
        }
        _ => None,
    }
}

/// An event that says one thing in a line. `None` where it is not one of those.
pub fn line(app: &App, event: &Event) -> Option<El> {
    let c = &app.look().c;
    if let P::ContextCompacted {
        pre_tokens,
        post_tokens,
        aborted,
        ..
    } = &event.payload
    {
        if *aborted {
            return None;
        }
        let saved = pre_tokens
            .zip(*post_tokens)
            .and_then(|(pre, post)| pre.checked_sub(post));
        let saved = saved.filter(|n| *n > 0).map(|n| {
            kit::swept(text(format!("Saved {} tokens", compact(n))))
                .font(type_::CHAT)
                .color(c.muted_foreground)
                .truncate()
        });
        let head = kit::swept(text("Compacted"))
            .font(type_::CHAT)
            .color(fade(c.foreground, 0.8));
        return Some(row().w_full().gap(8.0).items_center().child(head).children(saved));
    }
    let Note { words, red, wraps } = note(&event.payload, app.now)?;
    let e = text(words)
        .font(type_::CHAT)
        .color(if red { c.destructive } else { c.muted_foreground })
        .selectable(true);
    Some(if wraps { e.wrap_anywhere() } else { e.truncate() })
}

/// Why a turn failed, in the harness's own words where it gave any.
pub fn failed(app: &App, completed: &Event) -> El {
    let why = match &completed.payload {
        P::TurnCompleted { final_text, .. } => final_text.as_deref().map(str::trim),
        _ => None,
    };
    let why = why.filter(|t| !t.is_empty()).unwrap_or("Turn failed");
    text(why.to_string())
        .font(type_::CHAT)
        .color(app.look().c.destructive)
        .wrap_anywhere()
        .selectable(true)
}

/// What the agent said in `session`, `streaming` while it still arrives: the
/// message `message`, drawn under `key`. It keeps its own drawing between frames.
pub fn reply(app: &App, session: &str, (key, message): (&str, &str), said: &str, streaming: bool) -> El {
    Markdown::new(key, said)
        .message(message)
        .paths(Paths::Found)
        .session(app, session)
        .streaming(streaming)
        .width(crate::column_width(app, session))
        .joined()
        .render(app)
}

/// The turning mark beside a lit word.
fn orb_line(look: &Theme, id: &str, state: OrbState, label: &str) -> El {
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(Orb::new(state).el(look))
        .child(kit::shimmer(look, id, label, type_::CHAT))
}

const WAITS: [&str; 4] = ["Working", "Cooking", "Brewing", "Thinking"];

/// The wait for the model, the one after `before` others in this chat. Which
/// it is picks the word, so it keeps it for as long as it lasts.
pub fn working(app: &App, id: &str, before: u64, tokens: u64) -> El {
    let look = app.look();
    let seed = id
        .bytes()
        .fold(before, |n, b| n.wrapping_mul(31).wrapping_add(b.into()));
    // Spread, so one wait after another doesn't read down the list.
    let word = WAITS[(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 62) as usize];
    let count = (tokens > 0).then(|| {
        text(format!("{} tokens", compact(tokens)))
            .font(TextStyle {
                features: "'tnum' 1",
                ..type_::CHAT
            })
            .color(fade(look.c.muted_foreground, 0.6))
    });
    orb_line(look, id, OrbState::Working, word).children(count)
}

pub fn compacting(app: &App, id: &str) -> El {
    orb_line(app.look(), id, OrbState::Compacting, "Compacting context")
}

/// Whether a compaction runs: the last word on one is that it started.
pub fn is_compacting(events: &[Event]) -> bool {
    let last = events.iter().rev().find_map(|e| match e.payload {
        P::ContextCompacted { .. } => Some(false),
        P::ContextCompactionStarted => Some(true),
        _ => None,
    });
    last.unwrap_or(false)
}

/// What a retry says, while one is the newest thing to happen. Nothing closes
/// one: anything after it is the proof the request went through.
pub fn retrying(chat: &Chat) -> Option<String> {
    if chat.moved_on {
        return None;
    }
    let P::ApiRetry {
        attempt,
        max_retries,
        status,
        reason,
        message,
    } = &chat.events.last()?.payload
    else {
        return None;
    };
    if let Some(message) = message.as_ref().filter(|m| !m.is_empty()) {
        return Some(message.clone());
    }
    let count = match (*attempt, *max_retries) {
        (n, max) if max > 0 => format!(" — attempt {n} of {max}"),
        (n, _) if n > 0 => format!(" — attempt {n}"),
        _ => String::new(),
    };
    let status = status.filter(|s| *s != 0).map(|s| s.to_string());
    let cause: Vec<_> = status
        .into_iter()
        .chain(reason.clone().filter(|r| !r.is_empty()))
        .collect();
    let cause = if cause.is_empty() {
        String::new()
    } else {
        format!(" ({})", cause.join(" "))
    };
    Some(format!("Retrying{count}{cause}"))
}

pub fn retry(app: &App, id: &str, label: &str) -> El {
    orb_line(app.look(), id, OrbState::Retrying, label)
}

/// What still runs behind the chat. A press shows it in the panel, under `tab`.
pub fn tasks(app: &App, id: &str, count: usize, tab: PanelTab) -> El {
    let look = app.look();
    let s = if count == 1 { "" } else { "s" };
    let e = orb_line(look, id, OrbState::Background, &format!("{count} Background Task{s}"))
        .key("tasks")
        .role("button")
        .label(format!("Show {count} background task{s} in the subagent panel"))
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Panel(Some(tab)), tx));
    kit::focus_ring(look, e)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};
    use ui_base::store::fixture::event_json;

    use super::*;

    fn log(payloads: &[Value]) -> Vec<Event> {
        let one = |(i, p): (usize, &Value)| {
            let e = event_json("s", &format!("e{i}"), i as u64, p.clone());
            serde_json::from_value(e).map(Arc::new).expect("an event")
        };
        payloads.iter().enumerate().map(one).collect()
    }

    fn chat(payloads: &[Value]) -> Chat {
        let mut chat = Chat::default();
        for (i, p) in payloads.iter().enumerate() {
            let e = event_json("s", &format!("e{i}"), i as u64, p.clone());
            chat.event(serde_json::from_value(e).expect("an event"));
        }
        chat
    }

    fn words(payload: Value) -> String {
        note(&log(&[payload])[0].payload, 0).expect("a note").words
    }

    #[test]
    fn tokens_read_short() {
        for (n, want) in [(940, "940"), (12_000, "12k"), (12_340, "12.3k"), (1_500_000, "1.5M")] {
            assert_eq!(compact(n), want);
        }
    }

    #[test]
    fn a_limit_says_the_day_only_past_today() {
        let at = |h: i64| (DateTime::UNIX_EPOCH + chrono::Duration::hours(24 * 400 + h)).with_timezone(&Local);
        let now = at(0).timestamp_millis();
        let said = |h| reset_time(&at(h).to_rfc3339(), now).unwrap();
        assert!(!said(0).contains(" on ") && !said(0).contains("tomorrow"));
        assert!(said(24).ends_with(" tomorrow"));
        assert!(said(72).contains(" on "));
        assert_eq!(reset_time("soon", now), None);
    }

    #[test]
    fn a_cut_never_splits_a_character() {
        assert_eq!(truncate("abcdef", 3), "abc…");
        assert_eq!(truncate("ab🙂cd", 3), "ab…");
        assert_eq!(truncate("ab", 3), "ab");
    }

    #[test]
    fn a_refusal_is_named_once() {
        let denied = |message: &str| json!({ "type": "permission_denied", "toolName": "Bash", "toolUseId": "t", "message": message });
        assert_eq!(
            words(denied("Not in this folder\nmore")),
            "Permission denied. Not in this folder"
        );
        assert_eq!(words(denied("Access denied by a hook")), "Access denied by a hook");
    }

    #[test]
    fn a_retry_shows_only_while_it_is_the_newest_event() {
        let retry =
            json!({ "type": "api_retry", "attempt": 2, "maxRetries": 10, "status": 529, "reason": "overloaded" });
        let said = json!({ "type": "assistant_text", "text": "hi" });
        assert_eq!(
            retrying(&chat(&[said.clone(), retry.clone()])).as_deref(),
            Some("Retrying — attempt 2 of 10 (529 overloaded)")
        );
        assert_eq!(retrying(&chat(&[retry.clone(), said])), None);
        let asked = json!({ "type": "model_request_started" });
        assert_eq!(retrying(&chat(&[retry, asked])), None, "the request went out again");
        let own = json!({ "type": "api_retry", "attempt": 0, "maxRetries": 0, "status": null, "reason": null, "message": "Gateway error" });
        assert_eq!(retrying(&chat(&[own])).as_deref(), Some("Gateway error"));
    }

    #[test]
    fn a_compaction_runs_until_its_boundary() {
        let started = json!({ "type": "context_compaction_started" });
        let done = json!({ "type": "context_compacted", "trigger": null, "preTokens": 9, "postTokens": 1, "durationMs": null, "aborted": false });
        assert!(is_compacting(&log(std::slice::from_ref(&started))));
        assert!(!is_compacting(&log(&[started, done])));
    }
}
