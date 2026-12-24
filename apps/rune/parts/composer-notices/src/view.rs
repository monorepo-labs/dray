//! The seven notices, each off its own React component.

use rune::{Cursor, El, Icon, Side, Span, Tx, col, el, icon, rich, row, text};
use serde_json::json;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::harness::acp_agent::auth::AuthMethod;
use ui_base::icons::{hero, lucide};
use ui_base::kit::{Button, Look, Size, Variant, focus_ring};
use ui_base::store::{Agent, time};
use ui_base::{Action, App, faces, fade, radius, shell::COLUMN, type_};

use crate::away::{Server, Step};
use crate::choose::{Notice, signs_in_here};
use crate::handlers::{self as on, TERMINAL};
use crate::{Notices, choose};

/// `CloudSetupNotice` draws its own.
static MACHINE: Icon = Icon::svg(
    "cloud-setup",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="4" width="18" height="16" rx="3"></rect><path d="M3 9h18"></path><circle cx="12" cy="14.5" r="1.4" fill="currentColor" stroke="none"></circle></svg>"##,
);

/// The notice in the composer's own column, with the room it keeps under it.
pub fn draw(app: &App, session: Option<&str>, notice: Notice) -> El {
    // Any closer and hovering the orb would open the handoff row over it,
    // whose hover reaches 28px above the composer.
    let below = match notice {
        Notice::AutoContinue { .. } => 28.0,
        _ => 8.0,
    };
    let body = body(app, session, notice);
    row()
        .w_full()
        .justify_center()
        .px(16.0)
        .pb(below)
        .child(col().w_full().min_w(0.0).max_w(COLUMN).child(body))
}

fn body(app: &App, session: Option<&str>, notice: Notice) -> El {
    let look = app.look();
    match notice {
        Notice::ServerOffline(server) => offline(app, server),
        Notice::AgentMissing(agent) => missing(app, agent),
        Notice::LoginExpired { agent, turn, cwd } => login(app, agent, turn, cwd),
        Notice::CloudFailed(message) => cloud_failed(look, message),
        Notice::Placing(step, provider) => placing(look, step, provider),
        Notice::CloudUnbuilt(slug) => unbuilt(look, slug),
        Notice::Asleep(server) => asleep(look, server),
        Notice::AcpSignIn { agent, turn, key } => acp(app, agent, session.map(str::to_string), turn, key),
        Notice::Moving(harness) => moving(app, harness),
        Notice::AutoContinue { at, off } => auto_continue(app, session.unwrap_or_default().into(), at, off),
    }
}

fn button(key: &str, label: &str, variant: Variant) -> Button {
    Button::new(format!("composer-notice/{key}"))
        .label(label)
        .variant(variant)
        .size(Size::Sm)
}

