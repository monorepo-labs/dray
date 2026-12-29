//! When a reader who skipped sign-in must do it after all (`lib/signInGate.ts`,
//! `lib/signInNudge.ts`).

use chrono::{Local, TimeZone};
use serde_json::{Value, json};
use ui_base::Prefs;

/// Days of use before a reader who skipped sign-in is asked once more.
const NUDGE_DAYS: u64 = 3;

/// Set once the reader skips sign-in, so later launches open on the app. Kept
/// until they sign in, so signing out asks again.
pub const SKIPPED: &str = "dray.signInSkipped";
const USE_DAYS: &str = "dray.useDays";
/// Set once any task's PR reads merged, however it was merged.
const PR_MERGED: &str = "dray.taskPrMerged";
/// Set once a skipped reader's use made sign-in due. Kept after a sign-in, so
/// signing out later doesn't bring Skip back.
const REQUIRED: &str = "dray.signInRequired";

/// Whether the flag is set. They are `"1"`, as the React app stores them.
pub fn is_set(prefs: &Prefs, key: &str) -> bool {
    prefs.str(key) == Some("1")
}

/// Counts the day `now` falls on as a day of use.
pub fn note_use_day(prefs: &mut Prefs, now: i64) {
    let today = Local
        .timestamp_millis_opt(now)
        .single()
        .map_or_else(String::new, |t| t.format("%Y-%m-%d").to_string());
    if let Some(next) = count_use_day(prefs.str(USE_DAYS), &today) {
        prefs.set(USE_DAYS, next);
    }
}

/// Whether a task's PR has ever read merged.
pub fn pr_merged(prefs: &Prefs) -> bool {
    is_set(prefs, PR_MERGED)
}

/// Notes that a task's PR merged.
pub fn note_pr_merged(prefs: &mut Prefs) {
    prefs.set(PR_MERGED, "1");
}

/// Whether sign-in is required: already, or due now, which records it.
pub fn required(prefs: &mut Prefs) -> bool {
    if is_set(prefs, REQUIRED) {
        return true;
    }
    let due = nudge_due(
        is_set(prefs, SKIPPED),
        use_days(prefs.str(USE_DAYS)),
        is_set(prefs, PR_MERGED),
    );
    if due {
        prefs.set(REQUIRED, "1");
    }
    due
}

/// Days of use are kept as `{ n, last }`: a day counts once, however many
/// launches and focuses it holds. The next value to store, or `None` where
/// `today` was already counted.
fn count_use_day(stored: Option<&str>, today: &str) -> Option<String> {
    let (n, last) = read_days(stored);
    (last != today).then(|| json!({ "n": n + 1, "last": today }).to_string())
}

fn use_days(stored: Option<&str>) -> u64 {
    read_days(stored).0
}

/// A mangled value starts the count again rather than stopping it.
fn read_days(stored: Option<&str>) -> (u64, String) {
    let read: Value = stored.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    (
        read["n"].as_u64().unwrap_or(0),
        read["last"].as_str().unwrap_or_default().into(),
    )
}

/// Only once they have seen Dray do real work: a few days of use and a task's PR merged.
fn nudge_due(skipped: bool, days: u64, merged: bool) -> bool {
    skipped && merged && days >= NUDGE_DAYS
}

/// Sign-in errors a reader can't fix by trying again, which let them past a
/// gate with no Skip: anything bar their own cancel or a browser left idle.
pub fn blocks_sign_in(error: Option<&str>) -> bool {
    error.is_some_and(|e| e != "cancelled" && e != "timed_out")
}

/// `signInGate.test.ts`, case for case. "gatesSignIn" is beside its function, in `ui_base::sign_in`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_a_first_day() {
        assert_eq!(use_days(count_use_day(None, "2026-11-26").as_deref()), 1);
    }

    #[test]
    fn counts_a_day_once_however_often_it_is_noted() {
        let first = count_use_day(None, "2026-11-26");
        assert_eq!(count_use_day(first.as_deref(), "2026-11-26"), None);
    }

    #[test]
    fn counts_days_of_use_not_days_passed() {
        let stored = count_use_day(None, "2026-11-01");
        let stored = count_use_day(stored.as_deref(), "2026-11-20");
        assert_eq!(use_days(stored.as_deref()), 2);
    }

    #[test]
    fn starts_again_from_a_mangled_value() {
        assert_eq!(use_days(count_use_day(Some("{oops"), "2026-11-26").as_deref()), 1);
        assert_eq!(use_days(Some("{oops")), 0);
    }

    #[test]
    fn asks_a_reader_who_skipped_after_three_days_and_a_merged_pr() {
        assert!(nudge_due(true, 3, true));
    }

    #[test]
    fn waits_for_both_the_days_and_the_merge() {
        assert!(!nudge_due(true, 2, true));
        assert!(!nudge_due(true, 3, false));
    }

    #[test]
    fn never_asks_a_reader_who_did_not_skip() {
        assert!(!nudge_due(false, 3, true));
    }

    #[test]
    fn lets_a_reader_past_on_a_failure_trying_again_cant_fix() {
        assert!(blocks_sign_in(Some("offline")));
        assert!(blocks_sign_in(Some("Couldn't reach drayhq.com")));
    }

    #[test]
    fn keeps_the_gate_shut_on_their_own_cancel_or_an_idle_browser() {
        assert!(!blocks_sign_in(Some("cancelled")));
        assert!(!blocks_sign_in(Some("timed_out")));
        assert!(!blocks_sign_in(None));
    }
}
