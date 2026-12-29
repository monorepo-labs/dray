//! The warning before a sandbox stops (`BoatWarnings.tsx` and its half of
//! `lib/boat.ts`). The cards are off, as they are in React; giving a busy
//! sandbox more time on its own is not.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::{AppHandle, Curve, Easing, El, Side, TextStyle, col, el, row, text};
use serde_json::{Value, json};
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Look, Size, Variant, alert};
use ui_base::store::time;
use ui_base::{App, error_text, fade, type_};

use crate::card::{EDGE, IN_FROM_BELOW, drained, entering, lifted};

/// Off while readers find them noisy; `true` brings the cards back.
pub const STOP_WARNINGS: bool = false;

const MINUTE: i64 = 60_000;
/// How long before a stop the warning comes, `servers.rs`'s `WARN`.
const WARN: i64 = 10 * MINUTE;
/// The last of it turns red.
const URGENT: i64 = 2 * MINUTE;
/// Extend's stepper: 30-minute steps, up to boat's 30-day cap.
const STEP: i64 = 30;
const MAX: i64 = 30 * 24 * 60;
/// What a sandbox about to stop mid-turn is given.
const AUTO: i64 = 30;
/// The rail button's popover.
const RAIL: &str = "boat/rail";

/// `text-lg leading-tight`, which only this card writes.
const CLOCK: TextStyle = type_::semibold(TextStyle {
    line_height: type_::line(18.0 * 1.25),
    ..TextStyle::new(18.0, 400.0)
});

/// A sandbox about to stop.
#[derive(Clone)]
struct Server {
    id: String,
    name: String,
    stops_at: String,
}

impl Server {
    /// Names one deadline, so an extend that runs out later warns again.
    fn deadline(&self) -> String {
        format!("{}:{}", self.id, self.stops_at)
    }
}

/// One card's stepper.
struct Extend {
    /// The deadline it was last up for. Dismissed there, the next card starts afresh.
    deadline: String,
    minutes: i64,
    busy: bool,
    failed: Option<String>,
}

#[derive(Default)]
struct State {
    stopping: Vec<Server>,
    extend: HashMap<String, Extend>,
    dismissed: HashSet<String>,
    /// Deadlines given time once already: a refusal is the reader's to see, not to retry.
    tried: HashSet<String>,
    auto_failed: HashMap<String, String>,
    /// The one-time card offering to do it alone.
    offer: bool,
    /// The clock the cards count from, moved each second while one is up.
    now: Option<i64>,
    ticking: bool,
}

/// The server a path is on, or `None` for this one's own.
pub(crate) fn server_of(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("dray://")?;
    Some(rest.split_once('/').map_or(rest, |(server, _)| server))
}

/// `ade.boat`, whose keys Settings writes too.
fn pref(app: &App, key: &str) -> Option<Value> {
    app.prefs.get("ade.boat")?.get(key).cloned()
}

fn set_prefs(app: &mut App, change: Value) {
    let mut prefs = json!({ "minutes": 120, "auto": false, "offered": false });
    let held = app.prefs.get("ade.boat").cloned();
    for from in [held, Some(change)] {
        if let (Some(prefs), Some(Value::Object(from))) = (prefs.as_object_mut(), from) {
            prefs.extend(from);
        }
    }
    app.prefs.set("ade.boat", prefs);
}

fn auto(app: &App) -> bool {
    pref(app, "auto") == Some(Value::Bool(true))
}

