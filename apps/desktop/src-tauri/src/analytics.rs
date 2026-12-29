//! Anonymous usage analytics over PostHog.
//!
//! A launch, a day the app was used, a session starting, a feature being
//! used, something breaking, a bot made, a routine set up and the sign-in
//! gate's funnel — carrying no content and no identity beyond a random id
//! minted on this machine. What they answer is how many people run Dray, on which version,
//! whether they come back, which of the things built here anybody actually
//! uses, and whether the build is failing under them in a way nothing else
//! would ever tell us.
//!
//! **Two opt-outs, one answer** ([`enabled`]): Settings' switch, stored as
//! `analytics_enabled`, and `DRAY_NO_ANALYTICS`, which wins. Both are read on
//! every send, so the switch takes hold without a restart. The install id is
//! minted on first use by [`settings::ensure_install_id`] and never cleared, so
//! turning the switch back on is the same person resuming. A uuid v4 rather than the v7 used for session ids elsewhere:
//! v7 embeds the moment it was minted, which for an identifier meant to say
//! nothing is one more thing it says.
//!
//! **No transport plugin.** `reqwest` is already here for Linear, and PostHog's
//! capture API is one POST, so an event is a request rather than a queue with a
//! flush interval. At this volume — single figures per session — batching would
//! buy nothing and cost a background task and a drain on the quit path.
//!
//! **Nothing is stamped for us.** Aptabase's plugin put `appVersion`, `osName`
//! and friends on every envelope itself; PostHog does not, so
//! [`base_properties`] builds that set once. Without it version adoption — the
//! one question the old single-event setup could answer — would be lost.
//!
//! The project key is compiled in from `POSTHOG_KEY`. An absent key is the
//! ordinary case rather than a failure: every local build compiles with none
//! and sends nothing, which is what keeps `pnpm tauri dev` out of the numbers.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use ts_rs::TS;

use crate::dray_account::SignInMethod;
use crate::harness::Harness;
use crate::install_error::{ErrorKind, InstallStep};
use crate::settings;
use crate::store::SessionIndexItem;

/// Set at build time by the release workflow. `option_env!` resolves at compile
/// time, so `build.rs` has to declare the rerun — otherwise a key exported
/// after the first build stays baked in as absent.
const API_KEY: Option<&str> = option_env!("POSTHOG_KEY");

/// Set at build time only if the project moves off US cloud. Wrong host means a
/// key that authenticates nowhere and events that vanish with a 401, so it is
/// worth a knob rather than a constant somebody has to remember to edit.
const HOST_OVERRIDE: Option<&str> = option_env!("POSTHOG_HOST");

const DEFAULT_HOST: &str = "https://us.i.posthog.com";

/// Where events go.
///
/// The empty string is treated as unset, and that is not defensive: the release
/// workflow passes this through from a repository *variable*, which expands to
/// `""` when undefined rather than being absent — so a `Some("")` here is the
/// ordinary case for every build that has not set one, and taking it literally
/// would post every event at a URL with no host in it.
fn host() -> &'static str {
    host_of(HOST_OVERRIDE)
}

fn host_of(over: Option<&'static str>) -> &'static str {
    over.filter(|host| !host.is_empty()).unwrap_or(DEFAULT_HOST)
}

/// The compiled-in key, where one is; empty reads as absent.
fn api_key() -> Option<&'static str> {
    API_KEY.filter(|key| !key.is_empty())
}

/// Short. Nothing waits on this, and a request still in flight when the app
/// quits is a dropped event either way — so the only thing a long timeout buys
/// is a task outliving the thing it was reporting about.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Whether the environment has turned reporting off for this run, whatever
/// the switch says.
fn env_opt_out() -> bool {
    std::env::var_os("DRAY_NO_ANALYTICS").is_some()
}

/// Whether this run reports at all. Read from disk on every ask, since the
/// app and its server are two processes sharing the one file.
async fn enabled() -> bool {
    !env_opt_out() && settings::read().await.analytics_enabled
}

/// What Settings' analytics switch draws: the effective state, not the stored
/// one, so a run `DRAY_NO_ANALYTICS` turned off never shows a switch sitting on.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AnalyticsSetting {
    pub enabled: bool,
    /// `DRAY_NO_ANALYTICS` is set, so the switch cannot move.
    pub locked: bool,
}

/// The switch's state, for Settings.
pub async fn analytics_setting() -> AnalyticsSetting {
    AnalyticsSetting {
        enabled: enabled().await,
        locked: env_opt_out(),
    }
}

/// Turns reporting on or off, answering the state as it now stands.
pub async fn set_analytics_enabled(on: bool) -> Result<AnalyticsSetting, String> {
    settings::update(|s| s.analytics_enabled = on)
        .await
        .map_err(|e| format!("{e:#}"))?;
    Ok(analytics_setting().await)
}

/// What the webview needs to speak to PostHog for itself.
///
/// Handed over whole rather than looked up on the other side: the answer to
/// "may I", "as whom" and "where to" is one value, and its absence is the
/// refusal.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SurveyIdentity {
    pub key: String,
    pub host: String,
    /// The install id, so the SDK and this module are one person in PostHog
    /// rather than two. Bootstrapped on the other side, never `identify`d into
    /// existence — a person is already what the POSTs create.
    pub distinct_id: String,
    /// [`base_properties`], to be `$set` as **person** properties on the other
    /// side. Event properties are what this module sends and what surveys
    /// cannot target on, so without this the SDK arrives and the reason for
    /// wanting it — targeting a survey at a version or an OS — still does not
    /// work.
    #[ts(type = "Record<string, string | number | boolean>")]
    pub person_properties: Map<String, Value>,
}

/// Who the webview may report as, or `None` where it may not report at all.
///
/// The SDK on the other side exists for **surveys**, which are drawn by
/// `posthog-js` and by nothing else — there is no way to render one from here.
/// It captures no events of its own. `None` on exactly the grounds [`send`]
/// refuses on — no key compiled in, or reporting turned off — plus an install
/// id that could not be persisted.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn analytics_identity() -> Option<SurveyIdentity> {
    // Same order as `send`: no key compiled in is the ordinary case for a local
    // build, and checking it first keeps a build that sends nothing from
    // reading the settings file to find that out.
    let key = api_key()?;

    if !enabled().await {
        return None;
    }

    let mut person_properties = base_properties().clone();

    // How many sessions this install has ever held, so a survey can be aimed at
    // somebody who has used Dray enough to have an opinion of it. PostHog has
    // no other way to know — nothing it receives counts sessions, and the index
    // is the only place the answer lives.
    //
    // Added here rather than folded into `base_properties`, which is a
    // `OnceLock` answering once for the life of the process where this moves
    // every time a session is made. A failed read leaves the property absent,
    // which a survey targeting a minimum reads as **not** matching — the safe
    // direction, since the cure is opening the app again.
    if let Ok(sessions) = crate::store::read_index().await {
        person_properties.insert("session_count".into(), sessions.len().into());
    }

    Some(SurveyIdentity {
        key: key.to_string(),
        host: host().to_string(),
        distinct_id: settings::ensure_install_id().await?,
        person_properties,
    })
}

/// Enqueues one event, or drops it where reporting is off.
///
/// Deliberately **not** `async` and takes no `AppHandle`: an event is
/// fire-and-forget, and a call that had to be awaited would put a file read and
/// an HTTPS request in front of whatever the reader just did. That is also what
/// lets the sites that report features call this — several are synchronous
/// commands with no handle in reach.
///
/// The opt-out is read inside the spawned half, on every call, so a new call
/// site cannot forget to ask.
///
/// `event` is `&'static str` because every one is a literal, and taking it by
/// value is what keeps the spawned future `'static` without an allocation.
pub fn track(event: &'static str, properties: Value) {
    crate::spawn(send(event, Throttle::None, properties));
}

/// Reports `event` at most once per local day per `key`, for the life of this
/// process.
///
/// **Deliberately not persisted, and that is the whole design.** PostHog counts
/// distinct people per day, so an install reporting the same event three times
/// in one day still reads as one active user — a restart re-reporting costs one
/// event and moves no number, where remembering the date across runs would cost
/// a file, a lock and a corruption path on the launch path to prevent nothing.
///
/// **The day is claimed only once an event can actually go**, inside [`send`]
/// and after the install id is in hand — never here, where the spawn happens.
/// Claimed up front, a run whose id write failed would claim the day, send
/// nothing, and silence itself until midnight.
///
/// Known wrinkle, not worth solving: "day" is the machine's local date, which
/// disagrees with PostHog's project timezone at the edges for anyone outside
/// it.
pub fn track_daily(event: &'static str, key: String, properties: Value) {
    crate::spawn(send(event, Throttle::Daily(key), properties));
}

/// Whether `key` still owes a report for `day`, marking it reported if so.
///
/// Split out so the throttle can be tested without a clock or a request, and so
/// the lock is visibly released before anything is sent. Atomic under that
/// lock, which is what stops two events landing together from both claiming.
fn claim_day(key: String, day: String) -> bool {
    static REPORTED: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

    // Recovered rather than unwrapped: a poisoned lock is not a reason to take
    // the app down over an event nobody is waiting on.
    let mut reported = REPORTED.lock().unwrap_or_else(|e| e.into_inner());
    if reported.get(&key).is_some_and(|last| *last == day) {
        return false;
    }
    reported.insert(key, day);

    true
}

/// Reports that this install was used today, at most once a day per run.
///
/// Neither event beside it answers activity. `app_started` measures installs
/// and version adoption, since this app is left open for days at a time, and
/// `session_started` fires only for a session being *created* — so somebody
/// working all day in one resumed session was invisible, and the most engaged
/// readers read as churned.
///
/// Three call sites, each covering a hole the others leave. **Launch** is the
/// only one guaranteed to fire: `focus.ts` seeds itself from
/// `document.hasFocus()` and reports changes alone, so a window that comes up
/// already frontmost never reports *gaining* focus and somebody who opens Dray,
/// works and quits without switching apps would go uncounted. **Focus gained**
/// catches coming back to check on a session an agent is running, which reaches
/// no prompt at all and is real use of an app about parallel agents. **The
/// `send_msg` command** covers a reader who leaves the app open and frontmost
/// across a date boundary — the *command*, not `SessionManager::send_msg` one
/// call down, since the orchestration socket reaches that directly to relay a
/// `dray session send` and to start a session `dray session new` asked for.
/// Only a client somebody is typing into reaches the command — the app, the
/// island, a phone — and one that counts for itself is skipped
/// ([`client_counts`]).
///
/// The throttle is what makes a third site free rather than a third event: all
/// three share one key, so whichever gets there first claims the day and the
/// other two are no-ops. It is also why none of them asks what the others did
/// — "report this only if nothing reported today" is exactly what the claim
/// already is.
///
/// A command too, for the focus half: the signal comes from `src/lib/focus.ts`,
/// which is where the rule for reading it lives — the DOM's `focus` fires for a
/// native menu or devtools closing too, which is not the reader arriving.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn track_active_day() {
    track_daily("active_day", "active_day".into(), json!({}));
}

/// [`track_active_day`] from a send, naming the client it came from where known.
pub fn active_day_from(client: Option<Client>) {
    let props = client.map_or_else(|| json!({}), |client| json!({ "via": client.word() }));
    track_daily("active_day", "active_day".into(), props);
}

/// The events that say whether this machine is signed in to a Dray account,
/// so a launch or a day of use can be split by it.
const CARRIES_SIGN_IN: [&str; 2] = ["app_started", "active_day"];

/// `properties` with `signed_in` added where `event` carries it. Read off
/// `account.json` alone, never the site, and only once the event is sure to
/// go. A yes or no, never who: the account's id, name and email stay here.
async fn with_sign_in(event: &'static str, mut properties: Value) -> Value {
    if CARRIES_SIGN_IN.contains(&event) {
        if let Value::Object(props) = &mut properties {
            let signed_in = crate::dray_account::signed_in_user().await.is_some();
            props.insert("signed_in".into(), signed_in.into());
        }
    }
    properties
}

/// What `event` says of the install beside its own properties: [`with_sign_in`],
/// and on a day of use whether the Feed is on.
async fn with_install(event: &'static str, properties: Value) -> Value {
    let properties = with_sign_in(event, properties).await;
    match event {
        "active_day" => with_feed(properties, settings::read().await.feed),
        _ => properties,
    }
}

/// `properties` with `feed`, `on` or `off`. Left out where no app here has said,
/// one from before the Feed included.
fn with_feed(mut properties: Value, feed: Option<bool>) -> Value {
    if let (Value::Object(props), Some(on)) = (&mut properties, feed) {
        props.insert("feed".into(), if on { "on" } else { "off" }.into());
    }
    properties
}

/// Why the sign-in gate is up: a reader who never signed in, Settings' Sign
/// in, sign-in now required (#1590), or a sign-in that went away.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum GateReason {
    FirstLaunch,
    Settings,
    Required,
    SignedOut,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateStep {
    Shown,
    Skipped,
}

/// Reports the sign-in gate coming up or being skipped. Only the webview
/// knows either, since Skip is kept in its local storage. Both arguments are
/// enums, so it can send its few words and nothing else.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn track_sign_in_gate(step: GateStep, reason: GateReason) {
    let event = match step {
        GateStep::Shown => "sign_in_gate_shown",
        GateStep::Skipped => "sign_in_skipped",
    };
    track(event, json!({ "reason": reason }));
}

/// A step of onboarding (#1421, #2154): its three pages, and the four things
/// its setup page does.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingStep {
    Welcome,
    Setup,
    AgentInstall,
    AgentSignIn,
    /// Git for Windows, ahead of Claude Code there.
    GitInstall,
    GithubInstall,
    GithubSignIn,
    Bot,
    /// Bringing in sessions from the reader's other agents (#2294).
    Import,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingOutcome {
    Shown,
    Done,
    Failed,
}

