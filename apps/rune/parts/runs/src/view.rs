//! A subagent's conversation as a tab (`SubagentView.tsx`): the brief it was
//! given, then everything it did.

use std::borrow::Cow;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use rune::{El, GrowthSpec, LiveRegion, ScrollSpec, Transition, col, el, row, text};
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
use ui_base::dray_core::harness::Harness;
use ui_base::turns::{Event, Run, Transcript, draws_row, tools};
use ui_base::{App, Place, Reply, View, error_text, faces, json, kit, shell::COLUMN, type_};

use crate::{State, event};

/// An fx child's saved conversation, for the tab on screen. fx streams nothing
/// of a child's work and saves a turn only once it ends, so it is read back.
#[derive(Default)]
pub struct Saved {
    run: String,
    held: Option<Rc<Transcript>>,
    events: Vec<Event>,
    error: Option<String>,
    /// The newest read's number: an older one landing late is dropped.
    asked: u64,
}

/// What a subagent's tab draws.
pub struct Conversation {
    pub events: Vec<Event>,
    /// Its name in fx, which its conversation is read back by. `None` elsewhere.
    pub agent: Option<String>,
}

impl Conversation {
    /// `report` is what the spawning call came back with, `saved` what fx had
    /// of the child, where that is known.
    pub fn of(run: &Run, report: Option<&str>, saved: Option<&[Event]>) -> Conversation {
        let nested = run
            .spawn
            .as_ref()
            .and_then(event::input)
            .and_then(tools::subagent_brief);
        let prompt = || {
            Some(
                run.spawn.as_ref().and_then(event::input)?["prompt"]
                    .as_str()?
                    .to_string(),
            )
        };
        let spawned_by = |h| run.spawn.as_ref().is_some_and(|e| e.harness == h);
        let agent = nested.as_ref().and_then(|b| b.agent.clone());
        let agent = agent.filter(|a| !a.is_empty() && spawned_by(Harness::Fx));
        let work = if agent.is_some() {
            saved.unwrap_or_default()
        } else {
            &run.events
        };
        let mut events: Vec<Event> = work.iter().map(handback).collect();
        // OpenCode streams nothing of the child's either: its report is the answer.
        if let (Some(spawn), Some(report)) = (&run.spawn, report.filter(|r| !r.is_empty()))
            && spawned_by(Harness::OpenCode)
            && run.done
        {
            events.push(said(spawn, format!("{}:report", spawn.id), report));
        }
        // Claude Code logs the brief as the child's first message and fx saves
        // it, so it is drawn here only until one of those is there to draw it.
        let told = events.iter().any(|e| matches!(e.payload, P::UserMessage { .. }));
        let brief = nested
            .map(|b| b.task)
            .or_else(prompt)
            .filter(|b| !b.is_empty() && !told);
        if let (Some(brief), Some(spawn)) = (brief, &run.spawn) {
            events.insert(0, asked(spawn, &brief));
        }
        events.retain(draws_row);
        Conversation { events, agent }
    }
}

/// A Claude Code subagent answers through a `SubagentHandback` call, whose
/// message is the one thing the tab is opened for: it reads as the reply it is.
fn handback(event: &Event) -> Event {
    match &event.payload {
        P::ToolCallStarted { name, input, .. } if name == "SubagentHandback" => match input["message"].as_str() {
            Some(message) => said(event, event.id.clone(), message),
            None => event.clone(),
        },
        _ => event.clone(),
    }
}

fn said(from: &Event, id: String, text: &str) -> Event {
    Arc::new(AgentEvent {
        id,
        payload: P::AssistantText {
            block: None,
            text: text.into(),
        },
        ..AgentEvent::clone(from)
    })
}

fn asked(spawn: &Event, brief: &str) -> Event {
    let payload = json!({ "type": "user_message", "text": brief });
    Arc::new(AgentEvent {
        id: format!("{}:brief", spawn.id),
        payload: serde_json::from_value(payload).expect("every other field has a default"),
        ..AgentEvent::clone(spawn)
    })
}

