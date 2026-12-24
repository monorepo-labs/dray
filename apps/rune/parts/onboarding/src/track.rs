//! What onboarding asks to have counted of itself (`trackOnboarding`).

use ui_base::dray_core::analytics::OnboardingStep;
use ui_base::{App, Detail, Outcome, Report, onboarding_failure};

/// Reports how `step` went.
pub fn report(app: &mut App, step: OnboardingStep, outcome: Outcome, detail: Detail) {
    app.report(Report::Onboarding(step, outcome, detail));
}

/// A failed step, for the reason its error's text stands for.
pub fn failed(app: &mut App, step: OnboardingStep, detail: Detail, error: &str) {
    let reason = onboarding_failure(error);
    report(app, step, Outcome::Failed { reason, error: None }, detail);
}

/// [`failed`], where another error of the same reason is another failure.
pub fn failed_as(app: &mut App, step: OnboardingStep, detail: Detail, error: &str) {
    let reason = onboarding_failure(error);
    let error = Some(error.to_string());
    report(app, step, Outcome::Failed { reason, error }, detail);
}
