//! Who may use the app, and what the gate says to those who may not
//! (`components/AccountGate.tsx`).
//!
//! It stands in place of the app while this machine's server says no one is
//! signed in and the reader has not skipped. A skipped reader meets it again
//! over the app: from Settings' Sign in, or once their use makes sign-in
//! required, and then without Skip.

use std::time::Duration;

use rune::Tx;
use serde_json::{Value, json};
use ui_base::dray_core::analytics::GateReason;
use ui_base::sign_in::{ONBOARDED, SIGNED_IN};
use ui_base::store::time::now_millis;
use ui_base::{App, Cover, Nav, Report, error_text};

use crate::nudge::{self, SKIPPED};

/// The way in this app last signed in with, for the gate's "Last used" tag.
const LAST_METHOD: &str = "dray.lastSignInMethod";
/// The server's own recheck interval with drayhq.com.
const RECHECK: Duration = Duration::from_secs(60);
/// How long the window must have been away for its return to be a calm moment:
/// the reader is coming back, not mid-sentence.
const AWAY_MS: i64 = 10 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    GitHub,
    Google,
    Email,
}

impl Method {
    /// What the server and the stored preference call it.
    pub fn id(self) -> &'static str {
        match self {
            Method::GitHub => "github",
            Method::Google => "google",
            Method::Email => "email",
        }
    }

    fn from_id(id: &str) -> Option<Method> {
        [Method::GitHub, Method::Google, Method::Email]
            .into_iter()
            .find(|m| m.id() == id)
    }
}

/// Why the gate is up, for its analytics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    FirstLaunch,
    Settings,
    Required,
    SignedOut,
}

impl Reason {
    fn said(self) -> GateReason {
        match self {
            Reason::FirstLaunch => GateReason::FirstLaunch,
            Reason::Settings => GateReason::Settings,
            Reason::Required => GateReason::Required,
            Reason::SignedOut => GateReason::SignedOut,
        }
    }
}

/// `DrayAccountState`, as far as the gate reads it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Account {
    user: bool,
    signing_in: Option<Method>,
    finishing: bool,
    error: Option<String>,
    email_off: bool,
}

impl Account {
    fn read(state: &Value) -> Account {
        Account {
            user: state["user"].is_object(),
            signing_in: state["signingIn"].as_str().and_then(Method::from_id),
            finishing: state["finishing"].as_bool().unwrap_or(false),
            error: state["error"].as_str().filter(|e| !e.is_empty()).map(str::to_string),
            email_off: state["emailOff"].as_bool().unwrap_or(false),
        }
    }
}

/// What the gate is showing.
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    Choose(Choose),
    /// A browser sign-in in flight, `finishing` once the browser is back and it
    /// can no longer be cancelled.
    Waiting {
        method: Method,
        finishing: bool,
    },
}

/// The ways in, and how the reader came to need one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choose {
    /// A saved sign-in the site turned away.
    pub revoked: bool,
    pub error: Option<String>,
    pub offline: bool,
    /// The site says email sign-in isn't open yet.
    pub email_off: bool,
    pub last_used: Option<Method>,
    /// Sign-in is required now (#1590): its own words, and no Skip.
    pub required: bool,
    /// False once sign-in is required, unless a failure opens the way.
    pub can_skip: bool,
}

/// The gate's state. A build with no gate never makes one.
#[derive(Debug, Default)]
pub struct Gate {
    account: Option<Account>,
    failed: Option<String>,
    skipped: bool,
    /// Signed in when the app last ran.
    remembered: bool,
    /// Signed in at some point, this run or a past one.
    ever_signed_in: bool,
    /// The reader chose Sign out, so the gate it leads to doesn't say they were signed out.
    signed_out_by_reader: bool,
    was_signed_in: bool,
    url: Option<String>,
    last_used: Option<Method>,
    /// The way in a browser sign-in took, recorded once it lands.
    picked: Option<Method>,
    /// Required at launch: the gate stands in front of the app as on a first launch, without Skip.
    shut: bool,
    /// Required now, which may have come due while the app ran.
    required: bool,
    /// Let past a required gate by a sign-in the network wouldn't let finish: this run only.
    bypassed: bool,
    /// Drawn over the app, and why.
    over: Option<Reason>,
    /// Whether the window leaving and coming back means anything.
    watching: bool,
    left_at: Option<i64>,
    /// The gate last read for: which ways in are open is read afresh as it comes up.
    read_for: Option<Reason>,
    /// The reason last reported as seen.
    counted: Option<Reason>,
}

impl Gate {
    fn signed_in(&self) -> bool {
        self.account.as_ref().is_some_and(|a| a.user)
    }

    /// Whether the app may be drawn. Until the server answers, a machine signed
    /// in last time draws it, which is nearly always right.
    fn open(&self) -> bool {
        self.signed_in()
            || (self.skipped && (!self.shut || self.bypassed))
            || (self.account.is_none() && self.failed.is_none() && self.remembered)
    }

