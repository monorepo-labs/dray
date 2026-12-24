//! Every agent on this machine, read the way the Accounts tab reads them, plus
//! whatever onboarding is doing about each one right now (`useAgentSetup` in
//! `agents.tsx`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rune::Tx;
use ui_base::dray_core::analytics::OnboardingStep;
use ui_base::dray_core::harness::Harness;
use ui_base::{App, Detail, Outcome, Reply, Value, error_text, json};
use ui_signin::method::{KeyPick, with_choices};
use ui_signin::{AccountState, AgentAccounts, LOCAL, accounts};

use crate::{ID, flow, track};

/// Where one card stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Checking,
    Ready,
    SignIn,
    Install,
    Installing,
    Signing,
    Failed,
}

/// The machine this runs on, as far as setup cares. A test puts another on the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

impl Default for Os {
    fn default() -> Os {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

/// The machine setup is running on.
pub fn os(app: &App) -> Os {
    app.part::<Os>().copied().unwrap_or_default()
}

/// `HARNESS_ORDER`.
const HARNESSES: [Harness; 8] = [
    Harness::ClaudeCode,
    Harness::Codex,
    Harness::Pi,
    Harness::Omp,
    Harness::Fx,
    Harness::Grok,
    Harness::OpenCode,
    Harness::Antigravity,
];

/// Agents whose shell is Git Bash on Windows: Claude Code runs under it, pi's
/// bash tool needs it.
const ON_GIT_BASH: [Harness; 2] = [Harness::ClaudeCode, Harness::Pi];
const NEEDS_GIT: &str = " needs Git for Windows: ";
const GIT_PAGE: &str = "https://git-scm.com/downloads/win";

/// One agent's card.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub harness: Harness,
    pub label: String,
    pub state: State,
    pub error: Option<String>,
}

/// What this screen started, which the accounts read can't say: "installing",
/// or a login in a terminal, which reads as signed out until it lands.
struct Doing {
    state: State,
    error: Option<String>,
}

#[derive(Default)]
pub struct Agents {
    doing: HashMap<Harness, Doing>,
    /// The agent whose way in is being picked: its own login, or an API key.
    choosing: Option<Harness>,
    pub pick: KeyPick,
    pub saving: bool,
    pub refused: Option<String>,
    /// Installs handed to a terminal, looked for again when the window comes back.
    in_terminal: Vec<Harness>,
    /// Sign-ins started here, and how many account reads had landed by then.
    /// Reported done once their agent reads signed in.
    signing_in: HashMap<Harness, u64>,
    reads: u64,
    seen: Option<Arc<Vec<AgentAccounts>>>,
}

fn agents(app: &mut App) -> &mut Agents {
    app.part_mut()
}

fn known(app: &App) -> Option<&Arc<Vec<AgentAccounts>>> {
    accounts::shown(app, ID)?.agents.as_ref()
}

fn installed(app: &App, harness: Harness) -> bool {
    let mut agents = known(app).into_iter().flat_map(|all| all.iter());
    agents.find(|a| a.harness == harness).is_some_and(|a| a.installed)
}

fn signed_in(agent: &AgentAccounts) -> bool {
    agent.accounts.iter().any(|a| a.state == AccountState::LoggedIn)
}

/// Every agent's card. fx runs on macOS and Linux alone, so a Windows reader is
/// never offered it.
pub fn rows(app: &App) -> Vec<Row> {
    let (known, mine) = (known(app), app.part::<Agents>());
    let offered = |h: &&Harness| !(os(app) == Os::Windows && **h == Harness::Fx);
    let row = |harness: &Harness| {
        let harness = *harness;
        let agent = known.and_then(|all| all.iter().find(|a| a.harness == harness));
        let found = match agent {
            None => State::Checking,
            Some(a) if !a.installed => State::Install,
            Some(a) if signed_in(a) => State::Ready,
            Some(_) => State::SignIn,
        };
        let now = mine.and_then(|m| m.doing.get(&harness));
        Row {
            harness,
            label: agent.map_or_else(|| harness.label().into(), |a| a.label.clone()),
            // A sign-in that landed wins over "signing"; anything else this
            // screen started wins over the last read.
            state: match now {
                Some(now) if found != State::Ready => now.state,
                _ => found,
            },
            error: now.and_then(|now| now.error.clone()),
        }
    };
    HARNESSES.iter().filter(offered).map(row).collect()
}

/// The agent whose way in is being picked.
pub fn choosing(app: &App) -> Option<Harness> {
    app.part::<Agents>()?.choosing
}

/// Puts the choice away.
pub fn close_choice(app: &mut App) {
    choose(app, None);
}

fn choose(app: &mut App, harness: Option<Harness>) {
    let mine = agents(app);
    mine.choosing = harness;
    mine.pick = KeyPick::default();
    mine.refused = None;
    app.menu.take_if(|menu| menu.id.starts_with(crate::method::KEY));
}

fn mark(app: &mut App, harness: Harness, state: State, error: Option<String>) {
    agents(app).doing.insert(harness, Doing { state, error });
}

fn unmark(app: &mut App, harness: Harness) {
    agents(app).doing.remove(&harness);
}

/// One agent's step.
fn of(harness: Harness) -> Detail {
    Detail {
        harness: Some(harness),
        ..Detail::default()
    }
}

/// Follows the accounts as they are read, once for each reading.
pub fn follow(app: &mut App) {
    let Some(now) = known(app).cloned() else { return };
    let mine = agents(app);
    if mine.seen.as_ref().is_some_and(|seen| Arc::ptr_eq(seen, &now)) {
        return;
    }
    mine.seen = Some(now.clone());
    mine.reads += 1;
    let reads = mine.reads;
    // Closed before the errors are looked at, so a read that lands a sign-in
    // says nothing more about it.
    for agent in now.iter().filter(|a| a.installed && signed_in(a)) {
        if agents(app).signing_in.remove(&agent.harness).is_some() {
            track::report(app, OnboardingStep::AgentSignIn, Outcome::Done, of(agent.harness));
        }
    }
    // A sign-in that can't be read back looks the same as one never finished, so
    // the read's own error is reported, and only of a read since it began.
    for agent in now.iter() {
        let open = agents(app)
            .signing_in
            .get(&agent.harness)
            .is_some_and(|since| reads > *since);
        if let Some(error) = agent.error.as_ref().filter(|_| open) {
            track::failed(app, OnboardingStep::AgentSignIn, of(agent.harness), error);
        }
    }
}

/// The window came back: installs handed to a terminal may be done, and so may
/// a sign-in there, which sends nothing.
pub fn focused(app: &mut App) {
    let pending = agents(app).in_terminal.clone();
    look_for(app, pending);
}

/// Looks for every one of `pending` at once, then takes what was found in one go.
fn look_for(app: &mut App, pending: Vec<Harness>) {
    if pending.is_empty() {
        return accounts::refresh(app, ID);
    }
    let answers = Arc::new(Mutex::new(vec![None; pending.len()]));
    for (i, harness) in pending.clone().into_iter().enumerate() {
        let (answers, pending) = (answers.clone(), pending.clone());
        app.call("recheck_agent", json!({ "harness": harness }), move |app, reply, _| {
            let mut answers = answers.lock().unwrap();
            answers[i] = Some(reply == Ok(Value::Bool(true)));
            let all: Option<Vec<bool>> = answers.iter().copied().collect();
            drop(answers);
            if let Some(all) = all {
                let found = pending.into_iter().zip(all).filter(|(_, there)| *there);
                looked_for(app, found.map(|(harness, _)| harness).collect());
            }
        });
    }
}

/// One still missing stays handed to the terminal, so its card never falls back
/// to the in-app install that already failed.
fn looked_for(app: &mut App, found: Vec<Harness>) {
    for harness in &found {
        agents(app).in_terminal.retain(|h| h != harness);
        unmark(app, *harness);
        track::report(app, OnboardingStep::AgentInstall, Outcome::Done, of(*harness));
    }
    if !found.is_empty() {
        reread_availability(app);
    }
    accounts::refresh(app, ID);
}

fn reread_availability(app: &mut App) {
    app.chats(|store| store.read(ui_store::Read::Agents));
}

/// The agent's own login, in a terminal.
pub fn sign_in(app: &mut App, harness: Harness) {
    let mine = agents(app);
    mine.signing_in.insert(harness, mine.reads);
    track::report(app, OnboardingStep::AgentSignIn, Outcome::Shown, of(harness));
    mark(app, harness, State::Signing, None);
    let args = json!({ "harness": harness, "provider": null });
    app.call("agent_auth_options", args, move |app, reply, _| {
        // OpenCode 2 lists no way in until a provider is named; "oauth" then
        // runs its own picker.
        let auth = with_command(&reply.unwrap_or_default()).unwrap_or_else(|| "oauth".into());
        let args = json!({ "harness": harness, "provider": null, "auth": auth, "cwd": "" });
        app.call("run_agent_login", args, move |app, reply, _| {
            let Err(error) = reply else { return };
            let error = error_text(&error);
            agents(app).signing_in.remove(&harness);
            track::failed(app, OnboardingStep::AgentSignIn, of(harness), &error);
            mark(app, harness, State::Failed, Some(error));
        });
    });
}

/// The first way in the reader can run.
fn with_command(options: &Value) -> Option<String> {
    let runs = |o: &&Value| o["command"].as_str().is_some_and(|c| !c.is_empty());
    let option = options.as_array()?.iter().find(runs)?;
    option["id"].as_str().map(str::to_string)
}

/// An agent that also takes an API key asks how first; the rest go straight to
/// their own login.
fn begin_sign_in(app: &mut App, harness: Harness, tx: &mut Tx) {
    with_choices(app, harness, tx, move |app, choices, _| {
        if choices.options.len() > 1 {
            // Back to its plain state, or a choice cancelled after an install
            // leaves the card on Installing with nothing to press.
            unmark(app, harness);
            // Setup may have moved on meanwhile, and its dialog with it.
            if flow::running(app) {
                choose(app, Some(harness));
            }
        } else {
            sign_in(app, harness);
        }
        leave(app);
    });
}

/// Saves the key picked in the choice, the way the Agents page does, and puts
/// the choice away once it took.
pub fn save_key(app: &mut App) {
    let mine = agents(app);
    let (Some(harness), Some(method)) = (mine.choosing, mine.pick.method.as_ref()) else {
        return;
    };
    let args = json!({
        "harness": harness,
        "provider": mine.pick.provider,
        "auth": method.id,
        "key": mine.pick.key.text.trim(),
    });
    mine.saving = true;
    mine.refused = None;
    mine.signing_in.insert(harness, mine.reads);
    track::report(app, OnboardingStep::AgentSignIn, Outcome::Shown, of(harness));
    app.call("add_agent_account", args, move |app, reply, _| {
        if let Err(error) = reply {
            let error = error_text(&error);
            let mine = agents(app);
            mine.saving = false;
            mine.signing_in.remove(&harness);
            mine.refused = Some(error.clone());
            return track::failed(app, OnboardingStep::AgentSignIn, of(harness), &error);
        }
        accounts::refresh_then(app, ID, |app, _| {
            agents(app).saving = false;
            close_choice(app);
        });
    });
}

fn install_in_terminal(app: &mut App, harness: Harness) {
    let mine = agents(app);
    if !mine.in_terminal.contains(&harness) {
        mine.in_terminal.push(harness);
    }
    mark(app, harness, State::Install, None);
    app.call(
        "install_agent_in_terminal",
        json!({ "harness": harness }),
        |_, reply, _| {
            if let Err(e) = reply {
                log::warn!("install_agent_in_terminal: {}", error_text(&e));
            }
        },
    );
}

/// Git for Windows ahead of an agent on its Git Bash. `then` never runs where it
/// is still missing, the card then failed.
fn git_first(app: &mut App, harness: Harness, tx: &mut Tx, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    if os(app) != Os::Windows || !ON_GIT_BASH.contains(&harness) {
        return then(app, tx);
    }
    mark(app, harness, State::Installing, None);
    app.call("ensure_git", json!({}), move |app, reply, tx| match reply {
        Ok(got) => {
            if got == Value::Bool(true) {
                track::report(app, OnboardingStep::GitInstall, Outcome::Done, Detail::default());
            }
            then(app, tx);
        }
        Err(error) => {
            let error = error_text(&error);
            track::failed_as(app, OnboardingStep::GitInstall, Detail::default(), &error);
            let why = format!("{}{NEEDS_GIT}{error}", harness.label());
            mark(app, harness, State::Failed, Some(why));
            leave(app);
        }
    });
}

fn install(app: &mut App, harness: Harness, tx: &mut Tx) {
    git_first(app, harness, tx, move |app, _| {
        track::report(app, OnboardingStep::AgentInstall, Outcome::Shown, of(harness));
        mark(app, harness, State::Installing, None);
        app.call("install_agent", json!({ "harness": harness }), move |app, reply, _| {
            installed_as(app, harness, reply);
            leave(app);
        });
    });
}

pub fn installed_as(app: &mut App, harness: Harness, reply: Reply) {
    if let Err(error) = reply {
        let error = error_text(&error);
        track::failed_as(app, OnboardingStep::AgentInstall, of(harness), &error);
        // curl's install could not ask for the password here; sudo can, in a terminal.
        if error == "no-privilege" {
            return install_in_terminal(app, harness);
        }
        return mark(app, harness, State::Failed, Some(error));
    }
    track::report(app, OnboardingStep::AgentInstall, Outcome::Done, of(harness));
    reread_availability(app);
    // Goes on to the sign-in even where setup has moved on meanwhile.
    accounts::refresh_then(app, ID, move |app, tx| begin_sign_in(app, harness, tx));
}

/// The one thing to do about `harness`: install it, sign it in, or retry a
/// failed install in a terminal.
pub fn act(app: &mut App, harness: Harness, tx: &mut Tx) {
    let Some(row) = rows(app).into_iter().find(|r| r.harness == harness) else {
        return;
    };
    // A failed Git install goes to Git's page and back to the card's own action,
    // which finds a Git installed by hand: run again here, it failed the same way
    // at once and the card never moved. An installed agent's failure was its
    // sign-in's.
    let git_failed = row.state == State::Failed && row.error.is_some_and(|e| e.contains(NEEDS_GIT));
    let in_terminal = agents(app).in_terminal.contains(&harness);
    match row.state {
        State::Failed if git_failed => {
            unmark(app, harness);
            crate::open_page(GIT_PAGE, tx);
        }
        State::Failed if !installed(app, harness) => install_in_terminal(app, harness),
        State::SignIn | State::Signing | State::Failed => {
            git_first(app, harness, tx, move |app, tx| begin_sign_in(app, harness, tx));
        }
        State::Install if in_terminal => install_in_terminal(app, harness),
        State::Install => install(app, harness, tx),
        State::Checking | State::Ready | State::Installing => {}
    }
}

/// Starts reading them.
pub fn open(app: &mut App) {
    accounts::open(app, ID, LOCAL, "");
}

/// Leaves them as setup goes.
pub fn shut(app: &mut App) {
    close_choice(app);
    leave(app);
}

/// Stops reading them once setup is gone. An install still running needs the
/// reading to go on to its sign-in.
fn leave(app: &mut App) {
    let installing = agents(app).doing.values().any(|d| d.state == State::Installing);
    if !flow::running(app) && !installing {
        accounts::shut(app, ID);
    }
}
