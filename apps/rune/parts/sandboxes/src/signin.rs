//! One agent's sign-in on the reader's sandbox: the step it is on while the
//! sandbox is made, woken and the agent installed, then its page, its code
//! where it shows one, and for Claude the code its page gives back. Where the
//! agent takes an API key, the choice of method comes first.

use std::time::Duration;

use rune::{El, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input};
use ui_base::cloud::{Answer, Error, LOCAL, SandboxApi, SignInAgent, SignInProgress, SignInState, provider_of};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Button, Dialog, FieldState, Look, Size, Variant, input, input_box, spinner};
use ui_base::{App, fade, json, radius, type_};

use crate::agents::{agent_label, wire_name};
use crate::marks::{self, titled};
use crate::stand_in::choice::{AuthOption, Choices, Pick, choice, key_ready};
use crate::stand_in::updates::{error_text, failure_line};
use crate::state::{State, changed, copied, copy, failed, fresh, overview};

pub struct Signing {
    id: String,
    server: String,
    agent: SignInAgent,
    progress: Option<SignInProgress>,
    error: Option<Error>,
    code: TextEdit,
    pick: Pick,
    /// Whether the key went off: the progress drawn is then the key's.
    sent: bool,
    /// A login being ended because a key was picked. Save waits for it: a
    /// cancel landing after the key started would end the key's run.
    ending: bool,
    /// This go at it. Answers to an earlier one are dropped.
    attempt: u64,
    /// The progress an ask was armed by, so only the newest asks again.
    beat: u64,
}

impl Signing {
    fn state(&self) -> Option<SignInState> {
        self.progress.as_ref().map(|p| p.state)
    }

    /// A code on its way is never walked away from: Claude's answer to it is
    /// what the reader is waiting on.
    fn checking(&self) -> bool {
        self.state() == Some(SignInState::Checking)
    }
}

fn signing(app: &mut App) -> Option<&mut Signing> {
    app.part_mut::<State>().signing.as_mut()
}

/// The sign-in `attempt` was made for, while it is still the one on screen.
fn on(app: &mut App, attempt: u64) -> Option<&mut Signing> {
    signing(app).filter(|s| s.attempt == attempt)
}

/// Opens it for `agent` on account `id`, and starts the agent's own login.
pub fn open(app: &mut App, id: &str, agent: SignInAgent) {
    let Some(server) = overview(app, id).map(|o| o.server.clone()) else {
        return;
    };
    load_choices(app, agent);
    app.part_mut::<State>().signing = Some(Signing {
        id: id.into(),
        server,
        agent,
        progress: None,
        error: None,
        code: TextEdit::new(""),
        pick: Pick::default(),
        sent: false,
        ending: false,
        attempt: 0,
        beat: 0,
    });
    begin(app);
}

/// Which ways in `agent` has, by its harness's name, GitHub having none.
fn harness_of(agent: SignInAgent) -> Option<String> {
    Some(json!(agent.harness()?).as_str()?.to_string())
}

fn load_choices(app: &mut App, agent: SignInAgent) {
    let Some(harness) = harness_of(agent) else { return };
    if app.part_mut::<State>().choices.contains_key(&harness) {
        return;
    }
    let args = json!({ "harness": harness });
    let read = app.cloud.invoke::<Choices>(LOCAL, "agent_sign_in_choices", args);
    app.wait(read, move |app, choices, _| {
        if let Ok(choices) = choices {
            app.part_mut::<State>().choices.insert(harness, choices);
        }
    });
}

/// A go at it from the start: the login, or with a key picked the end of one
/// already under way.
fn begin(app: &mut App) {
    let attempt = fresh(app);
    let Some(s) = signing(app) else { return };
    s.attempt = attempt;
    // The poll already armed is about the login just ended.
    s.beat = attempt;
    s.sent = false;
    s.progress = None;
    s.error = None;
    s.code = TextEdit::new("");
    let keyed = s.pick.method.is_some();
    s.ending = keyed;
    if keyed {
        return ask(
            app,
            |api, server| api.sign_in_cancel(server),
            move |app, _| {
                if let Some(s) = on(app, attempt) {
                    s.ending = false;
                }
            },
        );
    }
    let agent = s.agent;
    ask(
        app,
        |api, server| api.sign_in_start(server, agent),
        move |app, reply| started(app, attempt, reply),
    );
}

/// A call about the open sign-in's account.
fn ask<T: Send + 'static>(
    app: &mut App,
    call: impl FnOnce(&SandboxApi, &str) -> Answer<T>,
    land: impl FnOnce(&mut App, Result<T, Error>) + Send + 'static,
) {
    let Some(s) = signing(app) else { return };
    let (id, server) = (s.id.clone(), s.server.clone());
    let answer = call(&app.cloud.sandbox_api(&id), &server);
    app.wait(answer, |app, reply, _| land(app, reply));
}

