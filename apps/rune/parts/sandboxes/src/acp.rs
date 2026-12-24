//! An added agent's sign-in on the sign-ins sandbox, in its own terminal
//! there. Done has the server note what the sign-in wrote in the home folder
//! and the keyring, which every base then takes with the built-in logins.

use rune::{El, Tx, col, row, text};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use ui_base::cloud::{Answer, Error, SandboxApi, provider_of};
use ui_base::kit::{Button, Dialog, Size, Variant, spinner};
use ui_base::store::terminals::{TermTab, home_terminal};
use ui_base::{App, Place, Value, fade, json, radius, stand_in, type_};

use crate::agents::AcpAgent;
use crate::marks::{self, titled};
use crate::signin::{Mark, step_line};
use crate::stand_in::updates::failure_line;
use crate::state::{State, changed, failed, fresh, overview};

/// The terminal row it signs in on.
const ROW: &str = "sandbox-sign-ins";
const N: u32 = 1;

pub struct AcpSignIn {
    id: String,
    server: String,
    agent: AcpAgent,
    step: Step,
    /// The machine its terminal is on, where it needs one.
    terminal: Option<String>,
    error: Option<Error>,
    attempt: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Waking,
    Adding,
    Starting,
    Terminal,
    Saving,
}

const STEPS: [(Step, &str); 3] = [
    (Step::Waking, "Waking the sign-ins sandbox"),
    (Step::Adding, "Adding the agent there"),
    (Step::Starting, "Starting its sign-in"),
];

#[derive(Deserialize)]
struct Started {
    command: Option<String>,
}

fn acp(app: &mut App) -> Option<&mut AcpSignIn> {
    app.part_mut::<State>().acp.as_mut()
}

fn on(app: &mut App, attempt: u64) -> Option<&mut AcpSignIn> {
    acp(app).filter(|a| a.attempt == attempt)
}

/// Opens it for `agent` on account `id`, and wakes the sandbox.
pub fn open(app: &mut App, id: &str, agent: AcpAgent) {
    let Some(server) = overview(app, id).map(|o| o.server.clone()) else {
        return;
    };
    app.part_mut::<State>().acp = Some(AcpSignIn {
        id: id.into(),
        server,
        agent,
        step: Step::Waking,
        terminal: None,
        error: None,
        attempt: 0,
    });
    begin(app);
}

fn begin(app: &mut App) {
    let attempt = fresh(app);
    let Some(a) = acp(app) else { return };
    a.attempt = attempt;
    a.step = Step::Waking;
    a.terminal = None;
    a.error = None;
    ask(
        app,
        attempt,
        |api, server| api.home_connect(server),
        move |app, id| {
            let Some(server) = on(app, attempt).map(|a| a.server.clone()) else {
                return;
            };
            let here = app.cloud.machine_here(&server, &id);
            land(app, attempt, here, move |app, here| {
                if let Some(a) = on(app, attempt) {
                    a.step = Step::Adding;
                }
                carry(app, attempt, here);
            });
        },
    );
}

/// A call about the account, whose failure is the attempt's.
fn ask<T: Send + 'static>(
    app: &mut App,
    attempt: u64,
    call: impl FnOnce(&SandboxApi, &str) -> Answer<T>,
    then: impl FnOnce(&mut App, T) + Send + 'static,
) {
    let Some(a) = on(app, attempt) else { return };
    let (id, server) = (a.id.clone(), a.server.clone());
    let answer = call(&app.cloud.sandbox_api(&id), &server);
    land(app, attempt, answer, then);
}

/// A call to a machine itself, whose failure is the attempt's.
fn tell<T: DeserializeOwned + Send + 'static>(
    app: &mut App,
    attempt: u64,
    machine: &str,
    cmd: &str,
    args: Value,
    then: impl FnOnce(&mut App, T) + Send + 'static,
) {
    let answer = app.cloud.invoke(machine, cmd, args);
    land(app, attempt, answer, then);
}

fn land<T: Send + 'static>(
    app: &mut App,
    attempt: u64,
    answer: impl Future<Output = Result<T, Error>> + Send + 'static,
    then: impl FnOnce(&mut App, T) + Send + 'static,
) {
    app.wait(answer, move |app, reply, _| match (reply, on(app, attempt)) {
        (_, None) => {}
        (Ok(v), _) => then(app, v),
        (Err(e), Some(a)) => a.error = Some(e),
    });
}