    /// What the gate leaves of the app right now.
    pub fn cover(&self) -> Option<Cover> {
        if !self.open() {
            Some(Cover::Instead)
        } else {
            (self.over.is_some() && !self.signed_in()).then_some(Cover::Over)
        }
    }

    /// What it says, or `None` before the server has answered: an empty black page.
    pub fn view(&self) -> Option<View> {
        let account = self.account.as_ref();
        if let Some(method) = account.and_then(|a| a.signing_in) {
            let finishing = account.is_some_and(|a| a.finishing);
            return Some(View::Waiting { method, finishing });
        }
        if account.is_none() && self.failed.is_none() {
            return None;
        }
        let error = account.and_then(|a| a.error.as_deref());
        let offline = error == Some("offline");
        Some(View::Choose(Choose {
            revoked: self.ever_signed_in && !self.signed_out_by_reader,
            offline,
            error: match error {
                Some("offline") => None,
                Some("cancelled") => Some("Sign-in was cancelled".into()),
                Some("timed_out") => Some("Sign-in timed out".into()),
                Some(error) => Some(error.into()),
                None => self.failed.clone(),
            },
            email_off: account.is_some_and(|a| a.email_off),
            last_used: self.last_used,
            required: self.required,
            // Never locked out by the network: a failure trying again can't fix
            // opens the way past a required gate.
            can_skip: !self.required || nudge::blocks_sign_in(error) || self.failed.is_some(),
        }))
    }

    /// Why the gate on screen is up. `None` while it is down, or still empty.
    fn showing(&self) -> Option<Reason> {
        self.view()?;
        match self.cover()? {
            Cover::Over | Cover::Veil => self.over,
            Cover::Instead if self.shut => Some(Reason::Required),
            Cover::Instead if self.ever_signed_in => Some(Reason::SignedOut),
            Cover::Instead => Some(Reason::FirstLaunch),
        }
    }
}

/// Puts the gate in force, whatever kind of build this is, and asks who is signed in.
pub fn launch(app: &mut App) {
    stand(app);
    load(app);
    // The server checks with the site only when asked, so ask on its own cadence:
    // a sign-in revoked on drayhq.com brings the gate back within a minute or two.
    if let Some(handle) = app.handle() {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(RECHECK);
                handle.update(|app, _| load(app));
            }
        });
    }
}

/// The gate as it is before the server has answered: the app for a reader signed
/// in last time, an empty page for anyone else.
pub fn stand(app: &mut App) {
    let shut = nudge::required(&mut app.prefs);
    let remembered = nudge::is_set(&app.prefs, SIGNED_IN);
    let gate = Gate {
        skipped: nudge::is_set(&app.prefs, SKIPPED),
        remembered,
        ever_signed_in: remembered,
        last_used: app.prefs.str(LAST_METHOD).and_then(Method::from_id),
        shut,
        required: shut,
        ..Gate::default()
    };
    *app.part_mut::<Gate>() = gate;
}

/// Reads who is signed in. The server asks the site which ways in are open only for a
/// gate on screen: a reader who skipped may read this for months.
pub fn load(app: &mut App) {
    let shown = app.part::<Gate>().is_some_and(|gate| gate.showing().is_some());
    app.call("account_state", json!({ "gate": shown }), |app, reply, tx| {
        match reply {
            Ok(state) => land(app, Account::read(&state), tx),
            Err(e) => app.part_mut::<Gate>().failed = Some(error_text(&e)),
        }
        settle(app);
    });
}

fn land(app: &mut App, account: Account, tx: &mut Tx) {
    let gate = app.part_mut::<Gate>();
    gate.failed = None;
    if account.signing_in.is_some() {
        gate.picked = account.signing_in;
    } else if account.error.is_some() {
        gate.picked = None;
    }
    let user = account.user;
    gate.account = Some(account);
    if !user {
        gate.was_signed_in = false;
        if gate.signed_out_by_reader && app.prefs.get(SIGNED_IN).is_some() {
            app.prefs.set(SIGNED_IN, Value::Null);
        }
        return;
    }
    let used = gate.picked.take();
    gate.last_used = used.or(gate.last_used);
    gate.ever_signed_in = true;
    gate.signed_out_by_reader = false;
    gate.skipped = false;
    // Coming back from the browser: the window was behind it.
    if !std::mem::replace(&mut gate.was_signed_in, true) {
        gate.over = None;
        if let Some(window) = tx.window_key().map(str::to_string) {
            tx.focus_window(window);
        }
    }
    if let Some(used) = used {
        app.prefs.set(LAST_METHOD, used.id());
    }
    for key in [SIGNED_IN, ONBOARDED] {
        if !nudge::is_set(&app.prefs, key) {
            app.prefs.set(key, "1");
        }
    }
    if app.prefs.get(SKIPPED).is_some() {
        app.prefs.set(SKIPPED, Value::Null);
    }
}