fn started(app: &mut App, attempt: u64, reply: Result<SignInProgress, Error>) {
    let Some(s) = on(app, attempt) else { return };
    match reply {
        Ok(p) => note(app, p),
        Err(e) => s.error = Some(e),
    }
}

fn ended() -> Error {
    failed("The sign-in ended. Start it again.")
}

/// Takes in where it is, and arms the next ask. The server asks the sandbox at
/// most every 3 seconds while the reader is at the page.
fn note(app: &mut App, progress: SignInProgress) {
    let beat = fresh(app);
    let Some(s) = signing(app) else { return };
    let state = progress.state;
    s.beat = beat;
    s.progress = Some(progress);
    let wait = match state {
        SignInState::Failed => return,
        SignInState::Done => 600,
        SignInState::Waiting => 1500,
        SignInState::Working | SignInState::Checking => 1000,
    };
    app.after(Duration::from_millis(wait), move |app, _| {
        if signing(app).is_none_or(|s| s.beat != beat) {
            return;
        }
        if state == SignInState::Done {
            return leave(app);
        }
        ask(
            app,
            |api, server| api.sign_in_progress(server),
            move |app, reply| progressed(app, beat, reply),
        );
    });
}

fn progressed(app: &mut App, beat: u64, reply: Result<Option<SignInProgress>, Error>) {
    let Some(s) = signing(app).filter(|s| s.beat == beat) else {
        return;
    };
    match reply {
        Ok(Some(p)) if p.agent == wire_name(s.agent) => note(app, p),
        Ok(_) => s.error = Some(ended()),
        // The server is only out of reach for now: ask again in a while.
        Err(_) => {
            if let Some(p) = s.progress.clone() {
                note(app, p);
            }
        }
    }
}

fn send_code(app: &mut App, tx: &mut Tx) {
    let Some(s) = signing(app) else { return };
    let code = s.code.text.clone();
    let Some(now) = s.progress.clone().filter(|_| !s.checking() && !code.trim().is_empty()) else {
        return;
    };
    tx.instant();
    note(
        app,
        SignInProgress {
            state: SignInState::Checking,
            step: "Checking code".into(),
            error: None,
            ..now
        },
    );
    // The server moves the progress on to its answer, which the next read
    // brings; a refusal arrives there in Claude's words.
    ask(app, |api, server| api.sign_in_code(server, &code), |_, _| {});
}

fn pick_method(app: &mut App, method: Option<AuthOption>, tx: &mut Tx) {
    let Some(s) = signing(app) else { return };
    let keyed = s.pick.method.is_some();
    s.pick.method = method;
    tx.instant();
    if s.pick.method.is_some() != keyed {
        if !keyed {
            tx.focus("sign-in/key/text", tx.by_keys());
        }
        begin(app);
    }
}

fn save_key(app: &mut App, tx: &mut Tx) {
    let choices = choices(app);
    let Some(s) = signing(app) else { return };
    let ready = key_ready(&choices, &s.pick) && !s.ending && !s.sent;
    let Some(method) = s.pick.method.as_ref().filter(|_| ready) else {
        return;
    };
    let (agent, auth) = (s.agent, method.id.clone());
    let (provider, key) = (s.pick.provider.clone(), s.pick.key.text.trim().to_string());
    tx.instant();
    s.error = None;
    s.sent = true;
    let attempt = s.attempt;
    ask(
        app,
        |api, server| api.sign_in_key(server, agent, &auth, provider.as_deref(), &key),
        move |app, reply| started(app, attempt, reply),
    );
}

/// The login starts over; a failed key goes back to its form, the key still in it.
fn again(app: &mut App, tx: &mut Tx) {
    tx.instant();
    let attempt = fresh(app);
    let Some(s) = signing(app) else { return };
    if s.pick.method.is_none() {
        return begin(app);
    }
    s.attempt = attempt;
    s.beat = attempt;
    s.sent = false;
    s.progress = None;
    s.error = None;
}

fn choices(app: &App) -> Choices {
    let state = app.part::<State>();
    let agent = state.and_then(|s| s.signing.as_ref()).and_then(|s| harness_of(s.agent));
    let known = agent.and_then(|h| state?.choices.get(&h));
    known.cloned().unwrap_or_default()
}