/// The words on one line, as HTML runs a server's line breaks together.
fn flat(words: &str) -> String {
    let parts = words.split([' ', '\n', '\r', '\t']);
    parts.filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The line, cut short where it doesn't fit.
fn line(look: &Look, words: impl Into<String>) -> El {
    text(flat(&words.into()))
        .font(type_::UI)
        .color(look.c.foreground)
        .truncate()
        .min_w(0.0)
}

/// A state, then what it means in muted ink: one text, so one ellipsis ends both.
fn state(look: &Look, title: &str, detail: Option<&str>) -> El {
    let Some(detail) = detail else {
        return line(look, title).grow(1.0);
    };
    let title = flat(title);
    let words = format!("{title} · {}", flat(detail));
    let muted = Span::new(title.len(), words.len()).color(look.c.muted_foreground);
    rich(words, vec![muted])
        .font(type_::UI)
        .color(look.c.foreground)
        .truncate()
        .min_w(0.0)
        .grow(1.0)
}

/// A state's row: as tall as a button, so it holds still as buttons come and go.
fn bare(mark: El, words: El) -> El {
    row()
        .w_full()
        .min_h(28.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(row().size(20.0, 20.0).center().child(mark))
        .child(words)
}

/// A cure's row: a boundary with no fill, since nothing has landed in it.
fn boxed(look: &Look) -> El {
    // React's border takes a pixel of its own.
    row()
        .w_full()
        .px(13.0)
        .py(9.0)
        .gap(12.0)
        .items_center()
        .radius(radius::XL)
        .border(1.0, fade(look.c.border, 0.6))
}

fn glyph(look: &Look, i: &'static Icon) -> El {
    icon(i, 14.0).color(look.c.muted_foreground)
}

fn orb(look: &Look, label: &str) -> El {
    faces::Orb::new(faces::OrbState::Working).label(label).el(look)
}

fn offline(app: &App, server: Server) -> El {
    let look = app.look();
    let away = &app.part::<Notices>().map(|n| n.away.offline).unwrap_or_default();
    let mark = if server.connecting() {
        orb(look, "Reconnecting")
    } else {
        glyph(look, &hero::SIGNAL_SLASH)
    };
    let e = bare(mark, state(look, &server.subject(*away), server.reason(*away)));
    if server.connecting() {
        return e;
    }
    let label = if server.on { "Try again" } else { "Turn on" };
    let id = server.id;
    e.child(
        button("reach", label, Variant::Secondary)
            .build(look)
            .on_press(move |app: &mut App| on::ask(app, "set_server_on", json!({ "id": id, "on": true }))),
    )
}

fn asleep(look: &Look, server: Server) -> El {
    if server.waking() {
        let title = format!("Resuming {}", server.name);
        let detail = "This can take a few minutes. Messages go when it's back.";
        return bare(orb(look, "Resuming"), state(look, &title, Some(detail)));
    }
    let note = server.boat.as_ref().and_then(|b| b.note.as_deref());
    let title = format!("{} is stopped", server.name);
    let words = state(look, &title, Some(note.unwrap_or("Sending a message resumes it.")));
    let id = server.id;
    bare(glyph(look, &hero::MOON), words).child(button("resume", "Resume", Variant::Secondary).build(look).on_press(
        move |app: &mut App, tx: &mut Tx| {
            on::ask(app, "resume_boat", json!({ "id": id }));
            on::submit(app, tx);
        },
    ))
}

fn missing(app: &App, agent: Agent) -> El {
    let look = app.look();
    let e = boxed(look).child(line(look, agent.reason).grow(1.0));
    // No guide means installing is not the cure, so nothing offers to.
    let Some(guide) = agent.docs_url else { return e };
    let copied = app.part::<Notices>().is_some_and(|n| n.shown.copied);
    let copy = agent.install_command.map(|command| {
        copy_button(copied, Variant::Secondary)
            .build(look)
            .on_press(move |_: &mut App, tx: &mut Tx| on::copy_install(tx, command.clone()))
    });
    let guide = button("guide", "Install guide", Variant::Ghost)
        .build(look)
        .on_press(move |_: &mut App, tx: &mut Tx| on::open_guide(tx, &guide));
    e.child(row().gap(6.0).items_center().children(copy).child(guide))
}

fn copy_button(copied: bool, variant: Variant) -> Button {
    let (label, glyph) = if copied {
        ("Copied", &lucide::CHECK)
    } else {
        ("Copy command", &lucide::COPY)
    };
    button("copy", label, variant).icon(glyph)
}

/// The cure's own button, wearing the last failure in red with its tooltip held open.
fn cure(look: &Look, label: &str, mark: &'static Icon, help: String, error: Option<&String>, busy: bool) -> El {
    let b = button("cure", label, Variant::Secondary).disabled(busy);
    let b = match error {
        Some(_) => b.icon(&lucide::TRIANGLE_ALERT).ink(look.c.destructive),
        None => b.icon(mark),
    };
    b.build(look)
        .help(flat(error.unwrap_or(&help)))
        .help_side(Side::Bottom)
        .help_open(error.is_some())
}

fn login(app: &App, agent: Agent, turn: String, cwd: String) -> El {
    let look = app.look();
    let held = app.part::<Notices>();
    let here = held.is_some_and(|n| signs_in_here(&n.away, agent.harness));
    let mut words = col()
        .min_w(0.0)
        .child(line(look, format!("{} isn’t logged in", agent.label)));
    // Under the line rather than in the tooltip: pi's command opens a TUI,
    // where a reader who never hovered would not know to type `/login`.
    if let Some(hint) = agent.login_hint {
        words = words.child(line(look, hint).color(look.c.muted_foreground));
    }
    let copy = (!here).then(|| {
        let (command, turn) = (agent.login_command.clone(), turn.clone());
        copy_button(held.is_some_and(|n| n.shown.copied), Variant::Ghost)
            .build(look)
            .on_press(move |_: &mut App, tx: &mut Tx| on::copy_login(tx, command.clone(), turn.clone()))
    });
    let help = format!("Runs {} in {TERMINAL}", agent.login_command);
    let error = held.and_then(|n| n.shown.login_error.as_ref());
    let harness = agent.harness;
    let log_in = cure(look, "Log in", &lucide::SQUARE_TERMINAL, help, error, false)
        .on_press(move |app: &mut App| on::log_in(app, harness, cwd.clone(), turn.clone()));
    boxed(look)
        .child(keyed(look, words))
        .child(row().gap(6.0).items_center().children(copy).child(log_in))
}

/// A key and what it says, closer to each other than to the buttons.
fn keyed(look: &Look, words: El) -> El {
    row()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(glyph(look, &lucide::KEY_ROUND))
        .child(words)
}

/// The way in Dray runs: the terminal one where there is one, else the first.
pub fn method(agent: &Agent) -> Option<&AuthMethod> {
    let methods = &agent.acp.as_ref()?.sign_in;
    methods.iter().find(|m| m.kind == "terminal").or(methods.first())
}

fn acp(app: &App, agent: Agent, session: Option<String>, turn: Option<String>, key: Option<String>) -> El {
    let look = app.look();
    let words = line(look, format!("{} isn’t signed in", agent.label));
    let e = boxed(look).child(keyed(look, words));
    let Some(method) = method(&agent) else {
        return e.child(
            button("dismiss", "Dismiss", Variant::Ghost)
                .build(look)
                .on_press(move |app: &mut App| on::acp_handled(app, turn.clone(), key.clone())),
        );
    };
    let mark = match method.kind.as_str() {
        "terminal" => &lucide::SQUARE_TERMINAL,
        _ => &lucide::LOG_IN,
    };
    let held = app.part::<Notices>();
    let error = held.and_then(|n| n.shown.acp_error.as_ref());
    let busy = held.is_some_and(|n| n.shown.acp_busy);
    let sign_in = cure(look, "Sign in", mark, method.name.clone(), error, busy);
    e.child(sign_in.on_press(move |app: &mut App| {
        on::acp_sign_in(app, &agent, session.clone(), turn.clone(), key.clone());
    }))
}

fn placing(look: &Look, step: Step, provider: Option<String>) -> El {
    let machine = format!("{} machine", provider.as_deref().unwrap_or("cloud"));
    let (title, detail) = match step {
        Step::Starting => (
            format!("Starting a {machine}"),
            "This can take a minute. The task goes when it's up.",
        ),
        Step::Cloning => (
            format!("Cloning onto its {machine}"),
            "The task goes once the clone lands.",
        ),
    };
    bare(orb(look, &title), state(look, &title, Some(detail)))
}

fn cloud_failed(look: &Look, message: String) -> El {
    let red = look.c.destructive;
    let words = text(flat(&message)).font(type_::UI).color(red).wrap().wrap_anywhere();
    let retry = button("retry", "Retry", Variant::Secondary)
        .build(look)
        .on_press(on::retry);
    let cross = row()
        .key("composer-notice/dismiss")
        .role("button")
        .label("Dismiss")
        .padding(2.0)
        .mt(6.0)
        .radius(4.0)
        .cursor(Cursor::Pointer)
        .hover_group()
        .child(icon(&lucide::X, 14.0).color(red).group_opacity(0.7, 1.0))
        .on_press(on::dismiss_failure);
    row()
        .w_full()
        .min_h(28.0)
        .px(4.0)
        .gap(8.0)
        .items_start()
        .child(col().grow(1.0).min_w(0.0).py(4.0).child(words))
        .child(retry)
        .child(focus_ring(look, cross))
}

fn unbuilt(look: &Look, slug: String) -> El {
    let project = slug.split('/').nth(1).unwrap_or(&slug).to_string();
    let bare_start = button("start-anyway", "Start anyway", Variant::Ghost)
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| on::start_anyway(app, slug.clone(), tx));
    let set_up = button("set-up", "Set up", Variant::Default)
        .build(look)
        .on_press(|app: &mut App, tx: &mut Tx| {
            // First, while the page it sends from is still up.
            on::submit(app, tx);
            app.act(Action::OpenSettings("cloud"), tx);
        });
    bare(
        glyph(look, &MACHINE),
        state(look, &project, Some("not set up for Cloud")),
    )
    .child(bare_start)
    .child(set_up)
}

fn moving(app: &App, harness: Harness) -> El {
    let look = app.look();
    let agents = app.store.agents.iter().flatten();
    let label = if choose::is_acp(harness) {
        let named = agents.into_iter().find(|a| a.harness == harness);
        let id = || harness.wire_name().trim_start_matches("acp:").to_string();
        named.map_or_else(id, |a| a.label.clone())
    } else {
        harness.label().to_string()
    };
    let words = text(format!("Your next message goes to {label}"))
        .font(type_::medium(type_::UI))
        .color(look.c.foreground)
        .truncate()
        .min_w(0.0)
        .grow(1.0);
    row()
        .w_full()
        .min_h(28.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        // The agent's own mark goes here once `ui_icons` has them.
        .child(el().size(14.0, 14.0))
        .child(words)
}

fn auto_continue(app: &App, session: String, at: String, off: bool) -> El {
    let look = app.look();
    let toggle = move |app: &mut App, tx: &mut Tx| {
        app.send("set_auto_continue", json!({ "sessionId": session, "on": off }));
        on::submit(app, tx);
    };
    let e = row().w_full().px(12.0).items_center();
    if off {
        let resume = button("continue", "Continue when limit resets", Variant::Ghost)
            .icon(&lucide::PLAY)
            .build(look);
        // Its glyph starts where the composer's text does.
        return e.child(resume.ml(-10.0).on_press(toggle));
    }
    let words = format!("Continues automatically at {}", time::reset(&at, app.now));
    let said = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(faces::orb(look, 20.0).a11y_hidden())
        .child(line(look, words));
    e.gap(12.0)
        .child(said)
        .child(button("cancel", "Cancel", Variant::Ghost).build(look).on_press(toggle))
}
