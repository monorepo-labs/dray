//! The line a task mending its pull request draws (`fixLine` in
//! `lib/stalled.ts`), off the asks `bot-cards` records.

use serde_json::Value;
use ui_base::dray_core::github::PrMark;
use ui_prs::{PrStatus, pr_status};

/// What a task may be asked to mend: the name `ade.fixAsks` files it under, and
/// what the task says while it does.
const FIXES: [(PrStatus, &str, &str); 4] = [
    (PrStatus::Conflict, "conflict", "Fixing merge conflicts"),
    (PrStatus::ChecksFailing, "checksFailing", "Fixing failing checks"),
    (PrStatus::Behind, "behind", "Updating from base"),
    (PrStatus::ChangesRequested, "changesRequested", "Addressing review"),
];

/// "Fixing merge conflicts · 3m", timed from when the task was asked. Nothing
/// once the PR has moved on. `ask` is one entry of `ade.fixAsks`.
pub fn fix_line(ask: Option<&Value>, pr: Option<&PrMark>, now: i64) -> Option<String> {
    let (ask, pr) = (ask?, pr?);
    let (asked, _, fixing) = FIXES.into_iter().find(|(_, key, _)| ask["status"] == *key)?;
    // A draft waits on the reader's look, so its red checks are no fix.
    let at = match pr_status(pr) {
        PrStatus::ChecksFailing if pr.is_draft => PrStatus::Draft,
        at => at,
    };
    let held = at == asked || at == PrStatus::Unknown;
    let same = ask["pr"].as_u64() == Some(pr.number);
    (same && held).then(|| format!("{} · {}", fixing, age(ask["at"].as_i64().unwrap_or(now), now)))
}

/// "45m", "2h", "3d": the time since, as an inbox row says it.
fn age(at: i64, now: i64) -> String {
    let minutes = (now - at).div_euclid(60_000).max(1);
    match minutes {
        ..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

/// An open mark nothing stands in the way of, with `more` over it.
#[cfg(test)]
pub fn fixture(number: u64, more: Value) -> PrMark {
    let mut mark = serde_json::json!({
        "number": number, "url": format!("https://github.com/o/r/pull/{number}"), "headRefName": "b",
        "isDraft": false, "state": "OPEN", "checksState": "CLEAR",
        "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "reviewDecision": null,
    });
    if let (Some(mark), Value::Object(more)) = (mark.as_object_mut(), more) {
        mark.extend(more);
    }
    serde_json::from_value(mark).expect("a mark")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const T0: i64 = 1_794_477_600_000;

    #[test]
    fn says_what_a_task_is_fixing_and_for_how_long() {
        let min = 60_000;
        let ask = json!({ "pr": 908, "status": "conflict", "at": T0 });
        let conflicting = fixture(908, json!({ "mergeable": "CONFLICTING" }));
        let line = |pr: &PrMark, now| fix_line(Some(&ask), Some(pr), now);
        assert_eq!(
            line(&conflicting, T0 + 3 * min).as_deref(),
            Some("Fixing merge conflicts · 3m")
        );
        assert_eq!(
            line(&conflicting, T0 + 10_000).as_deref(),
            Some("Fixing merge conflicts · 1m")
        );
        // GitHub recomputing after the task's push holds the line.
        let unknown = fixture(908, json!({ "mergeable": "UNKNOWN" }));
        assert_eq!(line(&unknown, T0 + min).as_deref(), Some("Fixing merge conflicts · 1m"));
        for moved in [
            fixture(908, json!({})),
            fixture(908, json!({ "state": "MERGED" })),
            fixture(908, json!({ "checksState": "FAILING" })),
            fixture(909, json!({ "mergeable": "CONFLICTING" })),
        ] {
            assert_eq!(line(&moved, T0), None);
        }
        assert_eq!(fix_line(None, Some(&conflicting), T0), None);
        assert_eq!(fix_line(Some(&ask), None, T0), None);

        let red = json!({ "pr": 908, "status": "checksFailing", "at": T0 });
        let on = |more, now| fix_line(Some(&red), Some(&fixture(908, more)), now);
        assert_eq!(
            on(json!({ "checksState": "FAILING" }), T0 + 12 * min).as_deref(),
            Some("Fixing failing checks · 12m")
        );
        assert_eq!(on(json!({ "checksState": "RUNNING" }), T0), None);
        // A draft's red checks are no fix.
        assert_eq!(on(json!({ "checksState": "FAILING", "isDraft": true }), T0), None);
    }

    #[test]
    fn says_its_age_the_way_an_inbox_row_does() {
        assert_eq!(age(T0, T0 + 45 * 60_000), "45m");
        assert_eq!(age(T0, T0 + 150 * 60_000), "2h");
        assert_eq!(age(T0, T0 + 50 * 3_600_000), "2d");
    }
}