/// The reader closes it, which ends a login still under way.
pub fn close(app: &mut App, tx: &mut Tx) {
    let Some(s) = signing(app).filter(|s| !s.checking()) else {
        return;
    };
    let over = matches!(s.state(), Some(SignInState::Done | SignInState::Failed));
    if s.error.is_none() && !over {
        ask(app, |api, server| api.sign_in_cancel(server), |_, _| {});
    }
    // React drops the dialog whole, with no fade.
    tx.instant();
    leave(app);
}

fn leave(app: &mut App) {
    if let Some(s) = app.part_mut::<State>().signing.take() {
        changed(app, &s.id);
    }
}

/// The first key way in, picked and filled, for a snapshot.
pub fn at_key(app: &mut App, provider: Option<&str>, key: TextEdit) {
    let method = choices(app).options.into_iter().find(|o| o.needs_key);
    pick_method(app, method, &mut Tx::default());
    if let Some(s) = signing(app) {
        s.pick.provider = provider.map(Into::into);
        s.pick.key = key;
    }
}

/// As if no answer had come yet, for a snapshot.
pub fn unanswered(s: &mut Option<Signing>) {
    if let Some(s) = s {
        s.progress = None;
        s.error = None;
    }
}

/// The mark of a sign-in's step.
#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Running,
    Done,
    Failed,
}

/// A sign-in's step, as a short label with its state's mark.
pub fn step_line(app: &App, mark: Mark, label: &str, dim: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let ink = if dim {
        c.muted_foreground
    } else {
        look.var("--popover-foreground")
    };
    let mark = match mark {
        Mark::Done => icon(&dray::CHECK, 16.0).color(c.accent_add),
        Mark::Running => spinner(16.0, ink),
        Mark::Failed => el().size(16.0, 16.0).radius(8.0).fill(c.destructive),
    };
    row().w_full().h(32.0).items_center().gap(8.0).child(mark).child(
        text(label)
            .font(type_::medium(type_::UI))
            .color(ink)
            .truncate()
            .shrink(),
    )
}

/// The open dialog, floated over the window.
pub fn draw(app: &App) {
    let Some(s) = app.part::<State>().and_then(|s| s.signing.as_ref()) else {
        return;
    };
    let look = app.look();
    let on = app.cloud.provider_label(provider_of(&s.id));
    let title = format!("{} on {on}", agent_label(s.agent));
    let mut dialog = Dialog::new("sign-in", title.clone())
        .width(400.0)
        .heading(titled(app, marks::agent(app, s.agent, 16.0), title))
        .child(body(app, s));
    if s.checking() {
        dialog = dialog.held().no_cross();
    }
    app.float(|layer| dialog.build(look, layer, close));
}

fn body(app: &App, s: &Signing) -> El {
    let look = app.look();
    let keyed = s.pick.method.is_some();
    let state = s.state();
    let progress = s.progress.as_ref();
    let mut body = col().w_full().gap(12.0);
    if !s.sent {
        // React keeps an empty form here, and the gap beside it.
        body = body.child(form(app, s).unwrap_or_else(el).key("sign-in/form"));
    }
    if !keyed && progress.is_none() && s.error.is_none() {
        body = body.child(step_line(app, Mark::Running, "Starting sign-in", false).key("sign-in/step"));
    }
    let at_page = matches!(state, Some(SignInState::Waiting | SignInState::Checking));
    if let Some(p) = progress.filter(|_| !keyed && at_page)
        && let Some(url) = &p.url
    {
        body = body.children(at_the_page(app, s, p, url));
    }
    if let Some(p) = progress {
        if state == Some(SignInState::Failed) {
            body = body.child(step_line(app, Mark::Failed, &p.step, false).key("sign-in/step"));
            let said = p.error.as_ref().filter(|e| !e.is_empty());
            body = body.children(said.map(|e| error_text(app, e).key("sign-in/said")));
        } else if state != Some(SignInState::Waiting) || !p.paste {
            // A device flow waits on its vendor; a pasted code needs no line saying so.
            let mark = if state == Some(SignInState::Done) {
                Mark::Done
            } else {
                Mark::Running
            };
            body = body.child(step_line(app, mark, &p.step, at_page).key("sign-in/step"));
        }
    }
    body = body.children(
        s.error
            .as_ref()
            .map(|e| failure_line(app, "sign-in", e, look.var("--popover-foreground"))),
    );
    let stuck = s.error.as_ref().is_some_and(|e| e.too_old.is_none());
    if state == Some(SignInState::Failed) || stuck {
        let expired = progress.is_some_and(|p| p.expired);
        let retry = Button::new("sign-in/again")
            .label(if expired { "Start again" } else { "Try again" })
            .variant(if expired { Variant::Default } else { Variant::Outline })
            .size(Size::Sm)
            .build(look)
            .on_press(again);
        body = body.child(row().key("sign-in/retry").w_full().justify_end().child(retry));
    }
    body
}

