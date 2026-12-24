//! The sentences a row says, and the checks behind them.

use std::cmp::Ordering;

use crate::model::{AgentRun, BoatPhase, LOCAL, Outcome, ServerInfo, Stage, Status};
use crate::orgs::reason_of;

/// The CLI release that first updated its own agents (`SINCE.agentUpkeep`).
pub const AGENT_UPKEEP: &str = "0.35.4";

pub const fn stage_label(stage: Stage) -> &'static str {
    match stage {
        Stage::Connecting => "Connecting…",
        Stage::Finding => "Finding the server…",
        Stage::Starting => "Starting the server…",
    }
}

/// What follows how a server connects, and whether it is a failure. Never "On"
/// or "Off": the switch says that.
pub fn state_of(server: &ServerInfo, now: i64) -> Option<(String, bool)> {
    if !server.on {
        return None;
    }
    let plain = |s: String| Some((s, false));
    let boat = server.boat.as_ref();
    match boat.map(|b| b.phase) {
        Some(BoatPhase::Resuming) => return plain("Resuming… This can take a few minutes.".into()),
        Some(BoatPhase::Stopped) => {
            return plain(match boat.and_then(|b| b.note.as_deref()).filter(|n| !n.is_empty()) {
                Some(note) => format!("Stopped · {note}"),
                None => "Stopped".into(),
            });
        }
        _ => {}
    }
    if let Some(at) = boat.filter(|b| b.warning).and_then(|b| b.stops_at.as_deref()) {
        let left = (ui_base::store::time::millis(at) - now) as f64 / 60_000.0;
        return plain(format!("Stops in {} min", (left.ceil() as i64).max(1)));
    }
    match (server.status, server.stage) {
        (Status::Connecting, Some(stage)) => plain(stage_label(stage).into()),
        (Status::Disconnected, _) => {
            let note = boat.and_then(|b| b.note.clone());
            let why = note.or_else(|| server.error.as_deref().filter(|e| !e.is_empty()).map(reason_of));
            why.map(|why| (why, true))
        }
        _ => None,
    }
}

/// What Update agents did, as the row says it. A failure leads with why.
pub fn agent_runs_said(runs: &[AgentRun]) -> String {
    if runs.is_empty() {
        return "Up to date.".into();
    }
    let of = |outcome| runs.iter().filter(move |r| r.outcome == outcome);
    let failed = of(Outcome::Failed).map(|r| {
        format!(
            "{} failed: {}",
            r.label,
            r.error.as_deref().unwrap_or("no reason given")
        )
    });
    let updated = of(Outcome::Updated).map(|r| format!("{} {}", r.label, r.latest));
    let waiting = of(Outcome::Waiting).map(|r| format!("{} after its turn", r.label));
    failed.chain(updated).chain(waiting).collect::<Vec<_>>().join(" · ")
}

/// What Remove's question adds where tasks there still looked unfinished.
pub fn unfinished_warning(titles: &[String]) -> Option<String> {
    let count = match titles.len() {
        0 => return None,
        1 => "1 task".to_string(),
        n => format!("{n} tasks"),
    };
    let names = titles.iter().map(|t| format!("“{t}”")).collect::<Vec<_>>().join(", ");
    Some(format!(
        "{count} here last looked unfinished — running, waiting on you, or with an unmerged PR: {names}. \
         Removing clears them from this device; anything running keeps running there."
    ))
}

/// Whether a server says it runs a release older than `since`. One that has said none never is.
pub fn older_than(id: &str, release: Option<&str>, since: &str) -> bool {
    id != LOCAL
        && release
            .filter(|r| !r.is_empty())
            .is_some_and(|r| compare_versions(r, since) == Ordering::Less)
}

/// `compareVersions`: a pre-release sits below its release, its parts read as numbers.
fn compare_versions(a: &str, b: &str) -> Ordering {
    fn split(v: &str) -> ([u64; 3], &str) {
        let (core, pre) = v.split_once('-').unwrap_or((v, ""));
        let mut parts = core.split('.').map(|n| n.parse().unwrap_or(0));
        (std::array::from_fn(|_| parts.next().unwrap_or(0)), pre)
    }
    let ((ac, ap), (bc, bp)) = (split(a), split(b));
    ac.cmp(&bc).then_with(|| match (ap.is_empty(), bp.is_empty()) {
        (true, true) => Ordering::Equal,
        (false, true) => Ordering::Less,
        (true, false) => Ordering::Greater,
        _ => {
            let key = |v: &str| {
                v.split('.')
                    .map(|p| (p.parse::<u64>().ok(), p.to_string()))
                    .collect::<Vec<_>>()
            };
            key(ap).cmp(&key(bp))
        }
    })
}

