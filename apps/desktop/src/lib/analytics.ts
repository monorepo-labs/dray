import { ownFrames } from "@/lib/scriptErrors";
import { invoke, LOCAL } from "@/lib/transport";
import type { Harness } from "@/types/events";

/// Reports a feature the frontend owns, for the handful whose only chokepoint
/// is a click handler — the backend reports its own.
///
/// Consent, the install id and the opt-out all live in Rust and are read there
/// on every send, so this carries no state and answers no question: a call from
/// here is a request to report, not a decision that it will be.
///
/// **Never throws and never reports.** A failed `invoke` is swallowed whole,
/// since the one thing worse than a missing event is a feature failing because
/// counting it did.
export function trackFeature(feature: string) {
  void invoke("track_feature", { feature }).catch(() => {});
}

/// Why the sign-in gate is up: never signed in on this machine, Settings'
/// Sign in, sign-in now required (#1590), or a sign-in that went away.
export type GateReason = "first_launch" | "settings" | "required" | "signed_out";

/// Reports the sign-in gate coming up or being skipped. The browser sign-in's
/// own steps are reported by the server that runs it. Swallows failures like
/// [`trackFeature`].
export function trackSignInGate(step: "shown" | "skipped", reason: GateReason) {
  void invoke("track_sign_in_gate", { step, reason }).catch(() => {});
}

export type OnboardingStep =
  | "welcome"
  | "setup"
  | "agent_install"
  | "agent_sign_in"
  | "git_install"
  | "github_install"
  | "github_sign_in"
  | "bot"
  | "import";

export type OnboardingFailure =
  | "cancelled"
  | "timed_out"
  | "stalled"
  | "not_found"
  | "no_installer"
  | "no_privilege"
  | "unsupported"
  | "download_failed"
  | "dependency_failed"
  | "installer_failed"
  | "no_browser"
  | "error";

export type OnboardingDetail = {
  harness?: Harness;
  reason?: OnboardingFailure;
  agentsInstalled?: number;
  agentsSignedIn?: number;
  gh?: "missing" | "signed_out" | "ready";
};

/// Failures already reported this run. A reader pressing a card again over
/// the same failure is one failure, not one per press.
const reportedFailures = new Set<string>();

/// Reports an onboarding step shown, done or failed, each distinct failure
/// once per run. Always to this machine's own server, which is the one
/// onboarding sets up, and which adds what it knows of a failed install: the
/// step it stopped at and the kind of error. `error` only tells one failure
/// from another here and is never sent. Swallows failures like
/// [`trackFeature`].
export function trackOnboarding(
  step: OnboardingStep,
  outcome: "shown" | "done" | "failed",
  detail?: OnboardingDetail,
  error?: unknown,
) {
  if (outcome === "failed") {
    const key = `${step}/${detail?.harness ?? ""}/${detail?.reason ?? "error"}/${error ?? ""}`;
    if (reportedFailures.has(key)) return;
    reportedFailures.add(key);
  }
  void invoke("track_onboarding", { step, outcome, detail: detail ?? null }, LOCAL).catch(() => {});
}

/// A failed step's detail: the closed reason its error stands for. The
/// error's text is read here and never sent.
export function failureOf(error: unknown): { reason: OnboardingFailure } {
  return { reason: onboardingFailure(error) };
}

/// A sign-in's page that could not be opened here, in the system's own words.
export class NoBrowser extends Error {
  toString() {
    return this.message;
  }
}

/// The closed reason an install's error stands for, read off the sentences
/// `tool_install.rs` and `agent_updates.rs` write.
export function onboardingFailure(error: unknown): OnboardingFailure {
  if (error instanceof NoBrowser) return "no_browser";
  const text = String(error);
  if (text === "no-brew" || text === "no-installer") return "no_installer";
  if (text === "no-privilege") return "no_privilege";
  if (text === "cancelled") return "cancelled";
  if (text.includes("took too long")) return "timed_out";
  if (text.includes("install stalled")) return "stalled";
  if (text.includes("can't find it")) return "not_found";
  if (text.includes("runs on macOS and Linux only")) return "unsupported";
  // Before the download check: "pi needs Node.js, and installing it failed:
  // could not download …" is Node.js failing, not pi.
  if (/needs (Node\.js|curl), and installing it failed/.test(text)) return "dependency_failed";
  if (/could not (download|look up) the|has no published checksum/.test(text)) return "download_failed";
  if (/^no .* installer for this PC|Dray can't install/.test(text)) return "no_installer";
  if (/install failed|could not (install|run)/.test(text)) return "installer_failed";
  return "error";
}

/// Reports a render error by **where** it broke, never by what it said.
///
/// Two closed things leave: React's error code, read off the minified message
/// (`#185` is an update loop), and the component stack's frames reduced to
/// `name@bundle:line:col` by [`ownFrames`] — our own minified bundle, which a
/// source map of that release names. A frame pointing anywhere else is dropped,
/// so no path, prompt or message text can ride along. Swallows failures like [`trackFeature`].
export function trackRenderError(error: unknown, componentStack: string) {
  // A component may throw anything, `null` included, and this runs inside the
  // boundary's catch: a throw here would take the Reload screen down too.
  const message = String((error as { message?: unknown } | null)?.message ?? "");
  const code = /Minified React error #(\d+)/.exec(message)?.[1];
  void invoke("track_render_error", { code: code ? Number(code) : null, frames: ownFrames(componentStack) }, LOCAL).catch(() => {});
}

/// Reports that the app is being used today.
///
/// Fired on every focus gain and throttled in Rust to one report per local day,
/// against the same key the backend's own two call sites claim — so this
/// decides nothing about whether anything is sent, and there is no state here
/// to keep in step with theirs.
///
/// Swallows failures for the same reason [`trackFeature`] does.
export function trackActiveDay() {
  void invoke("track_active_day").catch(() => {});
}
