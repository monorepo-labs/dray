//! The weekly routine audit (#2356): once a week Dray asks each bot with
//! routines to look for runs it wastes, as a hidden prompt the way it asks for
//! a review.
//!
//! A routine is looked at only where it is new or changed since the bot's last
//! audit, or keeps waking for nothing. Each one's fingerprint is kept from the
//! audit's end, so a bot whose routines are all unchanged and healthy costs no
//! turn. The bot's reply draws, unlike a review's: it says in one line what it
//! fixed, or asks the user about a change to what they asked for.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use crate::{routines::Routine, sink::Sink};

/// How every audit opens, which is how its turn is known to be one.
pub const AUDIT: &str = "Routine audit:";
const PROMPT: &str = include_str!("audit_prompt.md");
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Replaces the week for a test, in seconds.
const EVERY_ENV: &str = "DRAY_ROUTINE_AUDIT_SECS";
/// Runs in a row finding nothing before an unchanged routine is looked at
/// again: a daily one quiet all week.
const QUIET_RUNS: u32 = 5;

/// One bot's audits: when the last one was, and each routine as it stood
/// at its end.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    /// RFC3339. Set when an audit is sent or found nothing to send, and at
    /// first sight, so a server meeting a bot starts its week rather than
    /// auditing every bot at once on upgrade.
    at: String,
    #[serde(default)]
    routines: HashMap<String, Seen>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Seen {
    fingerprint: String,
    /// The routine's quiet streak when the bot last looked at it.
    #[serde(default)]
    quiet: u32,
}

/// What an audit in flight showed its bot, by bot id: the routines it named,
/// by the fingerprint they were sent with, and every routine the bot had then.
/// In memory: an audit cut off by a restart saves nothing and is asked again.
#[derive(Debug, Default)]
struct Sent {
    named: HashMap<String, String>,
    existed: HashSet<String>,
}

static SENT: LazyLock<std::sync::Mutex<HashMap<String, Sent>>> = LazyLock::new(Default::default);

/// `routine-audits.json` is rewritten whole, by the pass and an audit's end.
static LOCK: Mutex<()> = Mutex::const_new(());

async fn edit<T>(f: impl FnOnce(&mut HashMap<String, Record>) -> T) -> Result<T> {
    let _guard = LOCK.lock().await;
    let path = crate::store::get_home_app_dir().await?.join("routine-audits.json");
    let mut records: HashMap<String, Record> = crate::store::read_json(&path).await?;
    let out = f(&mut records);
    crate::store::write_atomic(&path, serde_json::to_string_pretty(&records)?).await?;
    Ok(out)
}

fn every() -> Duration {
    std::env::var(EVERY_ENV).ok().and_then(|v| v.trim().parse::<u64>().ok()).map_or(WEEK, Duration::from_secs)
}