/// The lit run's tab. The chat where none is lit, and nothing where the
/// transcript that held it is being read again.
pub fn draw(app: &App, session: &str) -> El {
    let Some(tab) = app.runs.lit(session) else {
        return app.draw(Place::View(View::Chat, session)).unwrap_or_else(el);
    };
    let Some(transcript) = app.transcript(session) else {
        return el();
    };
    let Some(run) = transcript.run(&tab.id) else {
        return el();
    };
    let report = transcript.result(&run.id).map(|r| r.text.clone());
    let saved = app.part::<State>().map(|s| &s.fx).filter(|s| s.run == run.id);
    let held = saved.and_then(|s| s.held.clone());
    let talk = Conversation::of(
        run,
        report.as_deref(),
        held.as_ref().map(|_| saved.unwrap().events.as_slice()),
    );
    let error = saved.and_then(|s| s.error.clone()).filter(|_| talk.agent.is_some());
    let foot = if run.done {
        error.map(Foot::Failed)
    } else {
        Some(Foot::Working(run.status.clone()))
    };

    // Read as the tab opens, and again when the call's result moves: that is
    // fx's report landing, and with it the child's saved turn.
    let read = talk.agent.map(|agent| {
        let (session, run) = (session.to_string(), run.id.clone());
        el().key(format!("read/{}", report.unwrap_or_default()))
            .absolute(0.0, 0.0)
            .size(0.0, 0.0)
            .on_mount(move |app: &mut App, _| read(app, &session, &run, &agent))
    });
    col()
        .key(format!("run/{session}/{}", run.id))
        .w_full()
        .h_full()
        .min_h(0.0)
        .transition(Transition::none())
        .instant_changes()
        .child(scroller(session, talk.events, held.unwrap_or(transcript), foot))
        .children(read)
}

/// What follows the last event.
#[derive(Clone)]
enum Foot {
    Working(Option<String>),
    Failed(String),
}

fn scroller(session: &str, events: Vec<Event>, results: Rc<Transcript>, foot: Option<Foot>) -> El {
    let events = Rc::new(events);
    let (keys, session) = (events.clone(), session.to_string());
    let rows = events.len() + foot.is_some() as usize;
    // One selection, as the transcript's rows are.
    let list = col()
        .key("rows")
        .w_full()
        .growth(GrowthSpec::default())
        .selection_group(true)
        .virtual_selection_skip_eager(true);
    let list = ui_markdown::copies_whole(list);
    let list = list.virtual_rows(
        rows,
        80.0,
        move |_: &App, i| keys.get(i).map_or(Cow::Borrowed("foot"), |e| Cow::Owned(e.id.clone())),
        move |app: &App, i| {
            let drawn = match (events.get(i), &foot) {
                (Some(e), _) => event::draw(app, &session, &results, e),
                (None, Some(foot)) => foot_row(app, &session, foot),
                (None, None) => el(),
            };
            // Half of the 16 between rows on each side of one.
            row()
                .w_full()
                .justify_center()
                .py(8.0)
                .child(col().w_full().max_w(COLUMN).px(24.0).child(drawn))
        },
    );
    col()
        .key("scroll")
        .scroll(ScrollSpec::default())
        .w_full()
        .h_full()
        .min_h(0.0)
        .py(16.0)
        .child(list)
}

fn foot_row(app: &App, id: &str, foot: &Foot) -> El {
    let look = app.look();
    match foot {
        Foot::Working(status) => {
            let label = status.as_deref().unwrap_or("Working");
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .live_region(LiveRegion::Polite)
                .child(faces::orb(look, 20.0))
                .child(kit::shimmer(look, id, label, type_::CHAT))
        }
        Foot::Failed(why) => text(why.clone())
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .wrap()
            .selectable(true),
    }
}

fn read(app: &mut App, session: &str, run: &str, agent: &str) {
    let saved = &mut app.part_mut::<State>().fx;
    if saved.run != run {
        *saved = Saved {
            run: run.into(),
            asked: saved.asked,
            ..Saved::default()
        };
    }
    saved.asked += 1;
    let (ask, run) = (saved.asked, run.to_string());
    let args = json!({ "sessionId": session, "agent": agent });
    app.call("fx_subagent_events", args, move |app, reply, _| {
        let saved = &mut app.part_mut::<State>().fx;
        if saved.asked == ask && saved.run == run {
            saved.land(reply);
        }
    });
}

impl Saved {
    /// A failed read keeps what an earlier one held.
    fn land(&mut self, reply: Reply) {
        let events = reply
            .map_err(|e| error_text(&e))
            .and_then(|r| serde_json::from_value::<Vec<AgentEvent>>(r).map_err(|e| e.to_string()));
        match events {
            Ok(events) => {
                let events: Vec<Event> = events.into_iter().map(Arc::new).collect();
                self.held = Some(Rc::new(Transcript::build(&events, true, &HashSet::new())));
                self.events = events;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }
}