/// Why an onboarding step failed, as a closed set. The error's own text never
/// leaves: the webview reads it into one of these and sends the word alone.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingFailure {
    /// The reader closed the sign-in, or turned down the privilege prompt.
    Cancelled,
    TimedOut,
    /// An installer that downloaded nothing for minutes, and was stopped.
    Stalled,
    /// It installed, and Dray still can't find it.
    NotFound,
    /// Nothing here to install with: no Homebrew, winget or package manager.
    NoInstaller,
    /// Linux: no way to ask for the root password in the app.
    NoPrivilege,
    /// fx on Windows.
    Unsupported,
    /// The installer, or the list naming it, could not be fetched.
    DownloadFailed,
    /// What it needs first failed to install: Node.js for pi, curl on Linux.
    DependencyFailed,
    /// The installer ran and failed.
    InstallerFailed,
    /// Nothing here could open a sign-in's page.
    NoBrowser,
    Error,
}

/// What the setup page found for `gh` once it had looked.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum GhFound {
    Missing,
    SignedOut,
    Ready,
}

/// The rest of an onboarding event, each part only where it applies: the
/// agent an install or sign-in is for, why a step failed, and on the setup
/// page's `shown` what the machine already had. An `error` an older webview
/// still sends is not a field here, so serde drops it unread.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingDetail {
    #[serde(default)]
    harness: Option<Harness>,
    #[serde(default)]
    reason: Option<OnboardingFailure>,
    #[serde(default)]
    agents_installed: Option<u8>,
    #[serde(default)]
    agents_signed_in: Option<u8>,
    #[serde(default)]
    gh: Option<GhFound>,
}

/// Reports an onboarding step shown, done or failed. Only the webview knows
/// the pages and what the reader pressed; `os` rides every event already.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn track_onboarding(step: OnboardingStep, outcome: OnboardingOutcome, detail: Option<OnboardingDetail>) {
    let detail = detail.unwrap_or_default();
    let install = crate::install_error::latest(step, detail.harness);
    let (event, props) = onboarding_event(step, outcome, detail, install);
    track(event, props);
}

/// `install` is what this server knows of a failed install that the webview
/// does not: which step it stopped at, and the kind of error.
fn onboarding_event(
    step: OnboardingStep,
    outcome: OnboardingOutcome,
    detail: OnboardingDetail,
    install: Option<(InstallStep, ErrorKind)>,
) -> (&'static str, Value) {
    let event = match outcome {
        OnboardingOutcome::Shown => "onboarding_step_shown",
        OnboardingOutcome::Done => "onboarding_step_done",
        OnboardingOutcome::Failed => "onboarding_step_failed",
    };
    let mut props = Map::new();
    props.insert("step".into(), json!(step));
    // A harness this build cannot name is the other build's own spelling: text
    // from outside the closed set, so it stays out.
    if let Some(harness) = detail.harness.filter(|h| !matches!(h, Harness::Other(_) | Harness::Acp(_))) {
        props.insert("harness".into(), json!(harness));
    }
    if let OnboardingOutcome::Failed = outcome {
        props.insert("reason".into(), json!(detail.reason.unwrap_or(OnboardingFailure::Error)));
        if let Some((step, kind)) = install {
            props.insert("failed_step".into(), json!(step));
            props.insert("error_kind".into(), json!(kind));
        }
    }
    if let Some(n) = detail.agents_installed {
        props.insert("agents_installed".into(), n.into());
    }
    if let Some(n) = detail.agents_signed_in {
        props.insert("agents_signed_in".into(), n.into());
    }
    if let Some(gh) = detail.gh {
        props.insert("gh".into(), json!(gh));
    }
    (event, Value::Object(props))
}

/// A step of a browser sign-in, reported by the server that runs it.
#[derive(Debug, Clone, Copy)]
pub enum SignInStep {
    Started,
    Completed,
    Failed(SignInFailure),
}

/// Why a sign-in ended without one: a closed set, never the error's text,
/// which can carry the site's answer.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SignInFailure {
    /// The site was unreachable, so no browser was opened.
    Offline,
    /// Cancel in Dray, or Skip, while the browser was out.
    Cancelled,
    /// The browser came back with an error: turned down on the site.
    Declined,
    /// Ten minutes with no answer from the browser.
    TimedOut,
    /// The browser came back and trading its code failed.
    Exchange,
}

/// Reports a sign-in step with the way in the reader picked.
pub fn sign_in(step: SignInStep, method: SignInMethod) {
    let (event, props) = sign_in_event(step, method);
    track(event, props);
}

fn sign_in_event(step: SignInStep, method: SignInMethod) -> (&'static str, Value) {
    match step {
        SignInStep::Started => ("sign_in_started", json!({ "method": method })),
        SignInStep::Completed => ("sign_in_completed", json!({ "method": method })),
        SignInStep::Failed(why) => ("sign_in_failed", json!({ "method": method, "error": why })),
    }
}

/// Reports a feature being reached for.
///
/// One event carrying the feature as a property, never an event per feature:
/// PostHog breaks a single insight down by property, where a name each is a
/// chart each to keep in step — and a feature added later then shows up in the
/// existing breakdown rather than needing a dashboard change to be visible at
/// all.
///
/// Reported on the feature *working*, not on the control being pressed. A click
/// that errored says nothing about adoption.
pub fn feature_used(feature: &'static str) {
    track("feature_used", json!({ "feature": feature }));
}

tokio::task_local! {
    /// Set around a serve call from a Dray app that reports the sessions it
    /// starts on this server itself, which it says in its hello.
    pub static CLIENT_COUNTS: bool;
}

/// Whether the call being served came from an app that reports what it
/// starts here, so this process must not report it a second time under its
/// own install id. False outside a serve call: the composer on this machine,
/// an agent's `dray new`, a phone.
pub fn client_counts() -> bool {
    CLIENT_COUNTS.try_with(|counts| *counts).unwrap_or(false)
}

/// Reports a session this process just wrote down, on this machine. Whether
/// it is a bot's is a few file reads, so it is worked out in the spawned half
/// rather than in front of the create.
pub fn session_started(item: &SessionIndexItem) {
    let item = item.clone();
    // Read before the spawn, which leaves the serve call's task-local behind.
    let asked = client();
    crate::spawn(async move {
        let bot = crate::bots::bot_at(&item.cwd).await.is_some();
        let role = BotRole { bot, by_bot: !bot && crate::bots::in_bot_tree(&item).await };
        send("session_started", Throttle::None, session_properties(&item, role, started_via(&item, role, asked), None)).await;
    });
}

/// Whether this build can report at all: a key was compiled in. A server that
/// can says so in its hello to another machine, which then leaves the
/// sessions it starts there to this one.
pub fn reports() -> bool {
    api_key().is_some()
}

/// The machine a session runs on, where that is not the one reporting.
#[derive(Debug, Clone, Copy)]
pub struct Remote<'a> {
    /// What the server's welcome said, `None` from one too old to say.
    pub os: Option<&'a str>,
    /// The sandbox provider that made it, `boat` or `cloud`; `None` for a
    /// machine the reader keeps.
    pub sandbox: Option<&'static str>,
}

/// Reports a session started on another machine: by the reader's app on an
/// external server, or by `dray session new --machine` forwarding there.
///
/// The asker owns this count rather than the server: a Linux `dray-serve`
/// carries no key and sends nothing, and a remote Mac would count it under
/// its own install as a local session of somebody else.
///
/// `bot` is whether it runs in one of that server's bot folders, `by_bot`
/// whether a bot's session asked for it. `asked` is the client somebody
/// pressed send in: the desktop app for the reader's own, none for a forward.
pub fn remote_session_started(item: &SessionIndexItem, remote: Remote, bot: bool, by_bot: bool, asked: Option<Client>) {
    let role = BotRole { bot, by_bot };
    track("session_started", session_properties(item, role, started_via(item, role, asked), Some(remote)));
}

/// What a session is to bots.
#[derive(Debug, Clone, Copy, Default)]
struct BotRole {
    /// Runs in a bot's folder: its chat, or a routine's run.
    bot: bool,
    /// Started under a bot's session, at any depth, as its tasks are.
    by_bot: bool,
}

/// An OS as a closed tag, since a server's welcome is its own text.
fn os_tag(os: Option<&str>) -> &'static str {
    match os {
        Some("macos") => "macos",
        Some("linux") => "linux",
        Some("windows") => "windows",
        Some(_) => "other",
        None => "unknown",
    }
}

/// `session_started`'s properties. Read off the index entry, which is what was
/// actually written down; nothing about the prompt, the path or the server.
/// `machine_os` and `sandbox` say where it runs, on every start.
fn session_properties(item: &SessionIndexItem, role: BotRole, via: &'static str, remote: Option<Remote>) -> Value {
    let mut props = json!({
        "harness": item.harness,
        "model": item.model.as_str(),
        "effort": item.effort,
        "permission_mode": item.permission_mode,
        "fast": item.fast,
        "worktree": item.worktree_name.is_some(),
        "spawned": item.parent_session_id.is_some(),
        "bot": role.bot,
        "by_bot": role.by_bot,
        // A routine's run is a bot's session too; without this, a routine on a
        // short schedule would drown out the chats people actually open.
        "routine": item.routine_run.is_some(),
        "location": if remote.is_some() { "remote" } else { "local" },
        "via": via,
    });
    let (machine_os, sandbox) = match remote {
        // This process's own machine: the app on the reader's computer, or a
        // server with a key, which no sandbox image carries.
        None => (os_tag(Some(std::env::consts::OS)), "none"),
        Some(remote) => {
            props["remote_os"] = os_tag(remote.os).into();
            // Every sandbox provider runs Linux, so one too old to say is still known.
            let os = match (remote.os, remote.sandbox) {
                (None, Some(_)) => "linux",
                (os, _) => os_tag(os),
            };
            (os, remote.sandbox.unwrap_or("none"))
        }
    };
    props["machine_os"] = machine_os.into();
    props["sandbox"] = sandbox.into();
    props
}

/// Why connecting a sandbox provider failed: a closed set, never the
/// provider's own words.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ConnectFailure {
    /// Not shaped like a key at all.
    Malformed,
    /// The provider turned the key down.
    Rejected,
    /// The provider could not be reached.
    Unreachable,
    /// The key works but cannot do what Dray needs of it.
    NoAccess,
    /// Accepted, then could not be kept on the server.
    Save,
    /// Anything else, a server too old to connect one included.
    Other,
}

/// One step of a sandbox provider's connection.
#[derive(Debug, Clone, Copy)]
pub enum SandboxStep {
    Connected,
    Disconnected,
    Failed(ConnectFailure),
}

/// Reports a sandbox provider connected, disconnected or failing to connect in
/// Settings › Sandboxes: the provider (`boat`), never the key or the account.
pub fn sandbox(step: SandboxStep, provider: &'static str) {
    let (event, props) = sandbox_event(step, provider);
    track(event, props);
}

fn sandbox_event(step: SandboxStep, provider: &'static str) -> (&'static str, Value) {
    match step {
        SandboxStep::Connected => ("sandbox_connected", json!({ "provider": provider })),
        SandboxStep::Disconnected => ("sandbox_disconnected", json!({ "provider": provider })),
        SandboxStep::Failed(why) => ("sandbox_connect_failed", json!({ "provider": provider, "error": why })),
    }
}

/// What a sandbox was being made for: a task's machine, or a base job.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SandboxJob {
    Task,
    Build,
    UpdateDray,
    UpdateAgents,
    SignIns,
}

/// Which part of a sandbox job broke.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SandboxPhase {
    /// Making or waking the machine, up to its server answering.
    Start,
    /// A base job's own sandbox, before anything runs on it.
    Sandbox,
    Clone,
    Install,
    AppBuild,
    /// Moving a build's sandbox up a size.
    Resize,
    Save,
    UpdateDray,
    UpdateAgents,
    SignIns,
}

/// Why a sandbox job broke, as a closed set. Read off the provider's code or
/// Dray's own sentences on this machine; only the word leaves.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SandboxFailure {
    /// Ran out of memory at the largest size the plan starts.
    OutOfMemory,
    /// Ran out of memory and was moved up a size to run again: not a failure
    /// on its own, counted so how often builds outgrow their size shows.
    Resized,
    TimedOut,
    /// A command on the sandbox exited non-zero.
    CommandFailed,
    /// GitHub wouldn't show the repo to the login there, or to none.
    RepoAccess,
    /// The repo didn't fit on the sandbox's disk.
    DiskFull,
    /// The provider's plan doesn't start that size.
    PlanRefused,
    /// The base's snapshot was dropped for age.
    Expired,
    /// The provider could not be reached, or didn't answer in time.
    Unreachable,
    /// The provider answered with an error.
    ProviderRefused,
    /// The sandbox never reached running.
    NotStarted,
    /// It ran, but Dray's server on it never answered.
    NotAnswering,
    /// No key for that provider on this server.
    NotConnected,
    Other,
}

/// Reports a sandbox job breaking: provider, job, phase and reason, never
/// the repo, the sandbox's id or anybody's words. Not throttled: a start or
/// a build is something somebody asked for, minutes apart.
pub fn sandbox_failed(provider: &'static str, job: SandboxJob, phase: SandboxPhase, reason: SandboxFailure) {
    error("sandbox_failed", json!({ "provider": provider, "job": job, "phase": phase, "reason": reason }));
}

/// Where the `dray` CLI notes a failed command for this server to report,
/// one JSON line each, in this server's home (`apps/cli/src/report.rs`).
const CLI_FAILURES: &str = "cli-failures.jsonl";

