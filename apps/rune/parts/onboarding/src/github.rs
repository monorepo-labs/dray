//! `gh` on this machine, installed and signed in, read the way Settings reads it
//! and read again whenever the window comes back from a terminal or a browser
//! (`useGithubSetup` in `agents.tsx`).

use rune::Tx;
use ui_base::dray_core::analytics::{OnboardingFailure, OnboardingStep};
use ui_base::{App, Detail, Outcome, Value, error_text, json, onboarding_failure};
use ui_signin::{Failure, LOCAL, SignInAgent, dialog};

use crate::agents::{Os, State, os};
use crate::track;

/// The sign-in dialog's own name.
pub const DIALOG: &str = "onboarding";
const GH_PAGE: &str = "https://cli.github.com";

#[derive(Default)]
struct Github {
    known: State,
    doing: Option<(State, Option<String>)>,
    signing_in: bool,
}

fn github(app: &mut App) -> &mut Github {
    app.part_mut()
}

/// Where its card stands, and why its install failed.
pub fn state(app: &App) -> (State, Option<String>) {
    let Some(it) = app.part::<Github>() else {
        return (State::Checking, None);
    };
    let error = it.doing.as_ref().and_then(|(_, error)| error.clone());
    match &it.doing {
        Some((doing, _)) if it.known != State::Ready => (*doing, error),
        _ => (it.known, error),
    }
}

/// Reads gh again.
pub fn read(app: &mut App) {
    read_then(app, |_, _, _| ());
}

/// [`read`], then `then` with what it found.
fn read_then(app: &mut App, then: impl FnOnce(&mut App, State, &mut Tx) + Send + 'static) {
    app.call("recheck_gh", json!({}), move |app, reply, tx| {
        if reply != Ok(Value::Bool(true)) {
            found(app, State::Install);
            return then(app, State::Install, tx);
        }
        // A failed install finished by hand in a terminal is found here.
        github(app).doing.take_if(|(doing, _)| *doing == State::Failed);
        app.call("get_integrations", json!({}), move |app, reply, tx| {
            let signed_in = reply.is_ok_and(|view| view.get("github").is_some_and(|gh| !gh.is_null()));
            let now = if signed_in { State::Ready } else { State::SignIn };
            found(app, now);
            then(app, now, tx);
        });
    });
}

fn found(app: &mut App, now: State) {
    let it = github(app);
    it.known = now;
    if now == State::Ready && std::mem::take(&mut it.signing_in) {
        track::report(app, OnboardingStep::GithubSignIn, Outcome::Done, Detail::default());
    }
}

/// Signs in inside the app, or in a terminal on a Mac: there, coming back to
/// the window reads it again.
fn sign_in(app: &mut App) {
    let it = github(app);
    it.signing_in = true;
    it.doing = Some((State::Signing, None));
    let step = OnboardingStep::GithubSignIn;
    track::report(app, step, Outcome::Shown, Detail::default());
    if os(app) == Os::Mac {
        return app.call("run_gh_login", json!({ "server": null }), move |app, reply, _| {
            let Err(error) = reply else { return };
            let it = github(app);
            it.doing = None;
            it.signing_in = false;
            track::failed_as(app, step, Detail::default(), &error_text(&error));
        });
    }
    dialog::open_telling(
        app,
        DIALOG,
        LOCAL,
        SignInAgent::Gh,
        |app, signed_in, failure, _| closed(app, signed_in, failure),
        sign_in_failed,
    );
}

/// Told as it fails and again as the dialog closes on it, which counts once.
fn sign_in_failed(app: &mut App, failure: &Failure) {
    let error = failure.words(app);
    let reason = match failure {
        Failure::NoBrowser(_) => OnboardingFailure::NoBrowser,
        _ => onboarding_failure(&error),
    };
    let outcome = Outcome::Failed {
        reason,
        error: Some(error),
    };
    track::report(app, OnboardingStep::GithubSignIn, outcome, Detail::default());
}

fn closed(app: &mut App, signed_in: bool, failure: Option<Failure>) {
    if signed_in {
        return read_then(app, |app, _, _| github(app).doing = None);
    }
    let it = github(app);
    it.doing = None;
    it.signing_in = false;
    let step = OnboardingStep::GithubSignIn;
    match failure {
        Some(failure) => sign_in_failed(app, &failure),
        None => {
            let reason = OnboardingFailure::Cancelled;
            track::report(app, step, Outcome::Failed { reason, error: None }, Detail::default());
        }
    }
}

/// The install in a terminal: sudo can ask for the password there, and winget
/// shows its progress. GitHub's page where there is no terminal route, or on a
/// Mac without Homebrew.
fn install_by_hand(app: &mut App, tx: &mut Tx) {
    if os(app) == Os::Mac {
        return crate::open_page(GH_PAGE, tx);
    }
    app.call("install_gh_in_terminal", json!({}), |_, reply, tx| {
        if reply.is_err() {
            crate::open_page(GH_PAGE, tx);
        }
    });
}

/// The one thing to do about it: install it, sign in, or install it by hand.
pub fn act(app: &mut App, tx: &mut Tx) {
    match state(app).0 {
        State::SignIn | State::Signing => sign_in(app),
        State::Failed => install_by_hand(app, tx),
        State::Install => install(app),
        State::Checking | State::Ready | State::Installing => {}
    }
}

fn install(app: &mut App) {
    let step = OnboardingStep::GithubInstall;
    track::report(app, step, Outcome::Shown, Detail::default());
    github(app).doing = Some((State::Installing, None));
    app.call("install_gh", json!({}), move |app, reply, tx| match reply {
        Ok(got) => read_then(app, move |app, now, _| {
            if got != Value::Bool(true) {
                let reason = OnboardingFailure::NotFound;
                track::report(app, step, Outcome::Failed { reason, error: None }, Detail::default());
                let why = "GitHub CLI installed, but Dray can't find it".to_string();
                github(app).doing = Some((State::Failed, Some(why)));
                return;
            }
            track::report(app, step, Outcome::Done, Detail::default());
            // A gh reinstalled over a login it kept is ready as it stands.
            if now == State::Ready {
                github(app).doing = None;
            } else {
                sign_in(app);
            }
        }),
        Err(error) => {
            let error = error_text(&error);
            track::failed_as(app, step, Detail::default(), &error);
            match error.as_str() {
                "cancelled" => github(app).doing = None,
                "no-brew" | "no-installer" => {
                    github(app).doing = None;
                    crate::open_page(GH_PAGE, tx);
                }
                "no-privilege" => {
                    let why = "Finish the install in the terminal".to_string();
                    github(app).doing = Some((State::Failed, Some(why)));
                    install_by_hand(app, tx);
                }
                _ => github(app).doing = Some((State::Failed, Some(error))),
            }
        }
    });
}

/// Leaves it as setup goes.
pub fn shut(app: &mut App) {
    dialog::forget(app, DIALOG);
}

/// Puts its sign-in over the window while it is open.
pub fn float(app: &App) {
    dialog::float(app, DIALOG);
}