fn picked(app: &mut App) -> Option<&mut Pick> {
    signing(app).map(|s| &mut s.pick)
}

fn form(app: &App, s: &Signing) -> Option<El> {
    let look = app.look();
    let choices = choices(app);
    let form = choice(app, &choices, &s.pick, picked, pick_method, save_key);
    if s.pick.method.is_none() {
        return form;
    }
    let mut save = Button::new("sign-in/save")
        .label("Save")
        .disabled(!key_ready(&choices, &s.pick) || s.ending);
    if s.ending {
        save = save.leading(spinner(14.0, look.c.button_primary_foreground));
    }
    let save = row().w_full().justify_end().child(save.build(look).on_press(save_key));
    Some(col().w_full().gap(12.0).children(form).child(save))
}

/// `text-base` at 14px here, spaced out so a code is read letter by letter.
const CODE: TextStyle = TextStyle {
    line_height: 20.0,
    tracking: 1.4,
    ..type_::medium(TextStyle::new(14.0, 500.0))
};

fn at_the_page(app: &App, s: &Signing, p: &SignInProgress, url: &str) -> Vec<El> {
    let look = app.look();
    let checking = s.checking();
    let link = url.to_string();
    let open = Button::new("sign-in/open")
        .label("Open sign-in page")
        .trailing(icon(&lucide::ARROW_UP_RIGHT, 16.0).color(look.c.button_primary_foreground))
        .disabled(checking)
        .build(look)
        .w_full()
        .on_press(move |_: &mut App, tx: &mut Tx| {
            // The link signs in whoever holds it, so a failure must not log it.
            if let Err(e) = tx.open_url_redacted(&link) {
                log::warn!("could not open the sign-in page: {e:?}");
            }
        });
    let mut all = vec![open];
    if let Some(code) = &p.code {
        let words = code.clone();
        let done = copied(app, "code");
        let copy = Button::new("sign-in/copy")
            .name("Copy code")
            .icon(if done { &lucide::CHECK } else { &lucide::COPY })
            .variant(Variant::Outline)
            .size(Size::Icon)
            .build(look)
            .on_press(move |_: &mut App, tx: &mut Tx| copy(tx, "code", words.clone()));
        all.push(
            row()
                .key("sign-in/code-row")
                .w_full()
                .gap(8.0)
                .items_center()
                .child(code_box(app, code))
                .child(copy),
        );
    }
    if p.paste {
        let field = if checking {
            sent_code(look, &s.code)
        } else {
            input(look, "sign-in/code", &s.code, "Code", |field| {
                field
                    .secure()
                    .on_edit_opt(|app: &mut App| signing(app).map(|s| &mut s.code))
                    .on_submit(send_code)
            })
        };
        let done = Button::new("sign-in/done")
            .label("Done")
            .disabled(checking || s.code.text.trim().is_empty())
            .build(look)
            .on_press(send_code);
        all.push(
            row()
                .key("sign-in/paste-row")
                .w_full()
                .gap(8.0)
                .items_center()
                .child(field.grow(1.0))
                .child(done),
        );
    }
    all
}

/// The code's field while it is checked: the kit's own input has no disabled look.
fn sent_code(look: &Look, code: &TextEdit) -> El {
    let c = &look.c;
    let style = TextStyle {
        tracking: 0.0,
        weight: 400.0,
        ..CODE
    };
    let field = text_input(code, style)
        .key("sign-in/code/text")
        .single_line()
        .secure()
        .disabled(true)
        .color(c.foreground)
        .placeholder("Code", c.muted_foreground)
        .label("Code")
        .grow(1.0)
        .no_focus_ring();
    let state = FieldState {
        disabled: true,
        ..FieldState::default()
    };
    input_box(look, "sign-in/code", state, field)
}

/// A field that only shows the code, to be read or selected.
fn code_box(app: &App, code: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let field = text(code)
        .key("sign-in/shown/text")
        .font(CODE)
        .color(look.var("--popover-foreground"))
        .selectable(true)
        .truncate();
    row()
        .key("sign-in/shown")
        .label("Code")
        .h(32.0)
        .grow(1.0)
        .px(10.0)
        .center()
        .radius(radius::LG)
        .border(1.0, c.input)
        .fill(if look.dark {
            fade(c.input, 0.3)
        } else {
            rune::Color::TRANSPARENT
        })
        .child(field)
}

#[cfg(test)]
mod tests {
    use ui_base::Value;