/// Adds the agent on machine `here` where it lacks it, so the sign-in runs the
/// one the reader added (`carryAgent`).
fn carry(app: &mut App, attempt: u64, here: String) {
    let Some(a) = on(app, attempt) else { return };
    let (server, id) = (a.server.clone(), a.agent.id.clone());
    if server == here {
        return note(app, attempt, here);
    }
    let read = |v: &Value| serde_json::from_value::<AcpAgent>(v.clone()).ok();
    let listed = move |all: Vec<Value>, id: &str| all.into_iter().find(|a| a["id"] == id);
    tell(
        app,
        attempt,
        &server,
        "acp_agents",
        json!({}),
        move |app, all: Vec<Value>| {
            // Sent on as it was read, so nothing this app doesn't model is lost.
            let raw = listed(all, &id);
            let Some((agent, raw)) = raw.and_then(|raw| Some((read(&raw)?, raw))) else {
                return note(app, attempt, here);
            };
            let machine = here.clone();
            tell(
                app,
                attempt,
                &machine,
                "acp_agents",
                json!({}),
                move |app, all: Vec<Value>| match listed(all, &id).as_ref().and_then(read) {
                    Some(there) if there.same(&agent) => note(app, attempt, here),
                    // Ids are picked per machine, so the same one may name another agent there.
                    Some(_) => {
                        if let Some(a) = on(app, attempt) {
                            a.error = Some(failed(&format!(
                                "{id} names another agent on that machine; remove it there, or add this one under another name"
                            )));
                        }
                    }
                    None => {
                        let machine = here.clone();
                        let args = json!({ "agent": raw });
                        tell(app, attempt, &machine, "acp_agent_adopt", args, move |app, _: Value| {
                            note(app, attempt, here)
                        });
                    }
                },
            );
        },
    );
}

/// Noted after the install, so only what the sign-in writes is carried.
fn note(app: &mut App, attempt: u64, here: String) {
    let Some(agent) = on(app, attempt).map(|a| a.agent.id.clone()) else {
        return;
    };
    let named = agent.clone();
    ask(
        app,
        attempt,
        |api, server| api.home_acp_begin(server, &named),
        move |app, _| {
            if let Some(a) = on(app, attempt) {
                a.step = Step::Starting;
            }
            let args = json!({ "id": agent, "row": ROW, "home": true, "n": N });
            let machine = here.clone();
            tell(
                app,
                attempt,
                &machine,
                "acp_agent_sign_in",
                args,
                move |app, started: Started| {
                    let Some(a) = on(app, attempt) else { return };
                    a.terminal = started.command.filter(|c| !c.is_empty()).map(|_| here);
                    a.step = Step::Terminal;
                },
            );
        },
    );
}

/// Its screen held what the reader typed, a key among it.
fn end_terminal(app: &mut App) {
    if let Some(machine) = acp(app).and_then(|a| a.terminal.clone()) {
        let args = json!({ "sessionId": ROW, "home": true, "n": N });
        drop(app.cloud.invoke::<Value>(&machine, "terminal_close", args));
    }
}

fn done(app: &mut App) {
    let Some(a) = acp(app).filter(|a| a.step == Step::Terminal) else {
        return;
    };
    a.step = Step::Saving;
    a.error = None;
    let (id, server, agent, attempt) = (a.id.clone(), a.server.clone(), a.agent.id.clone(), a.attempt);
    end_terminal(app);
    let finish = app.cloud.sandbox_api(&id).home_acp_finish(&server, &agent);
    app.wait(finish, move |app, reply, _| {
        let Some(a) = on(app, attempt) else { return };
        match reply {
            Ok(_) => leave(app),
            Err(e) => {
                a.error = Some(e);
                a.step = Step::Terminal;
            }
        }
    });
}

/// The reader closes it, which ends its terminal and lets the sandbox go.
pub fn close(app: &mut App, tx: &mut Tx) {
    let Some(a) = acp(app).filter(|a| a.step != Step::Saving) else {
        return;
    };
    let (id, server) = (a.id.clone(), a.server.clone());
    end_terminal(app);
    drop(app.cloud.sandbox_api(&id).home_disconnect(&server));
    // React drops the dialog whole, with no fade.
    tx.instant();
    leave(app);
}

fn leave(app: &mut App) {
    if let Some(a) = app.part_mut::<State>().acp.take() {
        changed(app, &a.id);
    }
}

