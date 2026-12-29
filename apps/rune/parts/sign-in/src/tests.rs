//! `AccountGate.tsx`'s own behaviour, which React has no tests for, through the
//! real window with a server made of closures.

use std::sync::{Arc, Mutex};

use rune::{Key, KeyEvent, Mods, Runtime};
use ui_base::{Action, App, Cover, Page, Part, Place, Report, Shortcut, Value, json, offscreen, pressed};

use crate::gate::{self, Gate, View};
use crate::{SignIn, nudge};

/// Stands in for the app: draws a frame, counts the keys that reach it, and
/// sends what is counted, as `telemetry` does.
struct Under;

#[derive(Default)]
struct Keys(usize);

impl Part for Under {
    fn id(&self) -> &'static str {
        "under"
    }

    fn draw(&self, place: Place, _: &App) -> Option<rune::El> {
        matches!(place, Place::Frame).then(|| {
            rune::el()
                .key("the-app")
                .size(400.0, 400.0)
                .role("button")
                .label("App")
                .on_press(|app: &mut App| app.nav.page = Page::Settings)
        })
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut rune::Tx) -> bool {
        let (step, reason) = match action {
            Action::Report(Report::GateShown(reason)) => ("shown", reason),
            Action::Report(Report::GateSkipped(reason)) => ("skipped", reason),
            _ => return false,
        };
        app.call(
            "track_sign_in_gate",
            json!({ "step": step, "reason": reason }),
            |_, _, _| {},
        );
        true
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut rune::Tx) -> bool {
        app.part_mut::<Keys>().0 += 1;
        pressed(app, Shortcut::SessionNew, key, tx)
    }
}

static PARTS: &[&dyn Part] = &[&Under, &SignIn];
const COMMANDS: &[&str] = &[
    "account_state",
    "account_sign_in_start",
    "account_sign_in_cancel",
    "track_sign_in_gate",
];

/// The server's side: what `account_state` says now, and every other call it got.
#[derive(Clone, Default)]
struct Server(Arc<Mutex<Heard>>);

type Heard = (Value, Vec<String>, Vec<bool>);

impl Server {
    fn says(&self, state: Value) {
        self.0.lock().unwrap().0 = state;
    }

    /// Whether each read since this was last asked was for a gate on screen.
    fn reads(&self) -> Vec<bool> {
        std::mem::take(&mut self.0.lock().unwrap().2)
    }

    /// The calls since this was last asked, `account_state` aside.
    fn heard(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().1)
    }
}

/// An app launched with `prefs` set, on a server that says `state`.
fn launch(prefs: &[(&str, &str)], state: Value) -> (Runtime<App>, Server) {
    let server = Server::default();
    server.says(state);
    let mut app = App::with_parts(PARTS);
    let half = server.clone();
    app.answer_with(COMMANDS, move |cmd, args| {
        let mut held = half.0.lock().unwrap();
        if cmd == "account_state" {
            held.2.push(args["gate"] == true);
        }
        match cmd {
            "account_state" if held.0.is_string() => Err(held.0.clone()),
            "account_state" => Ok(held.0.clone()),
            "account_sign_in_start" => {
                held.1.push(format!("start {}", args["method"].as_str().unwrap()));
                Ok(json!({ "url": "https://drayhq.com/api/app/authorize" }))
            }
            "track_sign_in_gate" => {
                held.1.push(format!(
                    "{} {}",
                    args["step"].as_str().unwrap(),
                    args["reason"].as_str().unwrap()
                ));
                Ok(Value::Null)
            }
            _ => {
                held.1.push("cancel".into());
                Ok(Value::Null)
            }
        }
    });
    for (key, value) in prefs {
        app.prefs.set(key, *value);
    }
    gate::launch(&mut app);
    let mut window = offscreen(app);
    window.frame(0.0);
    (window, server)
}

fn user() -> Value {
    json!({ "user": { "id": "u", "name": "Ada" } })
}

/// The server says `state`, and that it changed.
fn change(window: &mut Runtime<App>, server: &Server, state: Value) {
    server.says(state);
    window.update(|app, tx| app.server_event("account_changed", Value::Null, tx));
    window.frame(0.0);
}