/// Takes the server list as the app now has it.
pub(crate) fn servers_changed(app: &mut App, servers: &Value) {
    let text = |v: &Value| v.as_str().map(str::to_string);
    let stopping = servers.as_array().into_iter().flatten().filter_map(|s| {
        let boat = Some(&s["boat"]).filter(|b| b["warning"] == true)?;
        Some(Server {
            id: text(&s["id"])?,
            name: text(&s["name"])?,
            stops_at: text(&boat["stopsAt"])?,
        })
    });
    let stopping: Vec<_> = stopping.collect();
    let minutes = pref(app, "minutes").and_then(|m| m.as_i64()).unwrap_or(120);
    let state = app.part_mut::<State>();
    let dismissed = &state.dismissed;
    let up = |id: &String| stopping.iter().any(|s| s.id == *id);
    state
        .extend
        .retain(|id, form| up(id) && !dismissed.contains(&form.deadline));
    for server in &stopping {
        let form = state.extend.entry(server.id.clone()).or_insert_with(|| Extend {
            deadline: String::new(),
            minutes,
            busy: false,
            failed: None,
        });
        form.deadline = server.deadline();
    }
    let idle = !state.ticking && !stopping.is_empty();
    state.stopping = stopping;
    if STOP_WARNINGS
        && idle
        && let Some(handle) = app.handle()
    {
        app.part_mut::<State>().ticking = true;
        std::thread::spawn(move || tick(&handle));
    }
}