/// The open dialog, floated over the window.
pub fn draw(app: &App) {
    let Some(a) = app.part::<State>().and_then(|s| s.acp.as_ref()) else {
        return;
    };
    let label = app.cloud.provider_label(provider_of(&a.id));
    let title = format!("{} on {label}", a.agent.label);
    let mut dialog = Dialog::new("acp-sign-in", title.clone())
        .width(720.0)
        .heading(titled(app, marks::acp_agent(app, &a.agent, 16.0), title))
        .child(body(app, a, &label));
    if a.step == Step::Saving {
        dialog = dialog.held().no_cross();
    } else if a.terminal.is_some() {
        // Escape is the agent's while its terminal is up (omp's setup moves on
        // with it), and a stray click would end a sign-in half typed.
        dialog = dialog.held();
    }
    app.float(|layer| dialog.build(app.look(), layer, close));
}

fn body(app: &App, a: &AcpSignIn, label: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let mut body = col().w_full().gap(12.0);
    match STEPS.iter().position(|(s, _)| *s == a.step) {
        Some(at) => {
            for (i, (_, says)) in STEPS.iter().enumerate().take(at + 1) {
                let mark = match () {
                    _ if i < at => Mark::Done,
                    _ if a.error.is_some() => Mark::Failed,
                    _ => Mark::Running,
                };
                body = body.child(step_line(app, mark, says, false).key(*says));
            }
        }
        None => {
            body = match &a.terminal {
                Some(server) => {
                    let tab = TermTab {
                        key: home_terminal(server, N),
                        server: server.clone(),
                        home: true,
                        n: N,
                        session: None,
                    };
                    let pane = app
                        .draw(Place::Terminal(ROW, &tab))
                        .unwrap_or_else(|| stand_in(look, "Terminal"));
                    body.child(
                        text(format!(
                            "Sign in below, then press Done. Every new task on {label} starts with this sign-in."
                        ))
                        .font(type_::UI)
                        .color(c.muted_foreground)
                        .wrap()
                        .key("acp/how"),
                    )
                    .child(
                        col()
                            .key("acp/terminal")
                            .w_full()
                            .h(360.0)
                            .radius(radius::LG)
                            .clip_rounded(radius::LG)
                            .border(1.0, fade(c.border, 0.6))
                            .child(pane),
                    )
                }
                None => body.child(step_line(app, Mark::Done, "Signed in", false).key("acp/signed")),
            };
            let saving = a.step == Step::Saving;
            let mut done = Button::new("acp/done").label("Done").size(Size::Sm).disabled(saving);
            if saving {
                done = done.leading(spinner(14.0, c.button_primary_foreground));
            }
            let done = done.build(look).on_press(|app: &mut App, tx: &mut Tx| {
                tx.instant();
                self::done(app);
            });
            body = body.child(row().key("acp/end").w_full().justify_end().child(done));
        }
    }
    let Some(error) = &a.error else { return body };
    body = body.child(failure_line(app, "acp", error, look.var("--popover-foreground")));
    if a.step == Step::Terminal {
        return body;
    }
    let again = Button::new("acp/again")
        .label("Try again")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .build(look)
        .on_press(|app: &mut App, tx: &mut Tx| {
            tx.instant();
            begin(app);
        });
    body.child(row().key("acp/retry").w_full().justify_end().child(again))
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::fixture::{AnswerTo, answers_by, connected_boat, servers};
    use crate::state;

    fn agent(command: &str) -> Value {
        json!({ "id": "omp", "label": "omp", "command": command, "args": ["acp"], "env": {}, "version": null, "fromRegistry": false, "icon": null })
    }

    /// Boat's sandbox `box`, up as a server here.
    fn app() -> App {
        let mut app = App::bare();
        connected_boat(&mut app);
        state::open(&mut app);
        servers(
            &app,
            json!([{ "id": "box", "name": "box", "on": true, "status": "connected", "cloud": true }]),
        );
        app
    }

    fn at(app: &App) -> &AcpSignIn {
        app.part::<State>().unwrap().acp.as_ref().unwrap()
    }

    fn run(answers: &[(&'static str, AnswerTo)]) -> App {
        let mut app = app();
        answers_by(&mut app, answers);
        open(&mut app, "boat", serde_json::from_value(agent("omp")).unwrap());
        app
    }

    const BEGIN: (&str, AnswerTo) = ("boat_home_acp_begin", |_| Ok(Value::Null));
    const CONNECT: (&str, AnswerTo) = ("boat_home_connect", |_| Ok(json!("box")));

    #[test]
    fn a_sign_in_that_wants_a_terminal_gets_one_on_the_sandbox() {
        let app = run(&[
            CONNECT,
            BEGIN,
            ("acp_agents", |_| Ok(json!([agent("omp")]))),
            ("acp_agent_sign_in", |_| Ok(json!({ "command": "omp login" }))),
        ]);
        assert_eq!(at(&app).step, Step::Terminal);
        assert_eq!(at(&app).terminal.as_deref(), Some("box"));
    }

    #[test]
    fn an_agent_signed_in_already_needs_no_terminal() {
        let app = run(&[
            CONNECT,
            BEGIN,
            ("acp_agents", |_| Ok(json!([agent("/usr/bin/omp")]))),
            ("acp_agent_sign_in", |_| Ok(json!({ "command": null }))),
        ]);
        assert_eq!(at(&app).step, Step::Terminal);
        assert!(at(&app).terminal.is_none());
    }

    #[test]
    fn a_step_that_fails_stops_there() {
        let app = run(&[CONNECT, ("acp_agents", |_| Err(json!("no disk left")))]);
        assert_eq!(at(&app).step, Step::Adding);
        assert_eq!(at(&app).error, Some(failed("no disk left")));
    }

    #[test]
    fn a_sandbox_that_never_comes_up_is_said() {
        let mut app = app();
        servers(
            &app,
            json!([{ "id": "box", "name": "box", "on": true, "status": "disconnected", "cloud": true }]),
        );
        answers_by(
            &mut app,
            &[CONNECT, ("resume_boat", |_| Err(json!("its disk is gone")))],
        );
        open(&mut app, "boat", serde_json::from_value(agent("omp")).unwrap());
        assert_eq!(at(&app).step, Step::Waking);
        assert_eq!(at(&app).error, Some(failed("its disk is gone")));
    }

    /// `theirs` is what the sandbox holds of omp, and the answer is where the
    /// sign-in got to, with every agent handed over to it.
    fn carried(ours: Value, theirs: Vec<Value>) -> (App, Vec<Value>) {
        let mut app = app();
        let took = Arc::new(Mutex::new(Vec::new()));
        // This machine is asked for its agents first, then the sandbox.
        let lists = Mutex::new(VecDeque::from([vec![ours], theirs]));
        let given = took.clone();
        let cmds = [
            "boat_home_connect",
            "acp_agents",
            "acp_agent_adopt",
            "boat_home_acp_begin",
        ];
        app.answer_with(&cmds, move |cmd, args| {
            Ok(match cmd {
                "boat_home_connect" => json!("box"),
                "acp_agents" => json!(lists.lock().unwrap().pop_front()),
                "acp_agent_adopt" => {
                    given.lock().unwrap().push(args["agent"].clone());
                    args["agent"].clone()
                }
                _ => Value::Null,
            })
        });
        open(&mut app, "boat", serde_json::from_value(agent("omp")).unwrap());
        let took = took.lock().unwrap().clone();
        (app, took)
    }

    #[test]
    fn it_adopts_an_added_agent_the_machine_lacks_as_the_source_holds_it() {
        let mut omp = agent("omp");
        omp["later"] = json!("kept");
        let (_, took) = carried(omp.clone(), vec![]);
        assert_eq!(took, [omp]);
    }

    #[test]
    fn it_leaves_a_machine_that_already_has_it() {
        assert!(carried(agent("omp"), vec![agent("omp")]).1.is_empty());
        assert!(carried(agent("/usr/local/bin/omp"), vec![agent("omp")]).1.is_empty());
    }

    #[test]
    fn it_refuses_a_machine_whose_agent_of_that_id_is_another_one() {
        let mut other = agent("omp");
        other["args"] = json!(["--acp"]);
        let (app, took) = carried(agent("omp"), vec![other]);
        assert!(took.is_empty());
        let error = at(&app).error.as_ref().unwrap();
        assert!(error.text.contains("another agent"), "{}", error.text);
        assert_eq!(at(&app).step, Step::Adding);
    }

    #[test]
    fn done_saves_and_a_failure_leaves_the_terminals_step() {
        let mut app = run(&[
            CONNECT,
            BEGIN,
            ("acp_agents", |_| Ok(json!([agent("omp")]))),
            ("acp_agent_sign_in", |_| Ok(json!({ "command": "omp login" }))),
            ("boat_home_acp_finish", |_| Err(json!("nothing was written"))),
        ]);
        done(&mut app);
        assert_eq!(at(&app).step, Step::Terminal);
        assert!(at(&app).error.is_some());
        answers_by(&mut app, &[("boat_home_acp_finish", |_| Ok(json!({})))]);
        done(&mut app);
        assert!(app.part::<State>().unwrap().acp.is_none());
    }
}
