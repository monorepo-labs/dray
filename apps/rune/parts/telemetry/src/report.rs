//! What other parts ask to have counted, as the server's commands take it
//! (`lib/analytics.ts`).

use serde_json::{Map, Value, json};
use ui_base::{BrowserTarget, Detail, Outcome, Report};

use crate::Sent;

/// The command and arguments `report` goes as, or `None` for a failure already
/// reported this run: pressing a card again over the same one is one failure.
pub(crate) fn frame(report: &Report, sent: &mut Sent) -> Option<(&'static str, Value)> {
    Some(match report {
        // This process sends the Feed's itself.
        Report::FeedTurned(_) | Report::Feed(_) => return None,
        Report::Feature(name) => ("track_feature", json!({ "feature": name })),
        Report::BrowserOpen(target) => {
            let target = match target {
                BrowserTarget::Localhost => "localhost",
                BrowserTarget::Site => "site",
            };
            ("track_feature", json!({ "feature": "browser_open", "target": target }))
        }
        Report::GateShown(reason) => ("track_sign_in_gate", json!({ "step": "shown", "reason": reason })),
        Report::GateSkipped(reason) => ("track_sign_in_gate", json!({ "step": "skipped", "reason": reason })),
        Report::Onboarding(step, outcome, detail) => {
            let mut said = said(detail);
            let word = match outcome {
                Outcome::Shown => "shown",
                Outcome::Done => "done",
                Outcome::Failed { reason, error } => {
                    let key = format!("{step:?}/{:?}/{reason:?}/{error:?}", detail.harness);
                    if !sent.first(key) {
                        return None;
                    }
                    said.insert("reason".into(), json!(reason));
                    "failed"
                }
            };
            let detail = if said.is_empty() { Value::Null } else { said.into() };
            (
                "track_onboarding",
                json!({ "step": step, "outcome": word, "detail": detail }),
            )
        }
    })
}

fn said(detail: &Detail) -> Map<String, Value> {
    let Detail {
        harness,
        agents_installed,
        agents_signed_in,
        gh,
    } = detail;
    [
        ("harness", harness.map(|h| json!(h))),
        ("agentsInstalled", agents_installed.map(|n| json!(n))),
        ("agentsSignedIn", agents_signed_in.map(|n| json!(n))),
        ("gh", gh.map(|g| json!(g))),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key.to_string(), value?)))
    .collect()
}

#[cfg(test)]
mod tests {
    use dray_core::analytics::{GateReason, GhFound, OnboardingFailure, OnboardingStep};
    use dray_core::harness::Harness;

    use super::*;

    fn onboarding(step: OnboardingStep, outcome: Outcome, harness: Option<Harness>) -> Report {
        Report::Onboarding(
            step,
            outcome,
            Detail {
                harness,
                ..Detail::default()
            },
        )
    }

    fn failed(reason: OnboardingFailure, error: Option<&str>) -> Outcome {
        Outcome::Failed {
            reason,
            error: error.map(str::to_string),
        }
    }

    #[test]
    fn reports_a_failure_pressed_again_once_and_every_distinct_one() {
        use OnboardingFailure::{Error, NoInstaller};
        use OnboardingStep::{AgentInstall, GitInstall};
        let mut asked = vec![onboarding(GitInstall, failed(NoInstaller, None), None); 29];
        asked.push(onboarding(GitInstall, failed(Error, None), None));
        asked.push(onboarding(AgentInstall, failed(Error, None), Some(Harness::Pi)));
        asked.push(onboarding(AgentInstall, failed(Error, None), Some(Harness::Codex)));
        // Told apart by the error, which is never sent.
        for error in ["disk full", "disk full", "offline"] {
            asked.push(onboarding(AgentInstall, failed(Error, Some(error)), Some(Harness::Pi)));
        }
        asked.extend(vec![onboarding(GitInstall, Outcome::Shown, None); 2]);

        let mut sent = Sent::default();
        let args: Vec<_> = asked
            .iter()
            .filter_map(|r| frame(r, &mut sent))
            .map(|(cmd, args)| {
                assert_eq!(cmd, "track_onboarding");
                args
            })
            .collect();
        assert_eq!(
            args,
            [
                json!({ "step": "git_install", "outcome": "failed", "detail": { "reason": "no_installer" } }),
                json!({ "step": "git_install", "outcome": "failed", "detail": { "reason": "error" } }),
                json!({ "step": "agent_install", "outcome": "failed", "detail": { "harness": "pi", "reason": "error" } }),
                json!({ "step": "agent_install", "outcome": "failed", "detail": { "harness": "codex", "reason": "error" } }),
                json!({ "step": "agent_install", "outcome": "failed", "detail": { "harness": "pi", "reason": "error" } }),
                json!({ "step": "agent_install", "outcome": "failed", "detail": { "harness": "pi", "reason": "error" } }),
                json!({ "step": "git_install", "outcome": "shown", "detail": null }),
                json!({ "step": "git_install", "outcome": "shown", "detail": null }),
            ]
        );
    }

    /// A server too old for them would drop them unsaid.
    #[test]
    fn the_feeds_never_go_to_the_server() {
        use dray_core::analytics::{FeedCount, FeedKept};
        for what in [Report::FeedTurned(Some(FeedKept::Days)), Report::Feed(FeedCount::Liked)] {
            assert_eq!(frame(&what, &mut Sent::default()), None);
        }
    }

    #[test]
    fn sends_the_words_the_server_reads() {
        let mut sent = Sent::default();
        let mut frame = |r| frame(&r, &mut sent).unwrap();
        assert_eq!(
            frame(Report::Feature("space_created")),
            ("track_feature", json!({ "feature": "space_created" }))
        );
        assert_eq!(
            frame(Report::GateShown(GateReason::FirstLaunch)),
            (
                "track_sign_in_gate",
                json!({ "step": "shown", "reason": "first_launch" })
            )
        );
        assert_eq!(
            frame(Report::GateSkipped(GateReason::SignedOut)),
            (
                "track_sign_in_gate",
                json!({ "step": "skipped", "reason": "signed_out" })
            )
        );
        let found = Detail {
            agents_installed: Some(3),
            agents_signed_in: Some(1),
            gh: Some(GhFound::SignedOut),
            ..Detail::default()
        };
        assert_eq!(
            frame(Report::Onboarding(OnboardingStep::Setup, Outcome::Shown, found)).1["detail"],
            json!({ "agentsInstalled": 3, "agentsSignedIn": 1, "gh": "signed_out" })
        );
    }
}