/// `dray server tunnel on` prints the address and the token as one line, so a
/// paste of it is both. Anything else is an address alone.
pub fn split_connect_line(text: &str) -> (String, Option<String>) {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words[..] {
        [url, token] if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) => {
            (url.into(), Some(token.into()))
        }
        _ => (text.into(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Boat;

    fn run(label: &str, latest: &str, outcome: Outcome, error: Option<&str>) -> AgentRun {
        AgentRun {
            label: label.into(),
            latest: latest.into(),
            outcome,
            error: error.map(Into::into),
        }
    }

    #[test]
    fn says_it_looked_where_nothing_was_behind() {
        assert_eq!(agent_runs_said(&[]), "Up to date.");
    }

    #[test]
    fn leads_with_what_failed_and_why() {
        let runs = [
            run("Claude Code", "2.1.354", Outcome::Updated, None),
            run("pi", "1.9.0", Outcome::Waiting, None),
            run("Codex", "0.175.0", Outcome::Failed, Some("npm error EACCES")),
        ];
        assert_eq!(
            agent_runs_said(&runs),
            "Codex failed: npm error EACCES · Claude Code 2.1.354 · pi after its turn"
        );
    }

    #[test]
    fn holds_a_server_to_the_release_a_feature_shipped_in() {
        assert!(older_than("vps", Some("0.22.1"), "0.24.0"));
        assert!(!older_than("vps", Some("0.24.0"), "0.24.0"));
        assert!(!older_than("vps", Some("0.25.0-beta.1"), "0.24.0"));
        assert!(older_than("vps", Some("0.24.0-beta.2"), "0.24.0"));
        assert!(older_than("vps", Some("0.29.0"), "0.30.0"));
        assert!(!older_than("vps", Some("0.30.0"), "0.30.0"));
        assert!(older_than("vps", Some("0.35.3"), AGENT_UPKEEP));
        assert!(older_than("vps", Some("1.0.0-beta.2"), "1.0.0-beta.10"));
    }

    #[test]
    fn never_asks_a_server_that_has_said_no_release() {
        assert!(!older_than("vps", None, "0.24.0"));
        assert!(!older_than(LOCAL, Some("0.1.0"), "0.24.0"));
    }

    #[test]
    fn a_connect_line_is_an_address_and_a_token_and_anything_else_is_an_address() {
        let token = "ab12".repeat(16);
        let line = format!("  wss://x.relay.drayhq.com   {token}\n");
        assert_eq!(
            split_connect_line(&line),
            ("wss://x.relay.drayhq.com".into(), Some(token.clone()))
        );
        assert_eq!(split_connect_line("wss://x short"), ("wss://x short".into(), None));
        let more = format!("wss://x {token} more");
        assert_eq!(split_connect_line(&more), (more.clone(), None));
    }

    #[test]
    fn warns_only_where_tasks_looked_unfinished() {
        assert_eq!(unfinished_warning(&[]), None);
        let one = unfinished_warning(&["Fix login".into()]).unwrap();
        assert!(one.starts_with("1 task here last looked unfinished — running"), "{one}");
        let two = unfinished_warning(&["A".into(), "B".into()]).unwrap();
        assert!(two.contains("PR: “A”, “B”. Removing clears"), "{two}");
    }

    #[test]
    fn the_state_says_what_the_switch_leaves_unsaid() {
        let now = ui_base::fixture::NOW;
        let on = ServerInfo {
            on: true,
            status: Status::Connected,
            ..ServerInfo::default()
        };
        let boat = |boat| ServerInfo {
            boat: Some(boat),
            ..on.clone()
        };
        let said = |s: &ServerInfo| state_of(s, now).map(|s| s.0);
        assert_eq!(said(&on), None);
        assert_eq!(said(&ServerInfo::default()), None);
        let stopped = Boat {
            phase: BoatPhase::Stopped,
            note: Some("out of credit".into()),
            ..Boat::default()
        };
        assert_eq!(said(&boat(stopped)).unwrap(), "Stopped · out of credit");
        let stopping = Boat {
            warning: true,
            stops_at: Some("2026-01-01T12:07:30Z".into()),
            ..Boat::default()
        };
        assert_eq!(said(&boat(stopping)).unwrap(), "Stops in 8 min");
        let finding = ServerInfo {
            status: Status::Connecting,
            stage: Some(Stage::Finding),
            ..on.clone()
        };
        assert_eq!(said(&finding).unwrap(), "Finding the server…");
        let failed = ServerInfo {
            status: Status::Disconnected,
            error: Some("could not reach ws://10.0.0.4: refused".into()),
            ..on.clone()
        };
        assert_eq!(state_of(&failed, now), Some(("Not reachable".into(), true)));
    }
}