/// Reports what the CLI noted, at start and every two minutes after: the CLI
/// holds no PostHog client, and a `dray setup` failing has no server up yet.
/// A stat when there is nothing, so the poll costs nothing.
pub async fn read_cli_failures() {
    loop {
        if let Ok(home) = crate::store::get_home_app_dir().await {
            // Once per kind, command, tool and reason per run, as every error
            // here: an agent retrying one failing command says it once.
            for (kind, props) in take_cli_failures(&home).await {
                let once = format!("{kind}/{}/{}/{}", props["command"], props["tool"], props["reason"]);
                send("error", Throttle::OncePerRun(once), error_properties(kind, props)).await;
            }
        }
        tokio::time::sleep(Duration::from_secs(120)).await;
    }
}

/// Takes the file whole, renamed first so a CLI writing meanwhile starts a
/// fresh one, and answers what in it reads as a CLI failure.
async fn take_cli_failures(home: &std::path::Path) -> Vec<(&'static str, Value)> {
    let taking = home.join("cli-failures.taking");
    if tokio::fs::rename(home.join(CLI_FAILURES), &taking).await.is_err() {
        return Vec::new();
    }
    let text = tokio::fs::read_to_string(&taking).await.unwrap_or_default();
    let _ = tokio::fs::remove_file(&taking).await;
    text.lines().take(HOLD_MAX).filter_map(cli_failure).collect()
}

/// One line the CLI wrote, as an `error`. The file is the user's to write
/// to, so every value is held to a word: lower-case letters, digits, `_`,
/// `-`, `.` and single spaces between subcommands, and nothing else passes.
fn cli_failure(line: &str) -> Option<(&'static str, Value)> {
    let Value::Object(line) = serde_json::from_str::<Value>(line).ok()? else { return None };
    let kind = match line.get("kind")?.as_str()? {
        "cli_failed" => "cli_failed",
        "cli_install" => "cli_install",
        _ => return None,
    };
    let word = |s: &str| {
        !s.is_empty()
            && s.len() <= 48
            && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-. ".contains(c))
    };
    let mut props = Map::new();
    for key in ["command", "reason", "tool", "cli_version"] {
        if let Some(value) = line.get(key).and_then(Value::as_str).filter(|s| word(s)) {
            props.insert(key.into(), value.into());
        }
    }
    (props.contains_key("command") && props.contains_key("reason")).then_some((kind, Value::Object(props)))
}

/// The tags a held error may carry back: every one an `error` sends. A key a
/// newer server adds is dropped rather than trusted.
const HELD_KEYS: [&str; 17] = [
    "kind", "location", "thread", "stage", "harness", "method", "subtype", "reason", "provider", "job", "phase",
    "command", "tool", "class", "remote", "server_version", "cli_version",
];

/// How many errors a keyless server keeps for the app; past this they drop.
const HOLD_MAX: usize = 64;

static HELD: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// Keeps an `error` this build has no key to send, for the reader's app to
/// take ([`take_held`]) and report under its own install id (#2240). Its
/// own opt-out was read already; the app reads the app's.
fn hold(properties: Value) {
    let Value::Object(mut props) = properties else { return };
    props.insert("server_version".into(), option_env!("DRAY_CLI_VERSION").unwrap_or(crate::about::version()).into());
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if held.len() < HOLD_MAX {
        held.push(Value::Object(props));
    }
}

/// The errors held here, handed over once: only to an app that counts for
/// itself, so a phone or the island never takes them.
pub fn take_held() -> Vec<Value> {
    if !client_counts() {
        return Vec::new();
    }
    std::mem::take(&mut *HELD.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Reports errors another server held for this app ([`take_held`]), as this
/// install's, each marked `remote` with that machine's OS and sandbox. Only
/// [`HELD_KEYS`] survive, and only as short scalars.
pub fn remote_errors(held: Vec<Value>, remote: Remote) {
    for props in held {
        if let Some(props) = remote_error_properties(props, remote) {
            track("error", props);
        }
    }
}

fn remote_error_properties(props: Value, remote: Remote) -> Option<Value> {
    let Value::Object(props) = props else { return None };
    let mut kept: Map<String, Value> =
        props.into_iter().filter(|(k, v)| HELD_KEYS.contains(&k.as_str()) && short_scalar(v)).collect();
    kept.get("kind")?.as_str()?;
    kept.insert("remote".into(), true.into());
    kept.insert("remote_os".into(), os_tag(remote.os).into());
    kept.insert("sandbox".into(), remote.sandbox.unwrap_or("none").into());
    Some(Value::Object(kept))
}

/// The kind of client that drove something, from its hello: never more about
/// the device than this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    Desktop,
    Ios,
    Android,
    Web,
}

impl Client {
    /// What a hello names. One naming nothing that `counts` is the desktop app
    /// from before it said so; any other is too old to tell.
    pub fn of_hello(client: Option<&str>, counts: bool) -> Option<Client> {
        match client {
            // The island runs beside the desktop app, on the same machine.
            Some("desktop" | "island") => Some(Client::Desktop),
            Some("ios") => Some(Client::Ios),
            Some("android") => Some(Client::Android),
            Some("web") => Some(Client::Web),
            _ if counts => Some(Client::Desktop),
            _ => None,
        }
    }

    /// What a send's `device` says, for a phone too old to name itself.
    pub fn of_device(device: crate::session::Device) -> Option<Client> {
        use crate::session::Device;
        match device {
            Device::Iphone | Device::Ipad => Some(Client::Ios),
            Device::Android => Some(Client::Android),
            Device::Mac | Device::Windows | Device::Linux | Device::Island => Some(Client::Desktop),
            Device::Other => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Client::Desktop => "desktop",
            Client::Ios => "ios",
            Client::Android => "android",
            Client::Web => "web",
        }
    }
}

tokio::task_local! {
    /// The client a serve call came from, set around it by `serve.rs`.
    pub static CLIENT: Option<Client>;
}

/// The client the call being served came from; `None` outside a serve call
/// (the orchestration socket, a routine, a bot's own work).
pub fn client() -> Option<Client> {
    CLIENT.try_with(|client| *client).ok().flatten()
}

/// Who asked for a session, as `session_started`'s `via`: the client
/// somebody pressed send in, or what started it with nobody there. Not
/// `source`, which every event carries to tell the app from the site.
fn started_via(item: &SessionIndexItem, role: BotRole, asked: Option<Client>) -> &'static str {
    match (item.routine_run.is_some(), asked, role.by_bot) {
        (true, _, _) => "routine",
        (_, Some(client), _) => client.word(),
        (_, None, true) => "bot",
        // `dray session new`, from a terminal or an agent.
        (_, None, false) => "cli",
    }
}

/// The calls that are somebody using a client, never one polling.
const READER_CALLS: [&str; 6] = ["send_msg", "start_bot", "start_pr_session", "respond_permission", "answer_questions", "set_viewing"];

/// Reports that `client` was used on this server today, once a day per kind:
/// how much the phone apps are used beside the desktop, with nothing tracked
/// inside either phone app.
pub fn client_used(client: Option<Client>, cmd: &str, args: &Value) {
    let Some(client) = client else { return };
    // An empty `set_viewing` is a client saying it looks at nothing.
    if !READER_CALLS.contains(&cmd) || (cmd == "set_viewing" && args["sessions"].as_array().is_none_or(Vec::is_empty)) {
        return;
    }
    track_daily("client_active_day", format!("client_active_day/{}", client.word()), json!({ "client": client.word() }));
}

/// The client whose send opened each session's next turn, for
/// [`turn_completed`]. A send from no client takes its entry out, so a
/// relay after a phone's message is not the phone's.
static TURN_CLIENT: Mutex<BTreeMap<String, Client>> = Mutex::new(BTreeMap::new());

/// Notes who sent the prompt now reaching `session_id`'s agent: a client's
/// kind, or none for a relay, a routine or Dray's own prompt.
pub fn note_turn_client(session_id: &str, client: Option<Client>) {
    let mut by_session = TURN_CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    match client {
        Some(client) => by_session.insert(session_id.to_string(), client),
        None => by_session.remove(session_id),
    };
}

/// Counts a turn that finished, never one event a turn: a busy day is
/// hundreds of them, so they go out as one `turns_daily` per harness, `via`
/// and `client` a day (#2245). The process running a turn is the only one
/// that sees it, so nothing else counts it.
pub fn turn_completed(session_id: &str, harness: Harness) {
    let asked = TURN_CLIENT.lock().unwrap_or_else(|e| e.into_inner()).get(session_id).copied();
    let session_id = session_id.to_string();
    crate::spawn(async move {
        let via = match asked {
            Some(client) => client.word(),
            None => match crate::store::get_session_index_item(&session_id).await {
                Ok(Some(item)) => {
                    let bot = crate::bots::bot_at(&item.cwd).await.is_some();
                    let role = BotRole { bot, by_bot: bot || crate::bots::in_bot_tree(&item).await };
                    started_via(&item, role, None)
                }
                _ => "cli",
            },
        };
        let props = json!({
            "harness": harness,
            "via": via,
            "client": asked.map_or("none", Client::word),
            "location": "local",
        });
        match reports() {
            true => add_daily(LOCAL_TURNS, props, 1, chrono::Local::now().to_rfc3339()).await,
            // Counted for the app, which folds it into its own day.
            false => {
                send("turns_daily", Throttle::None, props).await;
            }
        }
    });
}

/// Where a process keeps the turns it counted today, in its home, so a
/// restart mid-day loses none. Two files, since the app and its server share
/// a home on a Mac and only the server runs turns, only the app collects.
const LOCAL_TURNS: &str = "turns-daily.json";
/// The Rune app has one of its own: it may share a home with the installed
/// app, and each rewrites its file whole, so one between them would lose counts.
const REMOTE_TURNS: &str = match cfg!(feature = "desktop") {
    true => "turns-daily-remote.json",
    false => "turns-daily-remote-rune.json",
};

static DAILY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Adds `n` turns under `props` on `at`'s day, then sends any day before today.
/// Nothing is kept while analytics is off, so turning it back on never sends
/// what was counted meanwhile.
async fn add_daily(file: &'static str, props: Value, n: u64, at: String) {
    // Kept on disk until the day is sent, so an added agent's id never lands.
    let Value::Object(mut props) = without_acp_ids(props) else { return };
    props.extend(app_properties());
    let _held = DAILY.lock().await;
    let Ok(home) = crate::store::get_home_app_dir().await else { return };
    let path = home.join(file);
    let mut days = read_daily(&path).await;
    if enabled().await {
        merge_daily(&mut days, props, n, at);
    }
    flush_daily_at(&path, days, &today()).await;
}

/// Sends the days before today that `file` still holds: at start and every
/// ten minutes, so a day goes out though no turn follows it.
pub async fn flush_daily(file: &'static str) {
    let _held = DAILY.lock().await;
    let Ok(home) = crate::store::get_home_app_dir().await else { return };
    let path = home.join(file);
    let days = read_daily(&path).await;
    if !days.is_empty() {
        flush_daily_at(&path, days, &today()).await;
    }
}

/// [`flush_daily`] for the server's own turns, every ten minutes.
pub async fn flush_local_turns() {
    loop {
        flush_daily(LOCAL_TURNS).await;
        tokio::time::sleep(Duration::from_secs(600)).await;
    }
}

/// [`flush_daily`] for the turns the app collected from other servers.
pub async fn flush_remote_turns() {
    flush_daily(REMOTE_TURNS).await;
}

/// The Feed's day, in the app's home: only the app draws the Feed.
const FEED_DAY: &str = "feed-daily.json";

/// Something the reader did in the Feed, or that became of a post there. Each
/// is a number in its day's `feed_daily`, and never says which post.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedCount {
    /// Gone to by the reader. The app starting on it is none.
    Opened,
    /// A post that came into sight.
    Shown,
    Liked,
    Replied,
    Answered,
    Skipped,
    Allowed,
    Denied,
    MarkedRead,
    /// A shown post that left as its chat was read anywhere but there.
    ReadElsewhere,
    /// A shown post that left as its question was answered anywhere but there.
    AnsweredElsewhere,
}

impl FeedCount {
    pub const ALL: [FeedCount; 11] = [
        Self::Opened,
        Self::Shown,
        Self::Liked,
        Self::Replied,
        Self::Answered,
        Self::Skipped,
        Self::Allowed,
        Self::Denied,
        Self::MarkedRead,
        Self::ReadElsewhere,
        Self::AnsweredElsewhere,
    ];

    fn word(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::Shown => "shown",
            Self::Liked => "liked",
            Self::Replied => "replied",
            Self::Answered => "answered",
            Self::Skipped => "skipped",
            Self::Allowed => "allowed",
            Self::Denied => "denied",
            Self::MarkedRead => "marked_read",
            Self::ReadElsewhere => "read_elsewhere",
            Self::AnsweredElsewhere => "answered_elsewhere",
        }
    }
}

/// How long the Feed had been on as it was turned off, never the day it began.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub enum FeedKept {
    #[serde(rename = "under_1d")]
    UnderDay,
    #[serde(rename = "1d_3d")]
    Days,
    #[serde(rename = "3d_7d")]
    Week,
    #[serde(rename = "7d_30d")]
    Month,
    #[serde(rename = "over_30d")]
    Longer,
}

impl FeedKept {
    /// The bucket `ms` milliseconds fall in.
    pub fn of(ms: i64) -> FeedKept {
        match ms / (24 * 60 * 60 * 1000) {
            ..1 => Self::UnderDay,
            1..3 => Self::Days,
            3..7 => Self::Week,
            7..30 => Self::Month,
            _ => Self::Longer,
        }
    }
}

/// Reports the Feed's switch really moving: on, or off after that long.
pub fn feed_turned(off: Option<FeedKept>) {
    let (event, props) = feed_turned_event(off);
    track(event, props);
}