/// Moves the cards' clock each second, for as long as there is one to move.
fn tick(handle: &AppHandle<App>) {
    let (send, up) = std::sync::mpsc::channel();
    loop {
        let send = send.clone();
        handle.update(move |app, _| {
            let state = app.part_mut::<State>();
            state.now = (!state.stopping.is_empty()).then(time::now_millis);
            state.ticking = state.now.is_some();
            let _ = send.send(state.ticking);
        });
        if up.recv() != Ok(true) {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Whether a turn or a background task runs on `server`.
fn busy(app: &App, server: &str) -> bool {
    let store = &app.store;
    let sessions = store.sessions.iter().chain(store.settled.iter().flatten());
    sessions
        .filter(|i| server_of(&i.cwd).unwrap_or("local") == server)
        .any(|i| store.status(i) == SessionStatus::InProgress || store.tasks.contains_key(&i.session_id))
}

/// Gives a sandbox about to stop more time while work runs on it, if the reader
/// turned that on. At the warning, not the last second: boat's timer is read
/// once a minute, and the reader then never sees a card for it.
pub(crate) fn auto_extend(app: &mut App) {
    if !auto(app) {
        return;
    }
    let stopping = app.part::<State>().map(|s| s.stopping.clone()).unwrap_or_default();
    for server in stopping {
        let deadline = server.deadline();
        if app.part_mut::<State>().tried.contains(&deadline) || !busy(app, &server.id) {
            continue;
        }
        app.part_mut::<State>().tried.insert(deadline.clone());
        let args = json!({ "id": server.id, "minutes": AUTO });
        app.call("extend_boat", args, move |app, reply, _| {
            if let Err(e) = reply {
                app.part_mut::<State>().auto_failed.insert(deadline, error_text(&e));
            }
        });
    }
}

/// Extend, pressed: the length on its stepper from now, kept as the next one's start.
pub fn extend(app: &mut App, server: &str) {
    let Some(form) = app.part_mut::<State>().extend.get_mut(server) else {
        return;
    };
    form.busy = true;
    let minutes = form.minutes;
    set_prefs(app, json!({ "minutes": minutes }));
    let id = server.to_string();
    app.call(
        "extend_boat",
        json!({ "id": id, "minutes": minutes }),
        move |app, reply, _| {
            let offered = pref(app, "offered") == Some(Value::Bool(true));
            let state = app.part_mut::<State>();
            // Asked once, when the reader has just learned what running out costs.
            state.offer |= reply.is_ok() && !offered;
            if let Some(form) = state.extend.get_mut(&id) {
                form.busy = false;
                if let Err(e) = reply {
                    form.failed = Some(error_text(&e));
                }
            }
        },
    );
}

fn answer_offer(app: &mut App, change: Value) {
    set_prefs(app, change);
    app.part_mut::<State>().offer = false;
    auto_extend(app);
}

fn step(app: &mut App, server: &str, by: i64) {
    if let Some(form) = app.part_mut::<State>().extend.get_mut(server) {
        form.minutes = (form.minutes + by).clamp(STEP, MAX);
    }
}

/// The sandboxes with a card to draw: not one dismissed, nor one being given
/// time on its own, unless that was refused.
fn warned<'a>(app: &App, state: &'a State) -> Vec<&'a Server> {
    let auto = auto(app);
    let handled = |s: &Server| auto && busy(app, &s.id) && !state.auto_failed.contains_key(&s.deadline());
    let up = |s: &&Server| !handled(s) && !state.dismissed.contains(&s.deadline());
    state.stopping.iter().filter(up).collect()
}

/// "2h", "2h 30m", "30m".
fn duration_label(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

/// "03:12" left before `stops_at`.
fn countdown(stops_at: &str, now: i64) -> String {
    let seconds = (time::millis(stops_at) - now).max(0) / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn digits(label: String) -> El {
    text(label).font_features([(*b"tnum", 1)])
}

/// Every card, sized to the default sidebar less its rows' inset.
fn stack(app: &App) -> Option<El> {
    let state = app.part::<State>()?;
    let up = warned(app, state);
    if up.is_empty() && !state.offer {
        return None;
    }
    let offer = state.offer.then(|| offer(app));
    let cards = up.into_iter().map(|s| warning(app, state, s));
    Some(
        col()
            .key("boat")
            .instant_changes()
            .w(224.0)
            .gap(8.0)
            .children(offer)
            .children(cards),
    )
}

/// The cards at the sidebar's foot. On the icon rail they would cover the
/// chat, so there [`rail`] stands in for them.
pub fn cards(app: &App) -> Option<El> {
    app.sidebar_width()?;
    Some(stack(app)?.pin(Some(8.0), None, None, Some(8.0)))
}

/// The rail's button: the soonest stop, counting down, which opens the cards beside it.
pub fn rail(app: &App) -> Option<El> {
    let cards = stack(app)?;
    let state = app.part::<State>()?;
    let up = warned(app, state);
    let look = app.look();
    let soonest = up.iter().map(|s| &s.stops_at).min();
    let label = match (up.as_slice(), soonest) {
        (_, None) => "Auto-extend".to_string(),
        ([one], _) => format!("{} stopping soon", one.name),
        (many, _) => format!("{} sandboxes stopping soon", many.len()),
    };
    let button = Button::new(RAIL).name(&label).variant(Variant::Ghost).size(Size::Sm);
    let button = match soonest {
        Some(at) => {
            let now = state.now.unwrap_or(app.now);
            let ink = if time::millis(at) - now <= URGENT {
                look.c.destructive
            } else {
                look.c.accent_command
            };
            let clock = digits(countdown(at, now)).font(type_::semibold(type_::TINY));
            button.trailing(clock.color(ink))
        }
        None => button.trailing(rune::icon(&lucide::TIMER, 16.0).color(look.c.accent_command)),
    };
    if app.menu(RAIL).is_some() {
        app.float(|layer| {
            let close = |app: &mut App| app.menu = None;
            layer.push(cards.modal(true, close).focus_return(RAIL).anchored_fit(
                RAIL,
                Side::Right,
                rune::Align::End,
                8.0,
            ));
        });
    }
    let open = |app: &mut App| match app.menu(RAIL) {
        Some(_) => app.menu = None,
        None => app.open_menu(RAIL, At::Key(RAIL.into(), Side::Right)),
    };
    let button = button.build(look).w(40.0).px(0.0).on_press(open);
    Some(button.help(label).help_side(Side::Right))
}

fn frame(app: &App, key: String) -> El {
    let look = app.look();
    // A click on the card is not one on the sidebar beneath it.
    let card = alert(look, col()).key(key).gap(8.0).on_hover(|_: &mut App| {});
    let card = card.py(10.0 + EDGE).pr(10.0 + EDGE).pl(12.0 + EDGE);
    entering(app, lifted(look, card), IN_FROM_BELOW)
}

fn warning(app: &App, state: &State, server: &Server) -> El {
    let look = app.look();
    let c = &look.c;
    let left = time::millis(&server.stops_at) - state.now.unwrap_or(app.now);
    let urgent = left <= URGENT;
    let muted = |s: &str| text(s.to_string()).font(type_::UI).color(c.muted_foreground);
    let deadline = server.deadline();
    let name = row()
        .min_w(0.0)
        .gap(4.0)
        .child(muted(&server.name).truncate().min_w(0.0).shrink().help(&server.name))
        .child(muted("stops in"));
    let clock = digits(countdown(&server.stops_at, state.now.unwrap_or(app.now))).font(CLOCK);
    let ink = look.var("--popover-foreground");
    let clock = clock.color(if urgent { c.destructive } else { ink });
    let dismissed = deadline.clone();
    let cross = Button::new("dismiss")
        .name(format!("Dismiss {}'s warning", server.name))
        .icon(&lucide::X)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .muted()
        .build(look)
        .mt(-2.0)
        .mr(-2.0)
        .on_press(move |app: &mut App| {
            app.part_mut::<State>().dismissed.insert(dismissed.clone());
        });
    let head = row()
        .min_w(0.0)
        .items_start()
        .gap(8.0)
        .child(col().min_w(0.0).grow(1.0).child(name).child(clock))
        .child(cross);

    let form = &state.extend[&server.id];
    let failed = form.failed.as_ref().or_else(|| state.auto_failed.get(&deadline));
    let failed = failed.map(|why| text(why.clone()).font(type_::UI).color(c.destructive).wrap());
    let share = (left as f32 / WARN as f32).clamp(0.0, 1.0);
    let bar = el()
        .fill(fade(if urgent { c.destructive } else { c.accent_command }, 0.7))
        .animated_changes()
        .scale_xy(share, 1.0)
        .scale_motion(Curve::tween(1.0, Easing::LINEAR));
    frame(app, format!("boat/{}", server.id))
        .child(head)
        .children(failed)
        .child(stepper(look, form, &server.id))
        .child(drained(bar))
}

/// Extend by a length stepped in 30 minutes, then pressed: one control.
fn stepper(look: &Look, form: &Extend, server: &str) -> El {
    let turn = |name: &str, glyph, by: i64, stop: bool| {
        let server = server.to_string();
        Button::new(name)
            .name(name)
            .icon(glyph)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .disabled(form.busy || stop)
            .build(look)
            .on_press(move |app: &mut App| step(app, &server, by))
    };
    let minutes = digits(duration_label(form.minutes)).font(type_::medium(type_::UI));
    let minutes = minutes.color(look.var("--popover-foreground"));
    let id = server.to_string();
    let press = Button::new("extend")
        .label(if form.busy { "Extending…" } else { "Extend" })
        .disabled(form.busy);
    let press = press
        .size(Size::Xs)
        .build(look)
        .on_press(move |app: &mut App| extend(app, &id));
    row()
        .items_center()
        .gap(2.0)
        .child(turn("Less time", &lucide::MINUS, -STEP, form.minutes <= STEP))
        .child(row().min_w(36.0).justify_center().child(minutes))
        .child(turn("More time", &lucide::PLUS, STEP, form.minutes >= MAX))
        .child(el().grow(1.0))
        .child(press)
}

/// Shown once, after the reader's first Extend.
fn offer(app: &App) -> El {
    let look = app.look();
    let question = format!("Add {AUTO} minutes on its own when a sandbox is about to stop mid-task?");
    let question = text(question)
        .font(type_::UI)
        .color(look.var("--popover-foreground"))
        .wrap();
    let no = Button::new("no").label("Not now").variant(Variant::Ghost).muted();
    let no = no
        .size(Size::Xs)
        .build(look)
        .on_press(|app: &mut App| answer_offer(app, json!({ "offered": true })));
    let yes = Button::new("yes")
        .label("Turn on")
        .size(Size::Xs)
        .build(look)
        .on_press(|app: &mut App| answer_offer(app, json!({ "auto": true, "offered": true })));
    frame(app, "boat/offer".into())
        .child(question)
        .child(row().items_center().gap(4.0).child(no).child(yes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::fixture;

    fn app(auto: bool, answers: &[(&str, Value)]) -> App {
        let mut app = App::with_parts(&[&crate::Notices]);
        app.answers(answers);
        fixture::world(&mut app);
        app.prefs.set("ade.boat", json!({ "auto": auto }));
        for i in &mut app.store.sessions {
            i.cwd = format!("dray://box{}", i.cwd);
        }
        app
    }

    fn stopping(app: &mut App, at: &str) {
        let boat = json!({ "phase": "running", "stopsAt": at, "warning": true });
        servers_changed(
            app,
            &json!([{ "id": "box", "name": "boat-dray", "boat": boat }, { "id": "vps", "name": "vps" }]),
        );
        auto_extend(app);
    }

    fn state(app: &mut App) -> &mut State {
        app.part_mut::<State>()
    }

    #[test]
    fn labels_read_as_the_island_writes_them() {
        assert_eq!([30, 120, 150].map(duration_label), ["30m", "2h", "2h 30m"]);
        assert_eq!(countdown("2026-01-01T12:03:12Z", fixture::NOW), "03:12");
        assert_eq!(countdown("2026-01-01T11:00:00Z", fixture::NOW), "00:00");
        assert_eq!(server_of("dray://box/root/x"), Some("box"));
        assert_eq!(server_of("/root/x"), None);
    }

    #[test]
    fn a_busy_sandbox_is_given_time_once_a_deadline_and_a_refusal_brings_its_card() {
        let mut app = app(true, &[]);
        stopping(&mut app, "2026-01-01T12:09:00Z");
        assert_eq!(state(&mut app).auto_failed.len(), 1);
        state(&mut app).auto_failed.clear();
        stopping(&mut app, "2026-01-01T12:09:00Z");
        assert!(state(&mut app).auto_failed.is_empty(), "tried twice");
        assert!(stack(&app).is_none());
        stopping(&mut app, "2026-01-01T14:09:00Z");
        assert_eq!(state(&mut app).auto_failed.len(), 1);
        assert!(stack(&app).is_some());
    }

    #[test]
    fn an_idle_one_is_left_to_the_reader() {
        let mut app = app(true, &[("extend_boat", Value::Null)]);
        app.store.sessions.retain(|i| i.status != SessionStatus::InProgress);
        stopping(&mut app, "2026-01-01T12:09:00Z");
        assert!(state(&mut app).tried.is_empty());
        assert!(stack(&app).is_some());
    }

    #[test]
    fn the_first_extend_keeps_its_length_and_offers_to_do_it_alone() {
        let mut app = app(false, &[("extend_boat", Value::Null)]);
        stopping(&mut app, "2026-01-01T12:09:00Z");
        step(&mut app, "box", STEP);
        extend(&mut app, "box");
        assert_eq!(pref(&app, "minutes"), Some(json!(150)));
        step(&mut app, "box", STEP);
        stopping(&mut app, "2026-01-01T14:39:00Z");
        assert_eq!(state(&mut app).extend["box"].minutes, 180, "the same card, moved on");
        state(&mut app).dismissed.insert("box:2026-01-01T14:39:00Z".into());
        stopping(&mut app, "2026-01-01T16:39:00Z");
        assert_eq!(
            state(&mut app).extend["box"].minutes,
            150,
            "a card after a dismissed one"
        );
        assert!(state(&mut app).offer);
        answer_offer(&mut app, json!({ "auto": true, "offered": true }));
        assert!(auto(&app) && !state(&mut app).offer);
        extend(&mut app, "box");
        assert!(!state(&mut app).offer);
    }

    #[test]
    fn the_stepper_stops_at_both_ends() {
        let mut app = app(false, &[]);
        stopping(&mut app, "2026-01-01T12:09:00Z");
        step(&mut app, "box", -10 * MAX);
        assert_eq!(state(&mut app).extend["box"].minutes, STEP);
        step(&mut app, "box", 10 * MAX);
        assert_eq!(state(&mut app).extend["box"].minutes, MAX);
    }
}
