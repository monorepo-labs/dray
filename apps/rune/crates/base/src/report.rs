//! What a part may ask to have counted, as closed words (`lib/analytics.ts`).
//!
//! A part acts [`Action::Report`](crate::Action::Report); `parts/telemetry`
//! sends it. Whether anything leaves the machine is the server's to decide, so
//! asking is always safe and never answers.

use dray_core::analytics::{FeedCount, FeedKept, GateReason, GhFound, OnboardingFailure, OnboardingStep};
use dray_core::harness::Harness;

#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    /// A feature only the UI sees used, by its name in `feature_used`.
    Feature(&'static str),
    /// A page the reader opened in Dray's browser, by its kind alone.
    BrowserOpen(BrowserTarget),
    /// The sign-in gate came up.
    GateShown(GateReason),
    GateSkipped(GateReason),
    Onboarding(OnboardingStep, Outcome, Detail),
    /// The Feed went on, or off after this long.
    FeedTurned(Option<FeedKept>),
    /// One more of something in the Feed's day.
    Feed(FeedCount),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrowserTarget {
    /// A dev server on this machine or its network.
    Localhost,
    Site,
}

/// How an onboarding step went.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Shown,
    Done,
    /// Sent once a run for each step, agent, reason and `error`. `error` only
    /// tells one failure from another here, and is never sent.
    Failed {
        reason: OnboardingFailure,
        error: Option<String>,
    },
}

/// What an onboarding step says of itself, each part only where it applies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Detail {
    pub harness: Option<Harness>,
    pub agents_installed: Option<u8>,
    pub agents_signed_in: Option<u8>,
    pub gh: Option<GhFound>,
}

/// The closed reason an install's error stands for, read off the sentences
/// `tool_install.rs` and `agent_updates.rs` write.
pub fn onboarding_failure(error: &str) -> OnboardingFailure {
    let has = |words: &[&str]| words.iter().any(|w| error.contains(w));
    match error {
        "no-brew" | "no-installer" => OnboardingFailure::NoInstaller,
        "no-privilege" => OnboardingFailure::NoPrivilege,
        "cancelled" => OnboardingFailure::Cancelled,
        _ if has(&["took too long"]) => OnboardingFailure::TimedOut,
        _ if has(&["install stalled"]) => OnboardingFailure::Stalled,
        _ if has(&["can't find it"]) => OnboardingFailure::NotFound,
        _ if has(&["runs on macOS and Linux only"]) => OnboardingFailure::Unsupported,
        // Before the download check: "pi needs Node.js, and installing it failed:
        // could not download …" is Node.js failing, not pi.
        _ if has(&[
            "needs Node.js, and installing it failed",
            "needs curl, and installing it failed",
        ]) =>
        {
            OnboardingFailure::DependencyFailed
        }
        _ if has(&[
            "could not download the",
            "could not look up the",
            "has no published checksum",
        ]) =>
        {
            OnboardingFailure::DownloadFailed
        }
        _ if has(&["Dray can't install"]) || (error.starts_with("no ") && has(&[" installer for this PC"])) => {
            OnboardingFailure::NoInstaller
        }
        _ if has(&["install failed", "could not install", "could not run"]) => OnboardingFailure::InstallerFailed,
        _ => OnboardingFailure::Error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_each_sentinel_and_phrase_the_installers_answer_with_and_nothing_else() {
        use OnboardingFailure::*;
        for (error, reason) in [
            ("no-brew", NoInstaller),
            ("no-installer", NoInstaller),
            ("no-privilege", NoPrivilege),
            ("cancelled", Cancelled),
            ("Codex install took too long (45 minutes)", TimedOut),
            ("Codex install stalled: nothing downloaded for 5 minutes", Stalled),
            ("pi installed, but Dray can't find it", NotFound),
            ("fx runs on macOS and Linux only", Unsupported),
            (
                "pi needs Node.js, and installing it failed: could not download the Node.js installer: x",
                DependencyFailed,
            ),
            (
                "could not look up the Node.js installer: error sending request",
                DownloadFailed,
            ),
            ("the Git installer has no published checksum", DownloadFailed),
            ("no Git installer for this PC", NoInstaller),
            ("Codex install failed", InstallerFailed),
            ("Codex install failed: the disk is full", InstallerFailed),
            (
                "pi needs Node.js, and installing it failed: the disk is full",
                DependencyFailed,
            ),
            ("Error: E: Unable to locate package gh at /home/me", Error),
            ("Error: cp: cannot create '/home/asha/.local/bin/agy'", Error),
        ] {
            assert_eq!(onboarding_failure(error), reason, "{error}");
        }
    }
}