fn feed_turned_event(off: Option<FeedKept>) -> (&'static str, Value) {
    let props = match off {
        None => json!({ "feature": "feed_on" }),
        Some(kept) => json!({ "feature": "feed_off", "on_for": kept }),
    };
    ("feature_used", props)
}

/// Keeps whether the Feed is on where the server finds it: `active_day` goes out
/// from either, and only the app has the switch.
pub async fn feed_is(on: bool) {
    // In turn, or an off right after an on reads what the on has yet to replace.
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = TURN.lock().await;
    if settings::read().await.feed == Some(on) {
        return;
    }
    if let Err(e) = settings::update(|s| s.feed = Some(on)).await {
        eprintln!("[settings write err] {e:#}");
    }
}

/// Counts something in the Feed today, never an event each.
pub async fn feed_count(what: FeedCount) {
    add_feed(Some(what)).await;
}

/// Notes a day the app was used with the Feed on, so one it is ignored on goes
/// out too, in zeros.
pub async fn feed_day() {
    if counts_feed() && enabled().await && claim_day("feed_daily".into(), today()) {
        add_feed(None).await;
    }
}

/// Sends the Feed's days before today, for a launch with it off.
pub async fn flush_feed() {
    flush_daily(FEED_DAY).await;
}

/// Only a build that can report keeps a day, or a dev one, which prints it.
fn counts_feed() -> bool {
    reports() || cfg!(debug_assertions)
}

async fn add_feed(what: Option<FeedCount>) {
    if !counts_feed() {
        return;
    }
    let _held = DAILY.lock().await;
    let Ok(home) = crate::store::get_home_app_dir().await else { return };
    let path = home.join(FEED_DAY);
    let mut days = read_daily(&path).await;
    if enabled().await {
        merge_feed(&mut days, what, chrono::Local::now().to_rfc3339());
    }
    flush_daily_at(&path, days, &today()).await;
}