fn act(window: &mut Runtime<App>, action: Action) {
    window.update(move |app, tx| app.act(action.clone(), tx));
    window.frame(0.0);
}

fn says(window: &Runtime<App>, words: &str) -> bool {
    window.elements().iter().any(|e| e.text.as_deref() == Some(words))
}

fn button(window: &Runtime<App>, name: &str) -> bool {
    window.find_by_role("button", name).is_ok()
}

/// The window leaves for `minutes`, then comes back.
fn away(window: &mut Runtime<App>, minutes: i64) {
    focus(window, true);
    focus(window, false);
    window.state.now += minutes * 60_000;
    focus(window, true);
}

fn focus(window: &mut Runtime<App>, focused: bool) {
    window.window_focus(focused);
    window.frame(0.0);
}

fn press(window: &mut Runtime<App>, key: Key) {
    window.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    window.frame(0.0);
}

const DUE: &[(&str, &str)] = &[
    ("dray.signInSkipped", "1"),
    ("dray.useDays", r#"{"n":3,"last":"2025-12-31"}"#),
    ("dray.taskPrMerged", "1"),
];
const SKIPPED: &[(&str, &str)] = &[("dray.signInSkipped", "1")];

#[test]
fn the_ways_in_are_asked_for_as_the_gate_comes_up_and_not_behind_a_skip() {
    let nobody = json!({ "user": null });
    let (mut window, server) = launch(&[], nobody.clone());
    assert_eq!(server.reads(), [false, true]);
    window.update(|app, _| gate::skip(app));
    change(&mut window, &server, nobody);
    assert_eq!(server.reads(), [false]);
    act(&mut window, Action::SignIn);
    assert_eq!(server.reads(), [true]);
}

#[test]
fn a_dev_build_has_no_gate_but_counts_the_day() {
    let app = App::with_parts(PARTS);
    assert!(app.part::<Gate>().is_none());
    assert_eq!(app.cover(), None);
    assert!(
        app.prefs
            .str("dray.useDays")
            .is_some_and(|days| days.starts_with(r#"{"last""#) || days.contains(r#""n":1"#))
    );
}

#[test]
fn a_first_launch_meets_the_gate_with_no_app_behind_it() {
    let (window, server) = launch(&[], json!({}));
    assert_eq!(window.state.cover(), Some(Cover::Instead));
    assert!(!button(&window, "App"));
    assert!(says(&window, "Welcome to Dray"));
    assert!(says(&window, "Pick an account to sign in with."));
    assert_eq!(server.heard(), ["shown first_launch"]);
}

#[test]
fn a_signed_in_reader_gets_the_app_and_is_remembered() {
    let (window, server) = launch(SKIPPED, user());
    assert_eq!(window.state.cover(), None);
    assert!(button(&window, "App"));
    let prefs = &window.state.prefs;
    assert_eq!(prefs.str("dray.signedIn"), Some("1"));
    assert_eq!(prefs.str("dray.onboarded"), Some("1"));
    // So signing out asks again.
    assert_eq!(prefs.str("dray.signInSkipped"), None);
    assert!(server.heard().is_empty());
}

#[test]
fn until_the_server_answers_only_a_remembered_reader_sees_the_app() {
    let mut app = App::with_parts(PARTS);
    gate::stand(&mut app);
    assert_eq!(app.cover(), Some(Cover::Instead));
    assert_eq!(app.part::<Gate>().unwrap().view(), None);
    app.prefs.set("dray.signedIn", "1");
    gate::stand(&mut app);
    assert_eq!(app.cover(), None);
}

#[test]
fn a_server_that_fails_brings_the_gate_with_its_words() {
    let (window, _) = launch(&[("dray.signedIn", "1")], json!("the server stopped answering"));
    assert_eq!(window.state.cover(), Some(Cover::Instead));
    assert!(says(&window, "the server stopped answering"));
    assert!(says(&window, "Pick an account to try again."));
}

#[test]
fn a_sign_in_goes_out_to_the_browser_and_comes_back() {
    let (mut window, server) = launch(&[], json!({}));
    server.heard();
    window.click_by_role("button", "GitHub");
    assert_eq!(server.heard(), ["start github"]);

    change(&mut window, &server, json!({ "signingIn": "github" }));
    assert!(says(&window, "Signing in with GitHub"));
    assert!(says(&window, "Finish signing in in your browser."));
    window.click_by_role("button", "Open again");
    assert_eq!(window.take_url_requests(), ["https://drayhq.com/api/app/authorize"]);
    window.click_by_role("button", "Cancel");
    assert_eq!(server.heard(), ["cancel"]);

    change(
        &mut window,
        &server,
        json!({ "signingIn": "github", "finishing": true }),
    );
    assert!(says(&window, "Finishing sign-in."));
    assert!(!button(&window, "Open again") && !button(&window, "Cancel"));

    change(&mut window, &server, user());
    assert_eq!(window.state.cover(), None);
    assert_eq!(window.state.prefs.str("dray.lastSignInMethod"), Some("github"));
}

#[test]
fn a_sign_in_that_ended_badly_is_not_the_last_used() {
    let (mut window, server) = launch(&[], json!({ "signingIn": "google" }));
    change(&mut window, &server, json!({ "error": "cancelled" }));
    assert!(says(&window, "Sign-in was cancelled"));
    change(&mut window, &server, user());
    assert_eq!(window.state.prefs.str("dray.lastSignInMethod"), None);
}

#[test]
fn open_again_starts_over_where_this_run_never_had_the_address() {
    let (mut window, server) = launch(&[], json!({ "signingIn": "google" }));
    server.heard();
    window.click_by_role("button", "Open again");
    assert_eq!(server.heard(), ["start google"]);
}

#[test]
fn skip_opens_the_app_for_good() {
    let (mut window, server) = launch(&[], json!({}));
    server.heard();
    window.click_by_role("button", "Skip for now");
    window.frame(0.0);
    assert_eq!(window.state.cover(), None);
    assert_eq!(window.state.prefs.str("dray.signInSkipped"), Some("1"));
    assert_eq!(server.heard(), ["skipped first_launch", "cancel"]);
    let (window, _) = launch(SKIPPED, json!({}));
    assert_eq!(window.state.cover(), None);
}

#[test]
fn email_not_open_yet_cannot_be_picked() {
    let (window, _) = launch(&[], json!({ "emailOff": true }));
    assert!(!button(&window, "Email"));
    assert!(says(&window, "Coming in the next few days"));
}

#[test]
fn a_sign_in_turned_away_says_so_and_a_sign_out_does_not() {
    let (mut window, server) = launch(&[], user());
    window.click_by_role("button", "App");
    assert_eq!(window.state.nav.page, Page::Settings);
    change(&mut window, &server, json!({}));
    assert!(says(&window, "You've been signed out"));
    assert_eq!(window.state.nav.page, Page::NewTask);
    assert_eq!(server.heard(), ["shown signed_out"]);

    let (mut window, server) = launch(&[], user());
    act(&mut window, Action::SignedOut);
    change(&mut window, &server, json!({}));
    assert!(says(&window, "Welcome to Dray"));
    assert_eq!(window.state.prefs.str("dray.signedIn"), None);
}

#[test]
fn settings_brings_the_gate_over_the_app_and_keeps_keys_from_it() {
    let (mut window, server) = launch(SKIPPED, json!({}));
    press(&mut window, Key::Text("a".into()));
    assert_eq!(window.state.part::<Keys>().unwrap().0, 1);

    act(&mut window, Action::SignIn);
    assert_eq!(window.state.cover(), Some(Cover::Over));
    assert_eq!(server.heard(), ["shown settings"]);
    press(&mut window, Key::Text("a".into()));
    press(&mut window, Key::Tab);
    assert_eq!(window.state.part::<Keys>().unwrap().0, 1);
    // The app is still there under it, and out of the pointer's reach.
    assert!(window.elements().iter().any(|e| e.key.as_deref() == Some("the-app")));
    window.pointer_move(20.0, 390.0);
    window.pointer_down(20.0, 390.0);
    window.pointer_up(20.0, 390.0);
    assert_eq!(window.state.nav.page, Page::NewTask);

    window.click_by_role("button", "Skip for now");
    assert_eq!(window.state.cover(), None);
    assert_eq!(server.heard(), ["skipped settings", "cancel"]);

    act(&mut window, Action::SignIn);
    change(&mut window, &server, user());
    assert_eq!(window.state.cover(), None);
}

#[test]
fn sign_in_falls_due_on_coming_back_after_ten_minutes() {
    // Two days so far, and today's focus makes the third.
    let (mut window, server) = launch(
        &[
            ("dray.signInSkipped", "1"),
            ("dray.useDays", r#"{"n":2,"last":"2025-12-31"}"#),
        ],
        json!({}),
    );
    away(&mut window, 20);
    assert_eq!(window.state.cover(), None);
    nudge::note_pr_merged(&mut window.state.prefs);
    away(&mut window, 9);
    assert_eq!(window.state.cover(), None);
    away(&mut window, 10);
    assert_eq!(window.state.cover(), Some(Cover::Over));
    assert!(says(&window, "Your agents are still running in the background"));
    assert!(!button(&window, "Skip for now"));
    assert_eq!(server.heard(), ["shown required"]);
    assert!(nudge::required(&mut window.state.prefs));
}

#[test]
fn required_at_launch_stands_in_front_and_the_network_alone_lets_past_for_this_run() {
    let (mut window, server) = launch(DUE, json!({}));
    assert_eq!(window.state.cover(), Some(Cover::Instead));
    assert!(!button(&window, "Skip for now"));
    change(&mut window, &server, json!({ "error": "cancelled" }));
    assert!(!button(&window, "Skip for now"));
    change(&mut window, &server, json!({ "error": "offline" }));
    assert!(says(&window, "Check your connection, or skip for now."));
    window.click_by_role("button", "Skip for now");
    change(&mut window, &server, json!({}));
    assert_eq!(window.state.cover(), None);
    // The next calm moment asks again, in front of the app as at launch.
    away(&mut window, 11);
    assert_eq!(window.state.cover(), Some(Cover::Instead));
    assert_eq!(
        server.heard(),
        ["shown required", "skipped required", "cancel", "shown required"]
    );
}

#[test]
fn a_reader_who_never_skipped_is_not_watched() {
    let (mut window, _) = launch(&DUE[1..], user());
    away(&mut window, 30);
    assert_eq!(window.state.cover(), None);
}

#[test]
fn tab_walks_the_gate_in_front_of_the_app() {
    let (mut window, server) = launch(&[], json!({}));
    server.heard();
    // The window's own three buttons come first, but a Mac draws those itself.
    for _ in 0..if cfg!(target_os = "macos") { 1 } else { 4 } {
        press(&mut window, Key::Tab);
    }
    press(&mut window, Key::Enter);
    assert_eq!(server.heard(), ["start github"]);
    assert_eq!(window.state.part::<Keys>().map_or(0, |k| k.0), 0);
}

#[test]
fn a_poll_that_fails_keeps_the_reader_where_they_are() {
    let (mut window, server) = launch(&[], user());
    change(&mut window, &server, json!("not connected"));
    assert_eq!(window.state.cover(), None);
    assert!(matches!(
        window.state.part::<Gate>().unwrap().view(),
        Some(View::Choose(_))
    ));
}

#[test]
fn a_task_whose_pull_request_reads_merged_is_noted() {
    let mut app = App::with_parts(PARTS);
    ui_base::fixture::world(&mut app);
    let item = app.store.sessions.iter_mut().find(|i| i.session_id == "idle");
    item.unwrap().branch = Some("fix".into());
    let mut read = |state: &str| {
        let mark = json!({
            "number": 7, "url": "https://github.com/acme/dray/pull/7", "headRefName": "fix", "isDraft": false,
            "state": state, "checksState": "CLEAR", "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN",
            "reviewDecision": null,
        });
        app.answers(&[("pr_marks", json!([mark]))]);
        ui_prs::refresh_repos(&mut app, vec![ui_base::fixture::DRAY.into()]);
        SignIn.pulls_read(&mut app, &mut rune::Tx::default());
        nudge::pr_merged(&app.prefs)
    };
    assert!(!read("OPEN"));
    assert!(read("MERGED"));
}