/// What follows from any change: which returns to the window are watched for, and
/// a gate newly seen reported. Onboarding draws over the gate on a first launch,
/// and the empty page waiting on the server is not it yet.
pub fn settle(app: &mut App) {
    let seen = app.covered_by().is_none_or(|top| top == crate::ID);
    let gate = app.part_mut::<Gate>();
    let watching = gate.skipped && gate.account.as_ref().is_some_and(|a| !a.user);
    if watching != gate.watching {
        gate.watching = watching;
        gate.left_at = None;
    }
    // React's app is unmounted behind such a gate, and starts over on its first page.
    if gate.cover() == Some(Cover::Instead) {
        app.nav = Nav::default();
        app.menu = None;
    }
    let gate = app.part_mut::<Gate>();
    let showing = gate.showing();
    if std::mem::replace(&mut gate.read_for, showing) != showing && showing.is_some() {
        load(app);
    }
    let gate = app.part_mut::<Gate>();
    if !seen || gate.counted == showing {
        return;
    }
    gate.counted = showing;
    if let Some(reason) = showing {
        app.report(Report::GateShown(reason.said()));
    }
}

/// Starts a sign-in and opens its page in the browser.
pub fn pick(app: &mut App, method: Method) {
    app.part_mut::<Gate>().failed = None;
    settle(app);
    app.call(
        "account_sign_in_start",
        json!({ "method": method.id() }),
        |app, reply, tx| {
            match reply {
                Ok(started) => {
                    let url = started["url"].as_str().unwrap_or_default().to_string();
                    app.part_mut::<Gate>().url = Some(url.clone());
                    browse(app, &url, tx);
                }
                // `offline` arrives as state through `account_changed`.
                Err(e) if error_text(&e) == "offline" => {}
                Err(e) => app.part_mut::<Gate>().failed = Some(error_text(&e)),
            }
            settle(app);
        },
    );
}

/// The reader's own browser, never the task's: a sign-in has to come back to this machine.
fn browse(app: &mut App, url: &str, tx: &mut Tx) {
    let opened = tx.open_url_redacted_then(url, |app: &mut App, opened, _| {
        if let Err(e) = opened {
            app.part_mut::<Gate>().failed = Some(e.to_string());
            settle(app);
        }
    });
    if let Err(e) = opened {
        app.part_mut::<Gate>().failed = Some(e.to_string());
    }
}

/// Opens the page of the sign-in in flight once more, or starts it over where
/// this run never had its address.
pub fn open_again(app: &mut App, tx: &mut Tx) {
    let gate = app.part_mut::<Gate>();
    if let Some(url) = gate.url.clone() {
        // Checked when it was first opened.
        let _ = tx.open_url_redacted(&url);
    } else if let Some(method) = gate.account.as_ref().and_then(|a| a.signing_in) {
        pick(app, method);
    }
}

/// Gives up the sign-in in flight.
pub fn cancel(app: &mut App) {
    app.call("account_sign_in_cancel", json!({}), |_, _, _| {});
}

/// Goes on without an account: for good online, for this run past a required gate.
pub fn skip(app: &mut App) {
    if let Some(reason) = app.part::<Gate>().and_then(Gate::showing) {
        app.report(Report::GateSkipped(reason.said()));
    }
    app.prefs.set(SKIPPED, "1");
    // Clears an `offline` or failed sign-in, so a later gate opens fresh.
    cancel(app);
    let gate = app.part_mut::<Gate>();
    gate.skipped = true;
    gate.bypassed = true;
    gate.over = None;
    settle(app);
}

/// Brings the gate up over the app.
fn raise(app: &mut App, why: Reason, tx: &mut Tx) {
    app.part_mut::<Gate>().over = Some(why);
    app.menu = None;
    tx.blur();
    settle(app);
}

/// Settings' Sign in.
pub fn ask(app: &mut App, tx: &mut Tx) {
    raise(app, Reason::Settings, tx);
}

/// The reader chose Sign out.
pub fn signed_out(app: &mut App) {
    app.part_mut::<Gate>().signed_out_by_reader = true;
}

/// The window came back or left. A skipped reader whose use has made sign-in due
/// meets the gate on coming back after a while away.
pub fn focus(app: &mut App, focused: bool, tx: &mut Tx) {
    let now = clock(app);
    let gate = app.part_mut::<Gate>();
    if !gate.watching {
        return;
    }
    if !focused {
        gate.left_at = Some(now);
    } else if gate.left_at.is_some_and(|left| now - left >= AWAY_MS) && nudge::required(&mut app.prefs) {
        let gate = app.part_mut::<Gate>();
        gate.required = true;
        gate.bypassed = false;
        raise(app, Reason::Required, tx);
    }
}

/// The time now. `app.now` is up to half a minute old, bar in a test, which sets it.
pub fn clock(app: &App) -> i64 {
    if app.handle().is_some() { now_millis() } else { app.now }
}