/// Adds one to `what` on `at`'s day, which is one entry whatever happens in it:
/// an update half-way through leaves it to the newer version.
fn merge_feed(days: &mut Vec<Counted>, what: Option<FeedCount>, at: String) {
    let day = at.get(..10).map(str::to_string);
    let same = |c: &Counted| c.at.get(..10).map(str::to_string) == day;
    let at_day = days.iter().position(same).unwrap_or_else(|| {
        let props = FeedCount::ALL.map(|c| (c.word().to_string(), 0.into())).into_iter().collect();
        days.push(Counted { event: "feed_daily".into(), props, count: 1, at: at.clone() });
        days.len() - 1
    });
    let counted = &mut days[at_day];
    counted.props.extend(app_properties());
    if at > counted.at {
        counted.at = at;
    }
    if let Some(what) = what {
        let n = counted.props.get(what.word()).and_then(Value::as_u64).unwrap_or(0);
        counted.props.insert(what.word().into(), n.saturating_add(1).into());
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

async fn read_daily(path: &std::path::Path) -> Vec<Counted> {
    let text = tokio::fs::read_to_string(path).await.unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// Adds `n` to the count under `props` on `at`'s day, keeping its latest time.
fn merge_daily(days: &mut Vec<Counted>, props: Map<String, Value>, n: u64, at: String) {
    let day = at.get(..10).map(str::to_string);
    if let Some(c) = days.iter_mut().find(|c| c.props == props && c.at.get(..10).map(str::to_string) == day) {
        c.count = c.count.saturating_add(n);
        if at > c.at {
            c.at = at;
        }
    } else if days.len() < COUNTS_MAX {
        days.push(Counted { event: "turns_daily".into(), props, count: n, at });
    }
}

/// Writes back today's counts and sends the rest, the file first: a send
/// that fails loses a day's figure, never reports one twice. While analytics
/// is off nothing is kept, so turning it on sends nothing from before.
async fn flush_daily_at(path: &std::path::Path, days: Vec<Counted>, today: &str) {
    let (past, kept) = match enabled().await {
        true => due(days, today),
        false => (Vec::new(), Vec::new()),
    };
    let body = serde_json::to_vec(&kept).unwrap_or_default();
    if crate::store::write_private_atomic(path, &body).is_err() {
        return;
    }
    let events = past.into_iter().map(daily_event).collect::<Vec<_>>();
    if !events.is_empty() {
        send_batch(events).await;
    }
}

/// The days before `today`, to send, and today's, to keep.
fn due(days: Vec<Counted>, today: &str) -> (Vec<Counted>, Vec<Counted>) {
    days.into_iter().partition(|c| c.at.get(..10).is_some_and(|d| d < today))
}

/// One day's count as the event it goes out as, on that day.
fn daily_event(c: Counted) -> (&'static str, Value, Option<String>) {
    let mut props = c.props;
    if c.event == "feed_daily" {
        return ("feed_daily", Value::Object(props), Some(c.at));
    }
    props.insert("count".into(), c.count.into());
    ("turns_daily", Value::Object(props), Some(c.at))
}

/// The usage a keyless server counts for the app, each event with the keys
/// it keeps. Anything else, and any other key, stays on the server.
const USAGE: [(&str, &[&str]); 7] = [
    (
        "session_started",
        &["harness", "model", "effort", "permission_mode", "fast", "worktree", "spawned", "bot", "by_bot", "routine", "via"],
    ),
    ("turns_daily", &["harness", "via", "client"]),
    ("active_day", &["via"]),
    ("client_active_day", &["client"]),
    ("feature_used", &["feature", "kind"]),
    ("bot_created", &["via", "harness"]),
    ("routine_added", &["schedule", "check"]),
];

/// The features a server counts on its own: a message to a bot from a client,
/// a routine's run and a plugin installed there. Every other one is the app's
/// or the Mac's.
const USAGE_FEATURES: [&str; 3] = ["bot_message", "routine_run", "plugin_added"];

/// `event`'s name and kept keys where a keyless server counts it.
fn usage_of(event: &str, props: &Value) -> Option<(&'static str, &'static [&'static str])> {
    let (name, keys) = USAGE.iter().find(|(name, _)| *name == event)?;
    if *name == "feature_used" && !props["feature"].as_str().is_some_and(|f| USAGE_FEATURES.contains(&f)) {
        return None;
    }
    Some((name, keys))
}

/// A value fit to ride as a tag: a short string or a scalar.
fn short_scalar(v: &Value) -> bool {
    match v {
        Value::String(s) => s.len() <= 120,
        Value::Bool(_) | Value::Number(_) | Value::Null => true,
        _ => false,
    }
}

/// How many distinct counts a keyless server keeps; past this new ones drop.
const COUNTS_MAX: usize = 256;

/// One count a keyless server keeps: the event, its closed tags, how many,
/// and when the first of them happened, so the app reports it on its day.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Counted {
    event: String,
    props: Map<String, Value>,
    count: u64,
    at: String,
}

static COUNTED: Mutex<Vec<Counted>> = Mutex::new(Vec::new());

/// Counts a usage event this build has no key to send, for the reader's app
/// to take ([`take_usage`]). Counts, not events, so a day of turns costs one
/// entry; split by local date so a count never moves an event's day.
fn count(event: &'static str, keys: &[&str], properties: Value) {
    let Value::Object(props) = properties else { return };
    let mut props: Map<String, Value> = props.into_iter().filter(|(k, v)| keys.contains(&k.as_str()) && short_scalar(v)).collect();
    props.insert("server_version".into(), option_env!("DRAY_CLI_VERSION").unwrap_or(crate::about::version()).into());
    let at = chrono::Local::now().to_rfc3339();
    let mut counted = COUNTED.lock().unwrap_or_else(|e| e.into_inner());
    let same_day = |c: &Counted| c.at.get(..10) == at.get(..10);
    if let Some(c) = counted.iter_mut().find(|c| c.event == event && c.props == props && same_day(c)) {
        c.count += 1;
        // A day's turns go out stamped with its last, so their count keeps it;
        // every other count keeps its first.
        if event == "turns_daily" {
            c.at = at;
        }
    } else if counted.len() < COUNTS_MAX {
        counted.push(Counted { event: event.into(), props, count: 1, at });
    }
}

/// The usage counted here, handed over once and only to an app that counts
/// for itself, as [`take_held`] is.
pub fn take_usage() -> Vec<Counted> {
    if !client_counts() {
        return Vec::new();
    }
    std::mem::take(&mut *COUNTED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Most of one count the app expands into events, so a server cannot flood
/// this install's numbers.
const COUNT_MAX: u64 = 2000;

/// Most events the app makes of one collection from one server.
const REMOTE_MAX: usize = 5000;

/// Most turns a day the app takes from one server's count.
const TURNS_MAX: u64 = 100_000;

/// Reports usage another server counted ([`take_usage`]) as this install's,
/// one event per count at the time the server first saw it, each marked
/// `remote` with that machine's OS and sandbox. Only [`USAGE`]'s keys survive.
pub fn remote_usage(counted: Vec<Value>, remote: Remote) {
    // No more records than a server keeps, nor events than [`REMOTE_MAX`],
    // so a server answering wrongly can't make this app build millions.
    let (turns, rest): (Vec<_>, Vec<_>) =
        counted.into_iter().take(COUNTS_MAX).partition(|c| c["event"] == "turns_daily");
    let events: Vec<_> =
        rest.into_iter().filter_map(|c| remote_usage_events(c, remote)).flatten().take(REMOTE_MAX).collect();
    let turns: Vec<_> = turns.into_iter().filter_map(|c| remote_turns(c, remote)).collect();
    crate::spawn(async move {
        if !events.is_empty() {
            send_batch(events).await;
        }
        // Folded into this install's own day rather than sent as they come,
        // which would be one event per server every ten minutes.
        for (props, n, at) in turns {
            add_daily(REMOTE_TURNS, props, n, at).await;
        }
    });
}

/// A server's turn count as this app keeps it: its closed tags, marked
/// remote with that machine's OS and sandbox, and never its version, which
/// would split one day's figure in two across an update.
fn remote_turns(counted: Value, remote: Remote) -> Option<(Value, u64, String)> {
    let counted: Counted = serde_json::from_value(counted).ok()?;
    let (_, keys) = usage_of(&counted.event, &Value::Null)?;
    // On this app's clock, so the server's day and the app's are the same day
    // and one still under way is never sent early.
    let at = chrono::DateTime::parse_from_rfc3339(&counted.at).ok()?.with_timezone(&chrono::Local).to_rfc3339();
    let mut props: Map<String, Value> =
        counted.props.into_iter().filter(|(k, v)| keys.contains(&k.as_str()) && short_scalar(v)).collect();
    props.insert("location".into(), "remote".into());
    props.insert("remote".into(), true.into());
    props.insert("remote_os".into(), os_tag(remote.os).into());
    props.insert("sandbox".into(), remote.sandbox.unwrap_or("none").into());
    Some((Value::Object(props), counted.count.min(TURNS_MAX), at))
}

fn remote_usage_events(counted: Value, remote: Remote) -> Option<Vec<(&'static str, Value, Option<String>)>> {
    let counted: Counted = serde_json::from_value(counted).ok()?;
    let (event, keys) = usage_of(&counted.event, &Value::Object(counted.props.clone()))?;
    let mut props: Map<String, Value> = counted
        .props
        .into_iter()
        .filter(|(k, v)| (keys.contains(&k.as_str()) || k == "server_version") && short_scalar(v))
        .collect();
    props.insert("remote".into(), true.into());
    if event == "session_started" {
        // As `session_properties` marks a remote start the app made there.
        props.insert("location".into(), "remote".into());
        let os = match (remote.os, remote.sandbox) {
            (None, Some(_)) => "linux",
            (os, _) => os_tag(os),
        };
        props.insert("machine_os".into(), os.into());
    }
    props.insert("remote_os".into(), os_tag(remote.os).into());
    props.insert("sandbox".into(), remote.sandbox.unwrap_or("none").into());
    let at = chrono::DateTime::parse_from_rfc3339(&counted.at).ok().map(|at| at.to_rfc3339());
    let props = Value::Object(props);
    Some((0..counted.count.min(COUNT_MAX)).map(|_| (event, props.clone(), at.clone())).collect())
}

/// Reports a bot made: `via` `app` from New bot (desktop or phone), `cli`
/// from `dray bot new`. The harness rides only where it is known: a bot made
/// from the CLI with no pick gets its agent at its first message, and that
/// chat's `session_started` (`bot: true`) says which.
pub fn bot_created(harness: Option<Harness>, via: &'static str) {
    let mut props = json!({ "via": via });
    if let Some(harness) = harness {
        props["harness"] = json!(harness);
    }
    track("bot_created", props);
}

/// Reports `bot_message` where `session_id` is a bot's chat. Called from the
/// `send_msg` command alone, which only somebody pressing send reaches; a
/// bot's message to another bot, a task's report and a routine's prompt all
/// reach the session manager directly.
pub fn message_sent(session_id: String) {
    crate::spawn(async move {
        let Ok(Some(item)) = crate::store::get_session_index_item(&session_id).await else { return };
        if item.routine_run.is_none() && crate::bots::bot_at(&item.cwd).await.is_some() {
            send("feature_used", Throttle::None, json!({ "feature": "bot_message" })).await;
        }
    });
}

/// Reports a routine a bot just set up: which kind of schedule, never its
/// times, and whether it has a check.
pub fn routine_added(every: bool, check: bool) {
    track("routine_added", json!({ "schedule": if every { "every" } else { "at" }, "check": check }));
}

/// Reports something that broke, by **where** it broke and never by what it
/// said.
///
/// One event with the kind as a property, the bargain [`feature_used`] makes,
/// so a fourth kind later shows up in the existing breakdown rather than
/// needing a dashboard change to be visible at all.
///
/// The rule every call site here has to keep: an error string or a stack frame
/// carries file paths, and a path carries the project, the branch and the
/// client's name. The settings dialog promises prompts, code and conversations
/// are never collected, so `properties` may hold a closed set of tags — a
/// stage, a harness, a `file:line` of our own source — and never a `String`
/// that came out of an error.
/// An added agent's harness names an id the reader chose, so every
/// `acp:<id>` value goes as `acp` alone, whichever call site sent it.
fn without_acp_ids(properties: Value) -> Value {
    match properties {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| match v {
                    Value::String(s) if s.starts_with(crate::harness::ACP_PREFIX) => (k, Value::String("acp".into())),
                    other => (k, other),
                })
                .collect(),
        ),
        other => other,
    }
}

pub fn error(kind: &'static str, properties: Value) {
    track("error", error_properties(kind, properties));
}

/// The merge [`error`] sends, split out because it is the one part of that call
/// a test can hold: the kind goes in **last**, so a call site carrying one of
/// its own cannot rename what the breakdown is read by. The opposite of
/// [`track`]'s rule, where a call site correcting a base property is the point.
fn error_properties(kind: &'static str, properties: Value) -> Value {
    let mut props = Map::new();
    if let Value::Object(extra) = properties {
        props.extend(extra);
    }
    props.insert("kind".into(), kind.into());

    Value::Object(props)
}

/// Why an agent's turn ended in failure, as a closed set. Read off the turn's
/// own words on this machine by [`turn_failure`]; only the word leaves.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TurnFailure {
    /// Not signed in, or the login or key was turned down.
    Auth,
    /// A usage or rate limit.
    RateLimit,
    /// Out of credit, or a billing problem on the account.
    Billing,
    Overloaded,
    /// The provider answered with a 5xx.
    ServerError,
    /// The provider could not be reached, or the stream dropped.
    Network,
    /// The conversation no longer fits the model's context.
    ContextLimit,
    /// The provider refused the request as malformed (a 4xx besides those above).
    BadRequest,
    MaxTokens,
    MaxTurns,
    Refusal,
    /// The agent's own process ended with the turn still open.
    ProcessExited,
    Other,
}

/// Why an agent could not be started, as a closed set.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum StartFailure {
    /// Its CLI is not on this machine, found before anything was spawned.
    NotInstalled,
    /// The spawn itself found no binary.
    NotFound,
    PermissionDenied,
    /// It ran and never answered, or the spawn itself took too long.
    TimedOut,
    /// Not signed in, so it would open no session.
    SignedOut,
    /// It ran and exited, saying nothing listed here.
    Exited,
    /// A signal ended it: macOS over its signature, or the machine out of memory.
    Killed,
    /// An extension the reader added threw while it loaded.
    BadExtension,
    /// It is too old, or too new, for an option Dray passes.
    UnknownOption,
    NodeTooOld,
    NodeMissing,
    /// Built for another CPU or system, or a library it needs is missing.
    WrongBuild,
    /// Its own files are incomplete.
    BrokenInstall,
    /// The conversation to resume, or its folder, is gone or not readable.
    SessionMissing,
    /// It answered, and refused to open the session.
    Refused,
    DiskFull,
    TooManyFiles,
    OutOfMemory,
    Other,
}

/// Reports an agent's turn failing, at most once per harness and reason per
/// run: a session stuck on an expired login fails every turn alike, and the
/// second says nothing the first did not.
pub fn turn_failed(harness: Harness, reason: TurnFailure) {
    agent_error("turn_failed", harness, json!(reason));
}

/// Reports an agent that could not be started, once per harness and reason
/// per run.
pub fn agent_start_failed(harness: Harness, reason: StartFailure) {
    agent_error("agent_start_failed", harness, json!(reason));
}

/// Claimed inside [`send`], after the opt-out, as a day is: claimed here, a
/// failure while reporting was off would use up the run's one report.
fn agent_error(kind: &'static str, harness: Harness, reason: Value) {
    let props = agent_error_properties(harness, reason);
    let once = format!("{kind}/{}/{}", props["harness"], props["reason"]);
    crate::spawn(send("error", Throttle::OncePerRun(once), error_properties(kind, props)));
}

/// A harness this build cannot name is another build's own spelling, so it
/// goes as `other` rather than as its text.
fn agent_error_properties(harness: Harness, reason: Value) -> Value {
    let harness = match harness {
        Harness::Other(_) => "other".to_string(),
        // An added agent's id is the reader's, so only the kind is sent.
        Harness::Acp(_) => "acp".to_string(),
        known => known.wire_name(),
    };
    json!({ "harness": harness, "reason": reason })
}

/// Whether `key` is new this run. Process-wide on purpose, like the parse
/// failures' set beside it.
fn first_report(key: String) -> bool {
    static REPORTED: Mutex<std::collections::BTreeSet<String>> = Mutex::new(std::collections::BTreeSet::new());
    REPORTED.lock().unwrap_or_else(|e| e.into_inner()).insert(key)
}

/// What a failed turn failed of, or `None` for a turn that did not fail or
/// that the reader stopped. Reads the wire's stop reason first, then the
/// sentence the harness wrote, which carries the API's status where nothing
/// else does: Claude Code says `API Error: 529 Overloaded`, `Request
/// rejected (429)`, `Credit balance is too low`. The sentence is read here
/// and never leaves; only the word answered does.
pub fn turn_failure(
    failed: bool,
    stop_reason: Option<&str>,
    auth_failed: bool,
    final_text: Option<&str>,
) -> Option<TurnFailure> {
    let stop = stop_reason.unwrap_or_default();
    // The reader's own Stop, as `drawsFailure` reads it.
    if !failed || stop.starts_with("aborted") {
        return None;
    }
    if auth_failed {
        return Some(TurnFailure::Auth);
    }
    if let Some(reason) = stop_failure(stop) {
        return Some(reason);
    }
    let text = final_text.unwrap_or_default().to_lowercase();
    Some(text_failure(&text).unwrap_or(TurnFailure::Other))
}

/// A stop reason that already names the failure: Claude Code's
/// `terminal_reason`, ACP's `stop_reason`, Codex's `codexErrorInfo` kind.
/// Matched lowercased: Codex sends `UsageLimitExceeded` where its own types
/// and other unions say `usageLimitExceeded`.
fn stop_failure(stop: &str) -> Option<TurnFailure> {
    use TurnFailure::*;
    Some(match stop.to_ascii_lowercase().as_str() {
        "process_exited" => ProcessExited,
        "max_tokens" => MaxTokens,
        "max_turn_requests" | "max_turns" | "error_max_turns" => MaxTurns,
        "refusal" | "refused" => Refusal,
        "prompt_too_long" | "contextwindowexceeded" => ContextLimit,
        "unauthorized" => Auth,
        "usagelimitexceeded" => RateLimit,
        "serveroverloaded" => Overloaded,
        "internalservererror" => ServerError,
        "httpconnectionfailed" | "responsestreamconnectionfailed" | "responsestreamdisconnected"
        | "responsetoomanyfailedattempts" => Network,
        "badrequest" => BadRequest,
        _ => return None,
    })
}

/// The failure a harness's own sentence names, `text` lowercased.
fn text_failure(text: &str) -> Option<TurnFailure> {
    use TurnFailure::*;
    let has = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
    // Dray's own words for an ACP agent whose process ended mid-turn.
    if has(&["exited before finishing"]) {
        return Some(ProcessExited);
    }
    if let Some(status) = http_status(text) {
        return Some(match status {
            401 | 403 => Auth,
            402 => Billing,
            413 => ContextLimit,
            429 => RateLimit,
            529 => Overloaded,
            500..=599 => ServerError,
            _ => BadRequest,
        });
    }
    if has(&["not logged in", "/login", "invalid api key", "failed to authenticate", "unauthorized", "api key"]) {
        return Some(Auth);
    }
    if has(&["credit balance", "billing", "insufficient credit", "payment required"]) {
        return Some(Billing);
    }
    if has(&["usage limit", "rate limit", "rate_limit", "limit reached", "quota", "too many requests"]) {
        return Some(RateLimit);
    }
    if has(&["overloaded"]) {
        return Some(Overloaded);
    }
    if has(&["prompt is too long", "context window", "context length", "maximum context"]) {
        return Some(ContextLimit);
    }
    if has(&["connection", "econnrefused", "econnreset", "etimedout", "fetch failed", "network", "timed out", "dns"]) {
        return Some(Network);
    }
    if has(&["internal server error", "server error", "bad gateway", "service unavailable"]) {
        return Some(ServerError);
    }
    if has(&["refused this prompt"]) {
        return Some(Refusal);
    }
    None
}

/// The HTTP status a failure sentence names, where it names one the way the
/// agents write it: `API Error: 529`, `(429)`, `status 500`, `status code 401`,
/// or leading the sentence as the OpenAI SDK pi runs on does (`429 status code`).
fn http_status(text: &str) -> Option<u16> {
    let status_at = |rest: &str| -> Option<u16> {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let next = rest[digits.len()..].chars().next();
        let code: u16 = digits.parse().ok().filter(|_| digits.len() == 3)?;
        ((400..600).contains(&code) && !next.is_some_and(|c| c.is_ascii_alphanumeric())).then_some(code)
    };
    if let Some(code) = status_at(text) {
        return Some(code);
    }
    for marker in ["api error: ", "status code ", "status: ", "status ", "http "] {
        for (at, _) in text.match_indices(marker) {
            if let Some(code) = status_at(&text[at + marker.len()..]) {
                return Some(code);
            }
        }
    }
    text.match_indices('(').find_map(|(at, _)| {
        let rest = &text[at + 1..];
        status_at(rest).filter(|_| rest.get(3..4) == Some(")"))
    })
}

/// What a failed spawn failed of, read off the error chain's own types.
pub fn start_failure(err: &anyhow::Error) -> StartFailure {
    use crate::harness::{codex::rpc::RpcError, rpc::{Refused, Unanswered}, start_error::Died};
    if let Some(died) = err.downcast_ref::<Died>() {
        return died.reason;
    }
    if let Some(unanswered) = err.downcast_ref::<Unanswered>() {
        return if unanswered.exited { StartFailure::Exited } else { StartFailure::TimedOut };
    }
    if let Some(refused) = err.downcast_ref::<Refused<RpcError>>() {
        return rpc_refusal(&refused.error);
    }
    if err.is::<Refused<String>>() {
        return StartFailure::Refused;
    }
    if err.is::<crate::harness::acp_agent::driver::SignedOut>() {
        return StartFailure::SignedOut;
    }
    for cause in err.chain() {
        if let Some(io) = cause.downcast_ref::<std::io::Error>() {
            return match io.kind() {
                std::io::ErrorKind::NotFound => StartFailure::NotFound,
                std::io::ErrorKind::PermissionDenied => StartFailure::PermissionDenied,
                std::io::ErrorKind::TimedOut => StartFailure::TimedOut,
                std::io::ErrorKind::StorageFull => StartFailure::DiskFull,
                std::io::ErrorKind::OutOfMemory => StartFailure::OutOfMemory,
                _ => io.raw_os_error().map_or(StartFailure::Other, os_start_failure),
            };
        }
        if cause.is::<tokio::time::error::Elapsed>() {
            return StartFailure::TimedOut;
        }
    }
    StartFailure::Other
}

/// What a JSON-RPC agent refused a session over. ACP's `auth_required` is
/// -32000, a code others reuse, so its words are asked too.
fn rpc_refusal(error: &crate::harness::codex::rpc::RpcError) -> StartFailure {
    let message = error.message.to_lowercase();
    let code = error.data.as_ref().and_then(|d| d["code"].as_str());
    if error.code == -32000 && ["authenticat", "unauthorized", "logged in", "sign in"].iter().any(|n| message.contains(n)) {
        StartFailure::SignedOut
    } else if code == Some("FS_NOT_FOUND") || message.contains("not found") {
        StartFailure::SessionMissing
    } else {
        StartFailure::Refused
    }
}

/// The spawn errors std gives no kind for, by their number.
fn os_start_failure(code: i32) -> StartFailure {
    match code {
        // ENOEXEC, and macOS' EBADARCH and EBADMACHO.
        8 | 86 | 88 if cfg!(unix) => StartFailure::WrongBuild,
        23 | 24 if cfg!(unix) => StartFailure::TooManyFiles,
        // ERROR_BAD_EXE_FORMAT, ERROR_EXE_MACHINE_TYPE_MISMATCH.
        193 | 216 if cfg!(windows) => StartFailure::WrongBuild,
        _ => StartFailure::Other,
    }
}

/// Reports panics by location, and leaves what a panic *does* alone.
///
/// Two closed things go out: `file:line` from the panic's own `Location`, and
/// the thread's name, which is one this app or tokio chose. **The payload never
/// does** — a panic message is arbitrary text, and `expect` is routinely handed
/// a path to explain itself with.
///
/// Chained to the previous hook rather than replacing it, so the default
/// printing and whatever the profile does about aborting are unchanged.
/// Fire-and-forget like every other event: a panic on the main thread takes the
/// process before the request could land, which is not a reason to hold a
/// dying app open. In the app it goes to disk first ([`crate::crash`]), so the
/// next launch sends what never landed.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();

    std::panic::set_hook(Box::new(move |info| {
        let panic = crate::crash::Panic {
            location: info
                .location()
                .map(|at| format!("{}:{}", trim_source_path(at.file()), at.line())),
            thread: std::thread::current().name().map(str::to_string),
        };
        let owed = crate::crash::record_panic(&panic);
        let props = error_properties("panic", json!(panic));
        crate::spawn(async move {
            if send("error", Throttle::None, props).await && owed {
                crate::crash::panic_sent(&panic);
            }
        });

        previous(info);
    }));
}