/// What the bot set a routine to do. Run times, results and the check's last
/// output are left out: they move on every run.
fn fingerprint(r: &Routine) -> String {
    let schedule = serde_json::to_string(&r.schedule).unwrap_or_default();
    let text = [r.name.as_str(), r.prompt.as_str(), schedule.as_str(), r.check.as_deref().unwrap_or(""), if r.paused { "paused" } else { "" }]
        .join("\0");
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Why the audit looks at `r`, or `None` where it is skipped. A quiet routine
/// the bot kept is asked about again only once its streak has doubled, so one
/// watching for something rare costs a turn ever more seldom.
fn reason(r: &Routine, seen: Option<&Seen>) -> Option<String> {
    let Some(seen) = seen else { return Some("new since your last audit".into()) };
    if seen.fingerprint != fingerprint(r) {
        return Some("changed since your last audit".into());
    }
    // Shorter than when last looked at: the streak broke and started again.
    let kept = if r.quiet_runs >= seen.quiet { seen.quiet } else { 0 };
    (r.quiet_runs >= QUIET_RUNS && r.quiet_runs >= kept.saturating_mul(2))
        .then(|| format!("its last {} runs found nothing", r.quiet_runs))
}

/// The prompt for routines `looks`, each with why it is looked at and all it
/// is set to do: `routine ls` prints no prompt, and a bot shown only names
/// asked the user what its own routine watched.
fn prompt(looks: &[(&Routine, String)]) -> String {
    let list: Vec<String> = looks.iter().map(|(r, why)| describe(r, why)).collect();
    super::fill(PROMPT, &[("routines", &list.join("\n\n"))]).trim_end().to_string()
}

fn describe(r: &Routine, why: &str) -> String {
    let mut runs = r.schedule.describe();
    if r.paused {
        runs.push_str(", paused");
    }
    let check = r.check.as_deref().map_or("no check".to_string(), |c| format!("check `{c}`"));
    let last = r.last_result.as_ref().map_or("never run".to_string(), |l| match &l.text {
        Some(text) => format!("last run {}: {text}", l.outcome),
        None => format!("last run {}", l.outcome),
    });
    let job = r.prompt.trim().replace('\n', "\n  > ");
    format!("- \"{}\" ({}), {why}. {runs}, {check}, {last}. Its job:\n  > {job}", r.name, r.id)
}

fn is_due(record: &Record, now: DateTime<Utc>, every: Duration) -> bool {
    let Ok(at) = DateTime::parse_from_rfc3339(&record.at) else { return true };
    (now - at.with_timezone(&Utc)).to_std().is_ok_and(|since| since >= every)
}

/// Audits every bot here on a timer, for the life of the server.
pub async fn run(sink: Sink) {
    loop {
        tokio::time::sleep((every() / 4).clamp(Duration::from_secs(5), Duration::from_secs(60 * 60))).await;
        if let Err(e) = pass(&sink).await {
            eprintln!("[routine audit] {e:#}");
        }
    }
}

async fn pass(sink: &Sink) -> Result<()> {
    let bots = super::bots_here().await;
    let routines = crate::routines::list(None).await?;
    let (now, every) = (Utc::now(), every());
    // Judged under the lock; sent outside it, since a send can wait on a turn.
    let owed = edit(|records| {
        records.retain(|id, _| routines.iter().any(|r| &r.bot_id == id) && bots.iter().any(|b| &b.id == id));
        let mut owed = Vec::new();
        for bot in &bots {
            let mine: Vec<&Routine> = routines.iter().filter(|r| r.bot_id == bot.id).collect();
            if mine.is_empty() {
                continue;
            }
            let Some(record) = records.get_mut(&bot.id) else {
                records.insert(bot.id.clone(), Record { at: now.to_rfc3339(), routines: HashMap::new() });
                continue;
            };
            if !is_due(record, now, every) {
                continue;
            }
            let looks: Vec<(&Routine, String)> =
                mine.iter().filter_map(|r| reason(r, record.routines.get(&r.id)).map(|why| (*r, why))).collect();
            if looks.is_empty() {
                eprintln!("[routine audit {}] {} routines unchanged and healthy: no turn", bot.name, mine.len());
                record.at = now.to_rfc3339();
                continue;
            }
            let names: Vec<&str> = looks.iter().map(|(r, _)| r.name.as_str()).collect();
            let said = format!("looking at {}; {} skipped", names.join(", "), mine.len() - looks.len());
            let sent = Sent {
                named: looks.iter().map(|(r, _)| (r.id.clone(), fingerprint(r))).collect(),
                existed: mine.iter().map(|r| r.id.clone()).collect(),
            };
            owed.push((bot.clone(), prompt(&looks), said, sent));
        }
        owed
    })
    .await?;

    let live = crate::serve::live_flags();
    for (bot, prompt, said, sent) in owed {
        let Some(chat) = super::chat_of(&bot).await else { continue };
        let id = &chat.session_id;
        // Never mid-turn, ahead of a queued message or under a card: the next
        // tick tries again.
        if chat.archived
            || live.queued.contains(id)
            || live.asking.contains(id)
            || crate::session::manager().turn_in_flight(id).await
        {
            continue;
        }
        // Held before the send, since a quick turn can end before it returns.
        SENT.lock().unwrap().insert(bot.id.clone(), sent);
        if let Err(e) = crate::orchestration::send_review(id.clone(), prompt, sink.clone()).await {
            SENT.lock().unwrap().remove(&bot.id);
            return Err(e);
        }
        eprintln!("[routine audit {}] {said}", bot.name);
        edit(|records| {
            if let Some(record) = records.get_mut(&bot.id) {
                record.at = now.to_rfc3339();
            }
        })
        .await?;
    }
    Ok(())
}

/// An audit's turn ended well in the chat at `cwd`: the routines it named, and
/// any the bot made during it, are taken as looked at, so next week skips them.
pub async fn settle(cwd: &str) {
    let Some(bot) = super::bot_at(cwd).await else { return };
    let Some(sent) = SENT.lock().unwrap().remove(&bot.id) else { return };
    let mine = match crate::routines::list(Some(&bot.id)).await {
        Ok(mine) => mine,
        Err(e) => return eprintln!("[routine audit {}] {e:#}", bot.name),
    };
    let saved = edit(|records| {
        let record = records.entry(bot.id.clone()).or_insert_with(|| Record { at: Utc::now().to_rfc3339(), ..Default::default() });
        settled(&mut record.routines, &sent, &mine)
    })
    .await;
    match saved {
        Ok(n) => eprintln!("[routine audit {}] done; {n} routines marked looked at", bot.name),
        Err(e) => eprintln!("[routine audit {}] {e:#}", bot.name),
    }
}

/// Records what an audit looked at, answering how many. A routine it skipped
/// keeps its old record: taking its quiet streak now would raise the bar it is
/// judged against each week without the bot ever seeing it. One named and
/// edited in place during the turn keeps the fingerprint it was sent with, so
/// an edit nobody showed the bot is looked at next time. One made during the
/// turn is the bot's own fix, since only `dray bot routine add` makes one.
fn settled(seen: &mut HashMap<String, Seen>, sent: &Sent, now: &[Routine]) -> usize {
    seen.retain(|id, _| now.iter().any(|r| &r.id == id));
    let mut marked = 0;
    for r in now {
        let fingerprint = match sent.named.get(&r.id) {
            Some(as_sent) => as_sent.clone(),
            None if !sent.existed.contains(&r.id) => fingerprint(r),
            None => continue,
        };
        seen.insert(r.id.clone(), Seen { fingerprint, quiet: r.quiet_runs });
        marked += 1;
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routines::Schedule;

    fn routine(name: &str, check: Option<&str>, quiet: u32) -> Routine {
        serde_json::from_value(serde_json::json!({
            "id": format!("id-{name}"), "botId": "b", "name": name, "prompt": "look", "created": "",
            "schedule": { "everyMinutes": 60 }, "check": check, "quietRuns": quiet,
        }))
        .unwrap()
    }

    fn seen(r: &Routine, quiet: u32) -> Seen {
        Seen { fingerprint: fingerprint(r), quiet }
    }

    #[test]
    fn new_and_changed_routines_are_looked_at() {
        let r = routine("PR watch", None, 0);
        assert_eq!(reason(&r, None).as_deref(), Some("new since your last audit"));
        let before = seen(&r, 0);
        let mut moved = r.clone();
        moved.schedule = Schedule { every_minutes: Some(120), ..Default::default() };
        assert_eq!(reason(&moved, Some(&before)).as_deref(), Some("changed since your last audit"));
        let mut paused = r.clone();
        paused.paused = true;
        assert!(reason(&paused, Some(&before)).is_some(), "pausing is a change");
    }

    #[test]
    fn unchanged_healthy_routines_are_skipped() {
        let r = routine("Digest", Some("gh pr list"), QUIET_RUNS - 1);
        assert_eq!(reason(&r, Some(&seen(&r, 0))), None);
        let mut ran = r.clone();
        ran.next_run = Some("2026-12-20T09:00:00Z".into());
        ran.check_hash = Some("abc".into());
        assert_eq!(reason(&ran, Some(&seen(&r, 0))), None, "run times and check output are no change");
    }

    #[test]
    fn a_quiet_routine_is_asked_again_once_its_streak_doubles() {
        let r = routine("CI", Some("true"), QUIET_RUNS);
        assert_eq!(reason(&r, Some(&seen(&r, 0))).as_deref(), Some("its last 5 runs found nothing"));
        // Kept at 6 quiet runs: not again until 12.
        let kept = seen(&r, 6);
        assert_eq!(reason(&routine("CI", Some("true"), 11), Some(&kept)), None);
        assert!(reason(&routine("CI", Some("true"), 12), Some(&kept)).is_some());
        // A streak shorter than the one kept broke and started over.
        assert!(reason(&routine("CI", Some("true"), 5), Some(&kept)).is_some());
    }

    #[test]
    fn prompt_names_each_routine_and_why() {
        let r = routine("PR watch", None, 0);
        let text = prompt(&[(&r, "new since your last audit".into())]);
        assert!(text.starts_with(AUDIT));
        assert!(text.contains("- \"PR watch\" (id-PR watch), new since your last audit. Every 1h, no check, never run. Its job:\n  > look"));
        assert!(!text.contains("{routines}"));
    }

    #[test]
    fn an_audit_marks_only_what_it_showed_and_what_the_bot_made() {
        let shown = routine("Flag watch", None, 0);
        let skipped = routine("Digest", Some("gh pr list"), 4);
        let mut seen = HashMap::from([(skipped.id.clone(), seen(&skipped, 0))]);
        let sent = Sent {
            named: HashMap::from([(shown.id.clone(), fingerprint(&shown))]),
            existed: HashSet::from([shown.id.clone(), skipped.id.clone()]),
        };
        // The bot replaced Flag watch with a checked copy; Digest ran on.
        let made = routine("Flag watch 2", Some("test -f flag"), 0);
        let mut skipped_now = skipped.clone();
        skipped_now.quiet_runs = 7;
        assert_eq!(settled(&mut seen, &sent, &[skipped_now.clone(), made.clone()]), 1);
        assert_eq!(seen.get(&made.id), Some(&Seen { fingerprint: fingerprint(&made), quiet: 0 }));
        assert_eq!(seen.get(&skipped.id), Some(&Seen { fingerprint: fingerprint(&skipped), quiet: 0 }), "skipped, untouched");
        assert!(!seen.contains_key(&shown.id), "removed");
        assert!(reason(&skipped_now, seen.get(&skipped.id)).is_some(), "its quiet streak still counts from 0");
    }

    #[test]
    fn a_shown_routine_edited_mid_audit_is_looked_at_again() {
        let shown = routine("CI", None, 0);
        let sent = Sent {
            named: HashMap::from([(shown.id.clone(), fingerprint(&shown))]),
            existed: HashSet::from([shown.id.clone()]),
        };
        let mut edited = shown.clone();
        edited.prompt = "something else".into();
        let mut seen = HashMap::new();
        settled(&mut seen, &sent, &[edited.clone()]);
        assert_eq!(reason(&edited, seen.get(&edited.id)).as_deref(), Some("changed since your last audit"));
    }

    #[test]
    fn due_a_week_after_the_last() {
        let now = Utc::now();
        let record = |ago: i64| Record { at: (now - chrono::Duration::days(ago)).to_rfc3339(), ..Default::default() };
        assert!(!is_due(&record(6), now, WEEK));
        assert!(is_due(&record(7), now, WEEK));
        assert!(is_due(&Record::default(), now, WEEK), "an unreadable time is due");
    }
}