    use super::*;
    use crate::fixture::{answers_by, connected_boat};
    use crate::state;

    fn at(app: &App) -> &Signing {
        app.part::<State>().unwrap().signing.as_ref().unwrap()
    }

    fn started_on(progress: Value) -> App {
        let mut app = App::bare();
        connected_boat(&mut app);
        state::open(&mut app);
        app.answers(&[("boat_sign_in_start", progress)]);
        open(&mut app, "boat", SignInAgent::Claude);
        app
    }

    fn waiting(paste: bool) -> Value {
        json!({ "agent": "claude", "step": "Waiting for you", "state": "waiting", "url": "https://x.dev", "code": null, "paste": paste, "error": null, "expired": false })
    }

    #[test]
    fn another_agents_progress_or_none_reads_as_an_ended_sign_in() {
        let other = SignInProgress {
            agent: "codex".into(),
            ..SignInProgress::default()
        };
        for answer in [None, Some(other)] {
            let mut app = started_on(waiting(true));
            let beat = at(&app).beat;
            progressed(&mut app, beat, Ok(answer));
            assert_eq!(at(&app).error, Some(ended()));
        }
    }

    #[test]
    fn a_failed_ask_keeps_what_was_shown_and_asks_again() {
        let mut app = started_on(waiting(true));
        let beat = at(&app).beat;
        progressed(&mut app, beat, Err(failed("offline")));
        assert_ne!(at(&app).beat, beat);
        assert!(at(&app).error.is_none());
        assert_eq!(at(&app).state(), Some(SignInState::Waiting));
    }

    #[test]
    fn an_answer_to_an_older_ask_is_dropped() {
        let mut app = started_on(waiting(true));
        let old = at(&app).beat;
        signing(&mut app).unwrap().code = TextEdit::new("abc");
        send_code(&mut app, &mut Tx::default());
        assert!(at(&app).checking());
        progressed(&mut app, old, Ok(serde_json::from_value(waiting(true)).unwrap()));
        assert!(at(&app).checking());
    }

    #[test]
    fn a_code_being_checked_holds_the_dialog_open() {
        let mut app = started_on(waiting(true));
        signing(&mut app).unwrap().code = TextEdit::new("abc");
        send_code(&mut app, &mut Tx::default());
        close(&mut app, &mut Tx::default());
        assert!(app.part::<State>().unwrap().signing.is_some());
    }

    #[test]
    fn picking_a_key_ends_the_login_and_going_back_starts_it_over() {
        let mut app = started_on(waiting(true));
        let (first, polled) = (at(&app).attempt, at(&app).beat);
        let key = AuthOption {
            id: "anthropic".into(),
            label: "API key".into(),
            needs_key: true,
        };
        pick_method(&mut app, Some(key), &mut Tx::default());
        assert!(at(&app).progress.is_none() && !at(&app).ending);
        assert_ne!(at(&app).attempt, first);
        progressed(&mut app, polled, Ok(None));
        assert!(at(&app).error.is_none(), "the old login's last poll says nothing here");
        pick_method(&mut app, None, &mut Tx::default());
        assert_eq!(at(&app).state(), Some(SignInState::Waiting));
    }

    #[test]
    fn a_key_on_its_way_is_not_sent_again() {
        let mut app = started_on(waiting(true));
        let s = signing(&mut app).unwrap();
        s.pick.method = Some(AuthOption {
            id: "anthropic".into(),
            label: "API key".into(),
            needs_key: true,
        });
        s.pick.key = TextEdit::new("sk-1");
        answers_by(&mut app, &[("boat_sign_in_key", |_| Err(json!("The key was refused")))]);
        save_key(&mut app, &mut Tx::default());
        signing(&mut app).unwrap().error = None;
        save_key(&mut app, &mut Tx::default());
        assert!(at(&app).error.is_none(), "a second one would have been refused too");
    }

    #[test]
    fn a_failed_key_goes_back_to_its_form_with_the_key_in_it() {
        let mut app = started_on(waiting(true));
        let s = signing(&mut app).unwrap();
        s.pick.method = Some(AuthOption {
            id: "anthropic".into(),
            label: "API key".into(),
            needs_key: true,
        });
        s.pick.key = TextEdit::new("sk-1");
        answers_by(&mut app, &[("boat_sign_in_key", |_| Err(json!("The key was refused")))]);
        save_key(&mut app, &mut Tx::default());
        assert!(at(&app).sent && at(&app).error.is_some());
        again(&mut app, &mut Tx::default());
        assert!(!at(&app).sent && at(&app).error.is_none());
        assert_eq!(at(&app).pick.key.text, "sk-1");
    }
}