/// Cuts the build machine out of a panic's source path.
///
/// A `Location` is baked in at compile time, so it names wherever this was
/// built and never the reader's disk — this crate's own code reports
/// `src/session.rs`, but a dependency reports the release runner's home
/// directory on the way to the cargo registry, and the app's own path on a
/// local build. Cargo's `trim-paths` is the proper cure and is not stable on
/// the toolchain the release workflow pins, so the report trims instead: a
/// registry or git checkout keeps the part naming the crate, and anything else
/// still absolute is cut to its file name, since an absolute path arriving here
/// came from a build directory.
fn trim_source_path(file: &str) -> &str {
    for marker in ["/registry/src/", "/git/checkouts/"] {
        if let Some((_, crate_path)) = file.split_once(marker) {
            return crate_path;
        }
    }

    if file.starts_with('/') {
        return file.rsplit('/').next().unwrap_or(file);
    }

    file
}

/// The body of [`track`], split out so the spawn site stays one line.
///
/// Best-effort throughout, like the notification path next door: analytics that
/// surfaced an error would be worse than analytics that went missing. A
/// non-success status is logged rather than dropped, since the two ways this
/// silently reports nothing — a wrong key and a wrong region — both land there.
/// How often an event may go, judged only once it is sure to.
enum Throttle {
    None,
    /// Once per local day per key: [`track_daily`].
    Daily(String),
    /// Once per run per key.
    OncePerRun(String),
}

impl Throttle {
    /// Whether this event still owes its report, marking it reported if so.
    fn claim(self) -> bool {
        match self {
            Throttle::None => true,
            Throttle::Daily(key) => claim_day(key, chrono::Local::now().format("%Y-%m-%d").to_string()),
            Throttle::OncePerRun(key) => first_report(key),
        }
    }
}

/// Answers whether the event is settled: sent, or never to be — reporting off,
/// no key, already reported. `false` only where a send was owed and failed.
async fn send(event: &'static str, throttle: Throttle, properties: Value) -> bool {
    let properties = without_acp_ids(properties);
    let Some(key) = api_key() else {
        // Only errors and usage are kept for the app and only a dev build
        // prints the rest, so anything else on a keyless build costs no file read.
        let usage = usage_of(event, &properties);
        if !(event == "error" || usage.is_some() || cfg!(debug_assertions)) || !enabled().await || !throttle.claim() {
            return true;
        }
        // A dev build has no key, so this is the only way to see what it would
        // send: the whole property set, base included, as PostHog would get it.
        if cfg!(debug_assertions) {
            let props = Value::Object(event_properties(with_install(event, properties.clone()).await));
            eprintln!("[analytics] would send {}", json!({ "event": event, "properties": props }));
        }
        // A `dray-serve` ships with no key: its errors and usage wait for the app.
        match usage {
            _ if event == "error" => hold(properties),
            Some((event, keys)) => count(event, keys, properties),
            None => {}
        }
        return true;
    };

    if !enabled().await {
        return true;
    }

    let Some(distinct_id) = settings::ensure_install_id().await else {
        return false;
    };

    // After the id, never before it: see `track_daily`.
    if !throttle.claim() {
        return true;
    }

    let props = event_properties(with_install(event, properties).await);

    let body = json!({
        "api_key": key,
        "event": event,
        "distinct_id": distinct_id,
        "properties": props,
    });

    let endpoint = format!("{}/i/v0/e/", host());

    let request = crate::http().post(&endpoint).timeout(TIMEOUT).json(&body);
    match request.send().await {
        Ok(response) if !response.status().is_success() => {
            eprintln!("[analytics err] {} from {endpoint}", response.status());
            false
        }
        Err(e) => {
            eprintln!("[analytics err] {e}");
            false
        }
        Ok(_) => true,
    }
}

