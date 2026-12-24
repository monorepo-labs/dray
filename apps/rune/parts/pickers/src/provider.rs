//! fx's provider, as a segmented control of marks beside the agents'.
//!
//! fx lists its active provider's models alone, and the provider is a setting of
//! fx's own. It moves on a live task too, at the next send.

use std::collections::VecDeque;

use rune::{Cursor, El, Tx, el, icon, row};
use ui_base::icons::provider_glyph;
use ui_base::kit::Tip;
use ui_base::{App, error_text, json};

use crate::State;
use crate::binding::{Binding, For};
use crate::model::{fades, thumb};

/// `fx provider`'s own words, and their full names for a screen reader.
const PROVIDERS: [(&str, &str); 3] = [
    ("gateway", "Vercel AI Gateway"),
    ("codex", "Codex subscription"),
    ("grok", "Grok subscription"),
];

/// Seconds before a switch still waiting blanks the last provider's rows. Most
/// land sooner, and blanking each would only flash.
const STALL: f64 = 0.2;

/// A switch on its way.
#[derive(Default)]
pub struct Switch {
    /// The one fx is moving to, shown picked at once: the move and the read
    /// after it take seconds on a large provider.
    pending: Option<(String, For)>,
    due: f64,
    pub stalled: bool,
    /// One at a time, so the setting ends on the last one pressed and not on
    /// whichever finished last.
    queue: VecDeque<(String, String, For)>,
    running: bool,
    latest: Option<String>,
}

/// The provider the control shows as picked: the one on its way, else the list's.
fn current<'a>(app: &'a App, of: &For, bound: &Binding<'a>) -> Option<&'a str> {
    let pending = pending(app, of);
    pending.or_else(|| bound.models.first().map(|m| m.provider.as_str()))
}

pub fn pending<'a>(app: &'a App, of: &For) -> Option<&'a str> {
    let (to, whose) = app.part::<State>()?.provider.pending.as_ref()?;
    (whose.id() == of.id()).then_some(to)
}

/// Whether the rows still name the last provider's models, and have for a while.
pub fn blanked(app: &App, of: &For) -> bool {
    pending(app, of).is_some() && app.part::<State>().is_some_and(|s| s.provider.stalled)
}

/// Drops the switch once the new provider's list is in, never on just any list:
/// one still naming the old provider would snap the thumb back. Or once the read
/// ends on nothing, which no list will ever name.
pub fn settle(app: &mut App, clock: f64) -> bool {
    let Some((to, of)) = app.part::<State>().and_then(|s| s.provider.pending.clone()) else {
        return false;
    };
    let bound = Binding::of(app, &of);
    let landed = bound.models.first().is_some_and(|m| m.provider == to);
    let empty = bound.models.is_empty() && !bound.loading;
    let switch = &mut app.part_mut::<State>().provider;
    if landed || empty {
        (switch.pending, switch.stalled) = (None, false);
        return true;
    }
    let was = switch.stalled;
    switch.stalled = clock >= switch.due;
    was != switch.stalled
}

pub fn pick(app: &mut App, of: &For, id: &str, tx: &mut Tx) {
    let server = Binding::of(app, of).server;
    let switch = &mut app.part_mut::<State>().provider;
    switch.pending = Some((id.into(), of.clone()));
    switch.latest = Some(id.into());
    switch.stalled = false;
    switch.due = tx.clock() + STALL;
    switch.queue.push_back((server, id.into(), of.clone()));
    tx.wake_at(switch.due);
    if !matches!(of, For::Start(..)) {
        app.chats(|store| store.seed_fx_models(id));
    }
    next(app);
}

fn next(app: &mut App) {
    let switch = &mut app.part_mut::<State>().provider;
    if switch.running {
        return;
    }
    let Some((server, id, of)) = switch.queue.pop_front() else {
        return;
    };
    switch.running = true;
    let args = json!({ "provider": id });
    app.call_to(Some(&server), "set_fx_provider", args, move |app, reply, _| {
        let switch = &mut app.part_mut::<State>().provider;
        switch.running = false;
        let last = switch.latest.as_deref() == Some(&id);
        match reply {
            Ok(_) if last => of.reload(app),
            Ok(_) => {}
            Err(e) => {
                log::warn!("fx's provider: {}", error_text(&e));
                if last {
                    switch.pending = None;
                }
            }
        }
        next(app);
    });
}

/// The control, dimmed whole while a turn runs.
pub fn control(app: &App, of: &For, bound: &Binding) -> El {
    let look = app.look();
    let id = format!("{}/provider", of.id());
    let current = current(app, of, bound);
    let active = PROVIDERS.iter().position(|(p, _)| Some(*p) == current);
    let marks = PROVIDERS.iter().map(|&(provider, name)| {
        let on = Some(provider) == current;
        let glyph = icon(provider_glyph(provider), 14.0).color(look.var("--popover-foreground"));
        let button = el()
            .key(format!("{id}/{provider}"))
            .role("radio")
            .label(name)
            .checked(on)
            .size(24.0, 24.0)
            .center()
            .tab_index(-1)
            .no_focus_ring()
            .hover_group()
            .cursor(Cursor::Pointer)
            .child(fades(el().size(24.0, 24.0).center().child(glyph), on));
        // Pressed or not, it hears the pointer, for the reason's tooltip.
        let (of, busy) = (of.clone(), bound.busy);
        button.on_press(move |app: &mut App, tx: &mut Tx| {
            if !busy {
                pick(app, &of, provider, tx);
            }
        })
    });
    let bar = row()
        .key(id.clone())
        .role("radiogroup")
        .label("Provider")
        .items_center()
        // `-ml-0.5`: hard against the agents, which it qualifies.
        .ml(-2.0)
        .children(active.map(|at| thumb(look, at)))
        .children(marks);
    match bound.busy {
        true => app.tip(&id, bar.opacity(0.45), Tip::new("Provider can't be changed mid-stream")),
        false => bar,
    }
}