/// Sends events another server counted, each at the moment it happened
/// there, in one request per hundred rather than one each: a day of turns is
/// hundreds. The same gates as [`send`].
async fn send_batch(events: Vec<(&'static str, Value, Option<String>)>) {
    let Some(key) = api_key() else {
        if cfg!(debug_assertions) && enabled().await {
            for (event, properties, at) in events {
                let props = Value::Object(event_properties(with_install(event, properties).await));
                eprintln!("[analytics] would send {}", json!({ "event": event, "properties": props, "timestamp": at }));
            }
        }
        return;
    };
    if !enabled().await {
        return;
    }
    let Some(distinct_id) = settings::ensure_install_id().await else {
        return;
    };
    let mut batch = Vec::with_capacity(events.len());
    for (event, properties, at) in events {
        let properties = without_acp_ids(properties);
        let mut props = event_properties(with_install(event, properties).await);
        props.insert("distinct_id".into(), distinct_id.clone().into());
        let mut one = json!({ "event": event, "properties": props });
        if let Some(at) = at {
            one["timestamp"] = at.into();
        }
        batch.push(one);
    }
    let endpoint = format!("{}/batch/", host());
    for chunk in batch.chunks(100) {
        // Read again each request: the switch may go off mid-way.
        if !enabled().await {
            return;
        }
        let body = json!({ "api_key": key, "batch": chunk });
        match crate::http().post(&endpoint).timeout(TIMEOUT).json(&body).send().await {
            Ok(response) if !response.status().is_success() => {
                eprintln!("[analytics err] {} from {endpoint}", response.status());
            }
            Err(e) => eprintln!("[analytics err] {e}"),
            Ok(_) => {}
        }
    }
}

/// An event's properties as sent: [`base_properties`], the user agent, then
/// the event's own, which may correct a base one.
fn event_properties(properties: Value) -> Map<String, Value> {
    let mut props = base_properties().clone();
    // PostHog judges bot traffic at query time off this *property*, never the
    // request's User-Agent header, and reads a missing one as automation — so
    // without it every app event is `$virt_is_bot` and bot-filtered insights
    // drop the app silently. Here rather than in `base_properties`, which is
    // also `$set` on the person.
    props.insert(
        "$raw_user_agent".into(),
        format!("{} ({}; {})", crate::about::user_agent(), std::env::consts::OS, std::env::consts::ARCH).into(),
    );
    if let Value::Object(extra) = properties {
        props.extend(extra);
    }
    props
}

/// Which app this is. One project hears from more than one over this core, and
/// their versions alone would have to be told apart by hand. A day's turns are
/// saved with it: the other app may be the one that sends them.
fn app_properties() -> Map<String, Value> {
    let version = crate::about::version();
    let said = [("app", crate::about::app()), ("app_version", version), ("channel", crate::about::channel(version))];
    said.into_iter().map(|(key, word)| (key.into(), word.into())).collect()
}

/// What every event carries, built once.
///
/// Deliberately short. The OS *version* is absent because nothing in the tree
/// knows it — reading it means a new dependency or spawning `sw_vers` on the
/// launch path, and neither is worth a figure nobody has asked a question of
/// yet. `arch` is free from the same module and does answer one, since Apple
/// Silicon is what decides the transcription backend.
fn base_properties() -> &'static Map<String, Value> {
    static BASE: OnceLock<Map<String, Value>> = OnceLock::new();

    BASE.get_or_init(|| {
        let mut props = Map::new();
        props.extend(app_properties());
        props.insert("os".into(), std::env::consts::OS.into());
        props.insert("arch".into(), std::env::consts::ARCH.into());
        // Only reachable by a debug build compiled *with* a key, which is not
        // how anything ships — but that is exactly the build whose events would
        // otherwise be indistinguishable from a release one's.
        props.insert("is_debug".into(), cfg!(debug_assertions).into());
        // The marketing site reports into this same project under a *cookieless
        // per-visit* id where this one is a stable install uuid, so any
        // unfiltered "unique users" figure is the sum of two incompatible
        // populations. `$lib` half-separates them already — posthog-js sets it
        // and this POST sets nothing — but a dashboard built on a property's
        // *absence* breaks the day something else stops setting one. The one
        // thing here that cannot be added retroactively.
        props.insert("source".into(), "app".into());
        props
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> SessionIndexItem {
        use crate::{events::ApprovalPolicy, harness::Harness, models::ModelId};
        SessionIndexItem::new(
            "s", Harness::ClaudeCode, "/p", "/p", None, None, "hi",
            ModelId::new("opus"), None, ApprovalPolicy::Auto, false, None,
        )
    }

    /// One owner per session: a serve call from an app that counts its own
    /// sessions is the only place this process stays quiet.
    #[tokio::test]
    async fn only_a_counting_client_silences_the_server() {
        assert!(!client_counts(), "the composer on this machine, an agent's `dray new`");
        assert!(CLIENT_COUNTS.scope(true, async { client_counts() }).await);
        assert!(!CLIENT_COUNTS.scope(false, async { client_counts() }).await, "a phone");
    }

    /// The server's OS is its own text, so only closed tags leave the machine.
    #[test]
    fn an_added_agents_id_never_leaves() {
        let props = without_acp_ids(json!({ "harness": "acp:my-agent", "via": "app" }));
        assert_eq!(props, json!({ "harness": "acp", "via": "app" }));
    }

    #[test]
    fn location_is_closed_tags() {
        let none = BotRole::default();
        let local = session_properties(&item(), none, "desktop", None);
        assert_eq!(local["location"], json!("local"));
        assert!(local.get("remote_os").is_none());
        assert_eq!(local["harness"], json!("claude_code"));

        let plain = |os| Some(Remote { os, sandbox: None });
        let tag = |os| session_properties(&item(), none, "desktop", plain(os))["remote_os"].clone();
        assert_eq!(tag(Some("linux")), json!("linux"));
        assert_eq!(tag(Some("macos")), json!("macos"));
        assert_eq!(tag(Some("windows")), json!("windows"));
        assert_eq!(tag(Some("my-hostname")), json!("other"));
        assert_eq!(tag(None), json!("unknown"));
        assert_eq!(session_properties(&item(), none, "desktop", plain(None))["location"], json!("remote"));
    }

    /// Every start says the OS it runs on and which sandbox, `none` for a
    /// machine the reader keeps.
    #[test]
    fn a_start_says_its_machine_and_sandbox() {
        let at = |remote| {
            let props = session_properties(&item(), BotRole::default(), "desktop", remote);
            (props["machine_os"].clone(), props["sandbox"].clone())
        };
        let here = os_tag(Some(std::env::consts::OS));
        assert_ne!(here, "unknown");
        assert_eq!(at(None), (json!(here), json!("none")));
        assert_eq!(at(Some(Remote { os: Some("macos"), sandbox: None })), (json!("macos"), json!("none")));
        assert_eq!(at(Some(Remote { os: Some("linux"), sandbox: Some("boat") })), (json!("linux"), json!("boat")));
        // A sandbox too old to say its OS is Linux all the same; a kept machine is not known.
        assert_eq!(at(Some(Remote { os: None, sandbox: Some("cloud") })), (json!("linux"), json!("cloud")));
        assert_eq!(at(Some(Remote { os: None, sandbox: None })), (json!("unknown"), json!("none")));
    }

    /// An onboarding step carries what applies to it and nothing else, a
    /// failure always has a reason, and the webview's JSON reads as typed.
    #[test]
    fn an_onboarding_step_carries_only_its_closed_details() {
        let detail = |json: Value| serde_json::from_value::<OnboardingDetail>(json).unwrap();
        let event = |step, outcome, detail| onboarding_event(step, outcome, detail, None);
        assert_eq!(
            event(OnboardingStep::Welcome, OnboardingOutcome::Shown, OnboardingDetail::default()),
            ("onboarding_step_shown", json!({ "step": "welcome" }))
        );
        assert_eq!(
            event(
                OnboardingStep::Setup,
                OnboardingOutcome::Shown,
                detail(json!({ "agentsInstalled": 2, "agentsSignedIn": 0, "gh": "missing" }))
            ),
            ("onboarding_step_shown", json!({ "step": "setup", "agents_installed": 2, "agents_signed_in": 0, "gh": "missing" }))
        );
        assert_eq!(
            event(
                OnboardingStep::AgentInstall,
                OnboardingOutcome::Failed,
                detail(json!({ "harness": "opencode", "reason": "timed_out" }))
            ),
            ("onboarding_step_failed", json!({ "step": "agent_install", "harness": "opencode", "reason": "timed_out" }))
        );
        assert_eq!(
            event(OnboardingStep::GithubSignIn, OnboardingOutcome::Failed, OnboardingDetail::default()),
            ("onboarding_step_failed", json!({ "step": "github_sign_in", "reason": "error" }))
        );
        // A reason on a step that did not fail says nothing, so it is dropped.
        assert_eq!(
            event(OnboardingStep::GithubInstall, OnboardingOutcome::Done, detail(json!({ "reason": "cancelled" }))),
            ("onboarding_step_done", json!({ "step": "github_install" }))
        );
        assert!(serde_json::from_value::<OnboardingDetail>(json!({ "reason": "a sentence" })).is_err());
        // An older webview's error text is read past, never sent.
        assert_eq!(
            event(
                OnboardingStep::AgentInstall,
                OnboardingOutcome::Failed,
                detail(json!({ "harness": "codex", "reason": "stalled", "error": "/home/asha/.codex stalled" }))
            ),
            ("onboarding_step_failed", json!({ "step": "agent_install", "harness": "codex", "reason": "stalled" }))
        );
        // What the server knows of a failed install rides beside the reason,
        // and only on a failure.
        let known = Some((InstallStep::DownloadInstaller, ErrorKind::DiskFull));
        assert_eq!(
            onboarding_event(OnboardingStep::GithubInstall, OnboardingOutcome::Failed, OnboardingDetail::default(), known),
            (
                "onboarding_step_failed",
                json!({ "step": "github_install", "reason": "error", "failed_step": "download_installer", "error_kind": "disk_full" })
            )
        );
        assert_eq!(
            onboarding_event(OnboardingStep::GithubInstall, OnboardingOutcome::Shown, OnboardingDetail::default(), known),
            ("onboarding_step_shown", json!({ "step": "github_install" }))
        );
    }

    /// A sandbox connection reports its provider and, on failure, a closed
    /// kind: never a key, an account or the provider's words.
    #[test]
    fn a_sandbox_connection_carries_its_provider_and_a_closed_failure() {
        assert_eq!(sandbox_event(SandboxStep::Connected, "boat"), ("sandbox_connected", json!({ "provider": "boat" })));
        assert_eq!(
            sandbox_event(SandboxStep::Disconnected, "boat"),
            ("sandbox_disconnected", json!({ "provider": "boat" }))
        );
        assert_eq!(
            sandbox_event(SandboxStep::Failed(ConnectFailure::NoAccess), "boat"),
            ("sandbox_connect_failed", json!({ "provider": "boat", "error": "no_access" }))
        );
    }

    /// A bot's chat, a routine's run and a bot's task each read apart, and an
    /// ordinary session reads as none of them.
    #[test]
    fn a_session_says_what_it_is_to_bots() {
        let flags = |props: Value| (props["bot"].clone(), props["by_bot"].clone(), props["routine"].clone());
        let (no, yes) = (json!(false), json!(true));

        let plain = session_properties(&item(), BotRole::default(), "desktop", None);
        assert_eq!(flags(plain), (no.clone(), no.clone(), no.clone()));

        let chat = session_properties(&item(), BotRole { bot: true, by_bot: false }, "desktop", None);
        assert_eq!(flags(chat), (yes.clone(), no.clone(), no.clone()));

        let mut run = item();
        run.routine_run = Some("r1".into());
        let run = session_properties(&run, BotRole { bot: true, by_bot: false }, "desktop", None);
        assert_eq!(flags(run), (yes.clone(), no.clone(), yes.clone()));

        let task = session_properties(&item(), BotRole { bot: false, by_bot: true }, "desktop", None);
        assert_eq!(flags(task), (no.clone(), yes.clone(), no.clone()));

        let linux = Remote { os: Some("linux"), sandbox: None };
        let remote = session_properties(&item(), BotRole { bot: true, by_bot: false }, "desktop", Some(linux));
        assert_eq!(remote["location"], json!("remote"));
        assert_eq!(flags(remote), (yes, no.clone(), no));
    }

    /// A sign-in reports the way in and, on failure, a closed kind: nothing a
    /// site's answer or an account could put there.
    #[test]
    fn a_sign_in_carries_its_method_and_a_closed_failure() {
        assert_eq!(
            sign_in_event(SignInStep::Started, SignInMethod::Github),
            ("sign_in_started", json!({ "method": "github" }))
        );
        assert_eq!(
            sign_in_event(SignInStep::Completed, SignInMethod::Email),
            ("sign_in_completed", json!({ "method": "email" }))
        );
        assert_eq!(
            sign_in_event(SignInStep::Failed(SignInFailure::TimedOut), SignInMethod::Google),
            ("sign_in_failed", json!({ "method": "google", "error": "timed_out" }))
        );
    }

    /// The webview names a reason in the gate's own words, and nothing else
    /// parses.
    #[test]
    fn the_gate_reason_is_a_closed_word() {
        let reason: GateReason = serde_json::from_value(json!("first_launch")).unwrap();
        assert_eq!(reason, GateReason::FirstLaunch);
        assert_eq!(json!(GateReason::SignedOut), json!("signed_out"));
        assert!(serde_json::from_value::<GateReason>(json!("someone@example.com")).is_err());
    }

    /// Only a launch and a day of use say whether the machine is signed in.
    #[tokio::test]
    async fn only_launch_and_activity_carry_signed_in() {
        assert!(with_sign_in("app_started", json!({})).await.get("signed_in").is_some());
        assert!(with_sign_in("active_day", json!({})).await.get("signed_in").is_some());
        assert!(with_sign_in("feature_used", json!({ "feature": "fork" })).await.get("signed_in").is_none());
    }

    #[test]
    fn a_day_of_use_says_whether_the_feed_is_on_where_an_app_said() {
        let day = |feed| with_feed(json!({ "via": "desktop" }), feed);
        assert_eq!(day(Some(true)), json!({ "via": "desktop", "feed": "on" }));
        assert_eq!(day(Some(false)), json!({ "via": "desktop", "feed": "off" }));
        assert_eq!(day(None), json!({ "via": "desktop" }));
    }

    /// A failed turn reads as one closed word, the reader's own Stop and a
    /// turn that went well as none.
    #[test]
    fn a_failed_turn_reads_as_a_closed_reason() {
        use TurnFailure::*;
        let failed = |stop: Option<&str>, text: Option<&str>| turn_failure(true, stop, false, text);

        assert_eq!(turn_failure(false, Some("end_turn"), false, None), None);
        assert_eq!(failed(Some("aborted_streaming"), None), None, "the reader's Stop");
        assert_eq!(failed(Some("aborted"), Some("This operation was aborted")), None);
        assert_eq!(turn_failure(true, Some("stop_sequence"), true, Some("anything")), Some(Auth));

        // Dray's own close of a dead Claude Code child, and the ACP agents' one.
        assert_eq!(failed(Some("process_exited"), Some("Claude Code stopped before the turn finished")), Some(ProcessExited));
        assert_eq!(failed(None, Some("fx exited before finishing this turn.")), Some(ProcessExited));

        // Codex names its failure on the wire.
        assert_eq!(failed(Some("usageLimitExceeded"), Some("You've hit your usage limit")), Some(RateLimit));
        assert_eq!(failed(Some("contextWindowExceeded"), None), Some(ContextLimit));
        assert_eq!(failed(Some("ContextWindowExceeded"), Some("no phrase here")), Some(ContextLimit));
        assert_eq!(failed(Some("HttpConnectionFailed"), None), Some(Network));
        assert_eq!(failed(Some("responseStreamDisconnected"), None), Some(Network));
        assert_eq!(failed(Some("max_tokens"), None), Some(MaxTokens));
        assert_eq!(failed(Some("refusal"), None), Some(Refusal));

        // pi and the ACP agents say it in prose.
        assert_eq!(failed(Some("error"), Some("429 status code (no body)")), Some(RateLimit));
        assert_eq!(failed(Some("error"), Some("Request failed with status 503")), Some(ServerError));
        assert_eq!(failed(Some("error"), Some("Something odd at /home/asha/x")), Some(Other));
        assert_eq!(failed(None, None), Some(Other));
    }

    /// A status is read only where the sentence states one, never off any
    /// three digits: a port, a token count or a version is no status.
    #[test]
    fn a_status_is_read_only_where_one_is_stated() {
        assert_eq!(http_status("api error: 529 overloaded"), Some(529));
        assert_eq!(http_status("api error: request rejected (429) · slow down"), Some(429));
        assert_eq!(http_status("got status code 401"), Some(401));
        assert_eq!(http_status("gateway (127.0.0.1:18089)"), None);
        assert_eq!(http_status("~250000 tokens (limit 200000)"), None);
        assert_eq!(http_status("status 4001"), None);
        assert_eq!(http_status("(404)"), Some(404));
        assert_eq!(http_status("(200)"), None);
        assert_eq!(http_status("401 incorrect api key provided"), Some(401));
        assert_eq!(http_status("2026 was a year"), None);
    }

    /// A failed spawn is read by the error's type, never its words.
    #[test]
    fn a_failed_start_reads_its_kind_off_the_error_chain() {
        let io = |kind| anyhow::Error::from(std::io::Error::from(kind)).context("could not spawn /home/asha/bin/claude");
        assert_eq!(start_failure(&io(std::io::ErrorKind::NotFound)), StartFailure::NotFound);
        assert_eq!(start_failure(&io(std::io::ErrorKind::PermissionDenied)), StartFailure::PermissionDenied);
        assert_eq!(start_failure(&anyhow::anyhow!("handshake failed")), StartFailure::Other);
        #[cfg(unix)]
        assert_eq!(start_failure(&std::io::Error::from_raw_os_error(8).into()), StartFailure::WrongBuild);
        #[cfg(unix)]
        assert_eq!(start_failure(&std::io::Error::from_raw_os_error(24).into()), StartFailure::TooManyFiles);

        // As grok answers a session opened signed out, and one it no longer has.
        let refused = |code, message: &str, data| {
            let error = crate::harness::codex::rpc::RpcError { code, message: message.into(), data };
            anyhow::Error::from(crate::harness::rpc::Refused::new("session/new", error))
        };
        assert_eq!(start_failure(&refused(-32000, "Authentication required", None)), StartFailure::SignedOut);
        assert_eq!(start_failure(&refused(-32603, "Path not found.", Some(json!({ "code": "FS_NOT_FOUND" })))), StartFailure::SessionMissing);
        assert_eq!(start_failure(&refused(-32603, "Internal error", None)), StartFailure::Refused);
        let added = anyhow::Error::from(crate::harness::acp_agent::driver::SignedOut("Kimi"));
        assert_eq!(added.to_string(), "Kimi isn't signed in. Sign in, then send again.");
        assert_eq!(start_failure(&added), StartFailure::SignedOut);
    }

    /// An agent error carries a harness and a reason, and a harness this
    /// build cannot name goes as `other`, never as its own text.
    #[test]
    fn an_agent_error_carries_closed_words_alone() {
        assert_eq!(
            error_properties("turn_failed", agent_error_properties(Harness::ClaudeCode, json!(TurnFailure::ProcessExited))),
            json!({ "kind": "turn_failed", "harness": "claude_code", "reason": "process_exited" })
        );
        assert_eq!(
            agent_error_properties(Harness::Other("my-agent"), json!(StartFailure::NotInstalled)),
            json!({ "harness": "other", "reason": "not_installed" })
        );
    }

    /// A failure while reporting is off must not use up the run's one report
    /// of it, or turning the switch back on would never hear of it.
    #[tokio::test]
    async fn an_opted_out_failure_leaves_its_report_owed() {
        let once = "turn_failed/\"opt_out_test\"/\"server_error\"".to_string();
        std::env::set_var("DRAY_NO_ANALYTICS", "1");
        send("error", Throttle::OncePerRun(once.clone()), json!({})).await;
        std::env::remove_var("DRAY_NO_ANALYTICS");
        assert!(first_report(once), "the slot was still free after the opted-out send");
    }

    /// Once per run per key, so a session failing every turn alike is one
    /// report.
    #[test]
    fn an_agent_error_reports_once_a_run() {
        assert!(first_report("turn_failed/\"test\"/\"auth\"".into()));
        assert!(!first_report("turn_failed/\"test\"/\"auth\"".into()));
        assert!(first_report("turn_failed/\"test\"/\"network\"".into()));
    }

    /// The kind is what the breakdown is read by, so a call site's own
    /// properties must not be able to rename it.
    #[test]
    fn a_call_site_cannot_rename_the_kind() {
        let props = error_properties("parse_failure", json!({ "kind": "map", "stage": "map" }));

        assert_eq!(props["kind"], json!("parse_failure"));
        assert_eq!(props["stage"], json!("map"));
    }

    /// What the webview `$set`s as person properties, and the whole reason
    /// [`SurveyIdentity`] carries them: a survey targets *persons*, so these
    /// are the only fields a survey can be aimed with. `source` most of all —
    /// it is what tells an app person from a marketing-site one, and the site
    /// reports into the same project. Dropping one of these from
    /// [`base_properties`] costs a targeting option in PostHog's UI and says
    /// nothing at all here, which is what this pins.
    #[test]
    fn the_person_properties_carry_what_a_survey_is_targeted_by() {
        let props = base_properties();

        assert_eq!(props["source"], json!("app"));
        assert_eq!(props["app"], json!("tauri"));
        assert_eq!(props["app_version"], json!(crate::about::version()));
        assert_eq!(props["channel"], json!(crate::about::channel(crate::about::version())));
        assert!(props.contains_key("os"));
        assert!(props.contains_key("arch"));
    }

    /// What a panic report may carry. A dependency's path names the machine it
    /// was built on, and a local build's names this checkout — both are cut
    /// back to something that identifies the *code*, which is the whole of what
    /// the report is for.
    #[test]
    fn a_panic_location_names_code_and_not_a_machine() {
        assert_eq!(
            trim_source_path(
                "/Users/runner/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tokio-1.47.1/src/task.rs"
            ),
            "index.crates.io-1949cf8c6b5b557f/tokio-1.47.1/src/task.rs"
        );
        assert_eq!(trim_source_path("src/session.rs"), "src/session.rs");
        assert_eq!(
            trim_source_path("/Users/yogesh/Documents/ade/apps/desktop/src-tauri/src/lib.rs"),
            "lib.rs"
        );
    }

    /// The throttle itself: a day is claimed once, keys do not throttle each
    /// other, and the next day is a fresh claim. Distinct keys per test, since
    /// the state behind this is process-wide by design.
    #[test]
    fn a_key_reports_once_a_day() {
        assert!(claim_day("first".into(), "2026-09-13".into()));
        assert!(!claim_day("first".into(), "2026-09-13".into()));
        assert!(claim_day("second".into(), "2026-09-13".into()));
        assert!(claim_day("first".into(), "2026-09-14".into()));
    }

    /// The release workflow passes the host through from a repository variable,
    /// which expands to `""` rather than nothing when undefined — so the empty
    /// string has to read as unset. Taken literally it would post every event
    /// to `/i/v0/e/` with no host, and the failure is one line in a log nobody
    /// reads.
    #[test]
    fn an_empty_host_override_falls_back() {
        assert_eq!(host_of(Some("")), DEFAULT_HOST);
        assert_eq!(host_of(Some("https://eu.i.posthog.com")), "https://eu.i.posthog.com");
    }

    /// A held error comes back as this install's with only known tags, and
    /// says which machine it came from; one with no kind is no error.
    #[test]
    fn a_held_error_keeps_known_tags_alone() {
        let remote = Remote { os: Some("linux"), sandbox: Some("boat") };
        let held = json!({
            "kind": "turn_failed", "harness": "claude_code", "reason": "auth", "server_version": "0.33.2",
            "path": "/home/me/secret", "location": "x".repeat(200), "nested": { "a": 1 },
        });
        assert_eq!(
            remote_error_properties(held, remote),
            Some(json!({
                "kind": "turn_failed", "harness": "claude_code", "reason": "auth", "server_version": "0.33.2",
                "remote": true, "remote_os": "linux", "sandbox": "boat",
            }))
        );
        assert_eq!(remote_error_properties(json!({ "reason": "auth" }), remote), None);
        assert_eq!(remote_error_properties(json!("text"), remote), None);
    }

    /// Only a counting app takes what a keyless server held, and takes it once.
    #[tokio::test]
    async fn held_errors_go_to_a_counting_client_once() {
        hold(json!({ "kind": "panic", "location": "src/a.rs:1" }));
        assert!(take_held().is_empty(), "no serve call");
        assert!(CLIENT_COUNTS.scope(false, async { take_held() }).await.is_empty(), "a phone");
        let taken = CLIENT_COUNTS.scope(true, async { take_held() }).await;
        assert!(taken.iter().any(|e| e["location"] == "src/a.rs:1" && e["server_version"].is_string()));
        assert!(CLIENT_COUNTS.scope(true, async { take_held() }).await.is_empty());
    }

    /// A CLI line passes only as closed words; text a user or a bug put in
    /// the file never does.
    #[test]
    fn a_cli_failure_is_words_alone() {
        assert_eq!(
            cli_failure(r#"{"kind":"cli_failed","command":"session new","reason":"unreachable","cli_version":"0.33.2"}"#),
            Some(("cli_failed", json!({ "command": "session new", "reason": "unreachable", "cli_version": "0.33.2" })))
        );
        assert_eq!(
            cli_failure(r#"{"kind":"cli_install","command":"server install","tool":"gh","reason":"needs_admin","extra":"x"}"#),
            Some(("cli_install", json!({ "command": "server install", "tool": "gh", "reason": "needs_admin" })))
        );
        // A path or a sentence for a reason is dropped, and the line with it.
        assert_eq!(cli_failure(r#"{"kind":"cli_failed","command":"ls","reason":"/home/me/x"}"#), None);
        assert_eq!(cli_failure(r#"{"kind":"cli_failed","command":"ls","reason":"Dray isn't running"}"#), None);
        assert_eq!(cli_failure(r#"{"kind":"panic","command":"ls","reason":"other"}"#), None);
        assert_eq!(cli_failure("not json"), None);
    }

    /// The file is taken whole, so a line is reported once.
    #[tokio::test]
    async fn cli_failures_are_taken_once() {
        let home = std::env::temp_dir().join(format!("dray-cli-failures-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&home).await.unwrap();
        let line = r#"{"kind":"cli_failed","command":"ls","reason":"refused"}"#;
        tokio::fs::write(home.join(CLI_FAILURES), format!("{line}\n{line}\ngarbage\n")).await.unwrap();
        assert_eq!(take_cli_failures(&home).await.len(), 2);
        assert!(take_cli_failures(&home).await.is_empty());
        assert!(!home.join("cli-failures.taking").exists());
        let _ = tokio::fs::remove_dir_all(&home).await;
    }

    /// A sandbox failure carries its four tags and the error kind.
    #[test]
    fn a_sandbox_failure_is_closed_tags() {
        let props = error_properties(
            "sandbox_failed",
            json!({ "provider": "boat", "job": SandboxJob::Build, "phase": SandboxPhase::AppBuild, "reason": SandboxFailure::OutOfMemory }),
        );
        assert_eq!(
            props,
            json!({ "kind": "sandbox_failed", "provider": "boat", "job": "build", "phase": "app_build", "reason": "out_of_memory" })
        );
    }
    /// A start says who asked: a routine whatever ran it, then the client
    /// somebody pressed send in, then a bot, and `dray session new` last.
    #[test]
    fn a_start_names_who_asked() {
        let (plain, task) = (BotRole::default(), BotRole { bot: false, by_bot: true });
        assert_eq!(started_via(&item(), plain, Some(Client::Ios)), "ios");
        assert_eq!(started_via(&item(), task, Some(Client::Desktop)), "desktop", "the reader's PR task for a bot");
        assert_eq!(started_via(&item(), task, None), "bot");
        assert_eq!(started_via(&item(), plain, None), "cli");
        let mut run = item();
        run.routine_run = Some("r1".into());
        assert_eq!(started_via(&run, BotRole { bot: true, by_bot: false }, Some(Client::Android)), "routine");
        let props = session_properties(&item(), plain, "android", None);
        assert_eq!(props["via"], json!("android"));
        assert_eq!(event_properties(props)["source"], json!("app"), "the app/site split stays");
    }

    /// A hello's kind is one of four words; anything else is no kind, and an
    /// app that counts from before it named one is the desktop.
    #[test]
    fn a_client_is_its_kind_alone() {
        assert_eq!(Client::of_hello(Some("ios"), false), Some(Client::Ios));
        assert_eq!(Client::of_hello(Some("android"), false), Some(Client::Android));
        assert_eq!(Client::of_hello(Some("web"), false), Some(Client::Web));
        assert_eq!(Client::of_hello(Some("island"), false), Some(Client::Desktop));
        assert_eq!(Client::of_hello(None, true), Some(Client::Desktop));
        assert_eq!(Client::of_hello(None, false), None);
        assert_eq!(Client::of_hello(Some("Yogesh's iPhone"), false), None);
        assert_eq!(Client::of_device(crate::session::Device::Ipad), Some(Client::Ios));
        assert_eq!(Client::of_device(crate::session::Device::Other), None);
    }

    /// Only the usage a server owns is counted, and only its closed keys.
    #[test]
    fn a_server_counts_its_own_usage_alone() {
        assert!(usage_of("session_started", &json!({})).is_some());
        assert!(usage_of("turns_daily", &json!({ "harness": "codex" })).is_some());
        assert!(usage_of("turn_completed", &json!({})).is_none(), "never one event a turn");
        assert!(usage_of("client_active_day", &json!({ "client": "ios" })).is_some());
        assert!(usage_of("feature_used", &json!({ "feature": "bot_message" })).is_some());
        assert!(usage_of("feature_used", &json!({ "feature": "pr_merged" })).is_none());
        assert!(usage_of("app_started", &json!({})).is_none());
        assert!(usage_of("error", &json!({ "kind": "panic" })).is_none());
    }

    /// Counts merge by event, tags and day, go to a counting client once, and
    /// come back as that many events at the time they happened, marked remote.
    #[tokio::test]
    async fn counted_usage_goes_to_a_counting_client_once() {
        let keys = usage_of("turns_daily", &json!({})).unwrap().1;
        for _ in 0..3 {
            // A harness no real turn has, since other tests finish turns meanwhile.
            count("turns_daily", keys, json!({ "harness": "count_test", "via": "ios", "client": "ios", "cwd": "/home/me/secret" }));
        }
        let keys = usage_of("session_started", &json!({})).unwrap().1;
        count("session_started", keys, json!({ "harness": "count_test", "via": "ios", "location": "local", "machine_os": "linux" }));
        assert!(take_usage().is_empty(), "no serve call");
        assert!(CLIENT_COUNTS.scope(false, async { take_usage() }).await.is_empty(), "a phone");
        let taken = CLIENT_COUNTS.scope(true, async { take_usage() }).await;
        assert!(CLIENT_COUNTS.scope(true, async { take_usage() }).await.is_empty(), "taken once");

        let ours = |event: &str| taken.iter().find(|c| c.event == event && c.props["harness"] == "count_test").unwrap();
        let turns = ours("turns_daily");
        assert_eq!(turns.count, 3);
        assert!(!turns.props.contains_key("cwd"));

        // Turns fold into the app's own day as one count, never an event each.
        let linux = Remote { os: Some("linux"), sandbox: Some("boat") };
        let (props, n, at) = remote_turns(serde_json::to_value(turns).unwrap(), linux).unwrap();
        assert_eq!(n, 3);
        assert_eq!(
            props,
            json!({ "harness": "count_test", "via": "ios", "client": "ios", "location": "remote", "remote": true, "remote_os": "linux", "sandbox": "boat" }),
            "no version, which would split a day across an update"
        );
        assert!(chrono::DateTime::parse_from_rfc3339(&at).is_ok());

        let start = ours("session_started");
        let (_, props, _) = &remote_usage_events(serde_json::to_value(start).unwrap(), linux).unwrap()[0];
        assert_eq!((props["location"].clone(), props["via"].clone()), (json!("remote"), json!("ios")));
    }

    /// The app takes nothing from a server but its counted events, closed
    /// keys and a bounded count.
    #[test]
    fn a_count_from_a_server_is_held_to_its_keys() {
        let remote = Remote { os: Some("linux"), sandbox: None };
        let read = |v: Value| remote_usage_events(v, remote);
        let at = "2026-12-16T10:00:00+00:00";
        assert!(read(json!({ "event": "app_started", "props": {}, "count": 1, "at": at })).is_none());
        assert!(read(json!({ "event": "feature_used", "props": { "feature": "fork" }, "count": 1, "at": at })).is_none());
        let flood = read(json!({ "event": "session_started", "props": { "harness": "x", "prompt": "hi", "big": [1] }, "count": 99999, "at": at }));
        let flood = flood.unwrap();
        assert_eq!(flood.len() as u64, COUNT_MAX);
        assert!(flood[0].1.get("prompt").is_none() && flood[0].1.get("big").is_none());
        let long = "x".repeat(500);
        let (_, props, at) = read(json!({ "event": "session_started", "props": { "harness": long }, "count": 1, "at": "soon" })).unwrap().remove(0);
        assert!(props.get("harness").is_none() && at.is_none());
        assert!(remote_turns(json!({ "event": "turns_daily", "props": {}, "count": 1, "at": "soon" }), remote).is_none());
    }

    /// A day's turns add up under one key and go out once the day is over,
    /// as one event carrying the count, on that day.
    #[test]
    fn turns_go_out_as_one_count_a_day() {
        let tags = |via: &str| json!({ "harness": "claude_code", "via": via, "client": "none", "location": "local" });
        let map = |v: Value| v.as_object().unwrap().clone();
        let mut days = Vec::new();
        merge_daily(&mut days, map(tags("cli")), 1, "2026-12-15T09:00:00+00:00".into());
        merge_daily(&mut days, map(tags("cli")), 1, "2026-12-15T21:30:00+00:00".into());
        merge_daily(&mut days, map(tags("bot")), 1, "2026-12-15T10:00:00+00:00".into());
        merge_daily(&mut days, map(tags("cli")), 1, "2026-12-16T08:00:00+00:00".into());
        assert_eq!(days.len(), 3);

        let (past, kept) = due(days, "2026-12-16");
        assert_eq!(kept.len(), 1, "today's stays");
        let (event, props, at) = daily_event(past.into_iter().find(|c| c.props["via"] == "cli").unwrap());
        assert_eq!(event, "turns_daily");
        assert_eq!(props["count"], json!(2));
        assert_eq!(at.as_deref(), Some("2026-12-15T21:30:00+00:00"), "the day's last turn");
    }

    /// The Feed's day is one event of numbers, with a zero for each thing not
    /// done, and an update half-way through splits nothing.
    #[test]
    fn the_feeds_day_is_one_event_of_numbers() {
        let mut days = Vec::new();
        merge_feed(&mut days, None, "2026-12-15T09:00:00+00:00".into());
        let (event, idle, _) = daily_event(days[0].clone());
        assert_eq!(event, "feed_daily");
        for what in FeedCount::ALL {
            assert_eq!(idle[what.word()], json!(0), "{what:?}");
        }
        assert!(idle.get("count").is_none());
        let keys = idle.as_object().unwrap().len();
        assert_eq!(keys, FeedCount::ALL.len() + app_properties().len(), "numbers and the app's own, nothing else");

        days[0].props.insert("app_version".into(), "0.0.1".into());
        merge_feed(&mut days, Some(FeedCount::Liked), "2026-12-15T10:00:00+00:00".into());
        merge_feed(&mut days, Some(FeedCount::Liked), "2026-12-15T11:00:00+00:00".into());
        merge_feed(&mut days, Some(FeedCount::Opened), "2026-12-16T08:00:00+00:00".into());
        assert_eq!(days.len(), 2);
        let (past, kept) = due(days, "2026-12-16");
        assert_eq!((past.len(), kept.len()), (1, 1));
        let (_, props, at) = daily_event(past.into_iter().next().unwrap());
        assert_eq!((&props["liked"], &props["opened"]), (&json!(2), &json!(0)));
        assert_eq!(props["app_version"], json!(crate::about::version()));
        assert_eq!(at.as_deref(), Some("2026-12-15T11:00:00+00:00"));
    }

    #[test]
    fn the_feeds_switch_says_how_long_it_was_on_in_steps() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let (event, on) = feed_turned_event(None);
        assert_eq!((event, on), ("feature_used", json!({ "feature": "feed_on" })));
        for (ms, word) in [
            (-1, "under_1d"),
            (DAY - 1, "under_1d"),
            (DAY, "1d_3d"),
            (3 * DAY, "3d_7d"),
            (7 * DAY, "7d_30d"),
            (30 * DAY, "over_30d"),
        ] {
            let (_, off) = feed_turned_event(Some(FeedKept::of(ms)));
            assert_eq!(off, json!({ "feature": "feed_off", "on_for": word }), "{ms}");
        }
    }
}
