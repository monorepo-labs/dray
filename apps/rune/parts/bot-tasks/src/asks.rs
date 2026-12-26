//! What the sessions this chat started are waiting on, answered in place
//! (`Crew.tsx`). Drawn only while something asks, one card at a time: several
//! at once is a wall of questions over the conversation being read.
//!
//! The title is a label, not a link: answering is a reply sent by id, not a
//! move into that session.

use rune::{El, ScrollSpec, TextStyle, Tx, col, row, text};
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, grow};
use ui_base::store::{Load, Read, one_line};
use ui_base::{Action, App, Page, Place, json, shell, type_};

use crate::{State, state};

/// Ids of the sessions under `id` that hold a card, in the order they step.
fn asking(app: &App, id: &str) -> Vec<String> {
    let rows = app.store.crew_of(id);
    let asking = rows.iter().filter(|r| r.asking);
    asking.map(|r| r.item.session_id.clone()).collect()
}

/// Which of `asking` is up. The first, until one is held.
fn at(app: &App, asking: &[String]) -> usize {
    let held = state(app).picked.as_ref();
    asking.iter().position(|id| Some(id) == held).unwrap_or(0)
}

/// Keeps up with who is asking under `id`: reads their transcripts, since a
/// secret's card is only in the log, marks them read, holds the card that is
/// up, and brings a new one into view.
pub fn follow(app: &mut App, id: &str, tx: &mut Tx) {
    let asking = asking(app, id);
    let now = (id.to_string(), asking.clone());
    let state = app.part_mut::<State>();
    let moved = state.asked != now;
    if state.asked.0 != id {
        state.shown = None;
    }
    state.asked = now;
    for id in &asking {
        // One that failed is tried again as who is asking moves, never on its own
        // failure, which would ask for ever.
        let read = match app.store.chats.get(id).map(|c| &c.load) {
            None => true,
            Some(Load::Failed(_)) => moved,
            _ => false,
        };
        if read {
            app.store.open(id);
            app.read(Read::Transcript(id.clone()));
        }
    }
    if app.nav.page == Page::Task {
        for id in &asking {
            if app.store.seen(id) {
                let args = json!({ "sessionId": id, "read": true });
                app.call("mark_session_read", args, |_, _, _| {});
            }
        }
    }
    bring(app, &asking, tx);
}

/// Holds the card that is up, and scrolls to it where it is a new one.
fn bring(app: &mut App, asking: &[String], tx: &mut Tx) {
    let up = asking.get(at(app, asking)).cloned();
    let card = up.as_ref().and_then(|id| cards(app, id)).map(|(_, ask)| ask.id);
    let state = app.part_mut::<State>();
    state.picked = up;
    if state.shown != card {
        if let Some(up) = state.picked.as_ref().filter(|_| card.is_some()) {
            // From its question on: one too tall for its room would open on its end.
            tx.scroll_to_y(list_key(up), 0.0);
        }
        state.shown = card;
    }
}

fn list_key(task: &str) -> String {
    format!("crew/{task}")
}

fn card_key(event: &str) -> String {
    format!("crew-card/{event}")
}

/// The card `id` waits on, and the locked vault's where that blocks another: it
/// lands after the card it blocks, which stays open under it.
fn cards(app: &App, id: &str) -> Option<(Option<AgentEvent>, AgentEvent)> {
    let turns = app.transcript(id)?;
    let vault = |e: &AgentEvent| matches!(e.payload, P::VaultUnlockRequested { .. });
    let unlock = turns.asks.iter().find(|a| vault(a));
    let other = turns.asks.iter().find(|a| !vault(a));
    let ask = other.or(unlock)?;
    let unlock = unlock.filter(|_| other.is_some());
    Some((unlock.map(|e| (**e).clone()), (**ask).clone()))
}

pub fn card(app: &App, id: &str) -> Option<El> {
    let look = app.look();
    let asking = asking(app, id);
    let at = at(app, &asking);
    let up = asking.get(at)?.clone();
    let title = one_line(&app.store.session(&up)?.title);
    let ink = look.c.muted_foreground;

    let mut head = row().w_full().h(32.0).items_center().gap(8.0).pl(12.0).pr(6.0).child(
        text(title.clone())
            .label(format!("{title}, waiting for you"))
            .font(type_::UI)
            .color(ink)
            .truncate(),
    );
    let count = asking.len();
    if count > 1 {
        let step = |key: &str, name: &str, icon, by: usize| {
            let (all, to) = (asking.clone(), asking[(at + by) % count].clone());
            Button::new(key)
                .name(name)
                .icon(icon)
                .variant(Variant::Ghost)
                .size(Size::IconXs)
                .muted()
                .build(look)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.part_mut::<State>().picked = Some(to.clone());
                    bring(app, &all, tx);
                })
        };
        let tally = text(format!("{}/{count}", at + 1)).font(TNUM).color(ink);
        head = head.child(grow()).child(
            row()
                .items_center()
                .gap(2.0)
                .child(step("crew/prev", "Previous request", &lucide::CHEVRON_LEFT, count - 1))
                .child(row().min_w(32.0).justify_center().child(tally))
                .child(step("crew/next", "Next request", &lucide::CHEVRON_RIGHT, 1)),
        );
    }
    let list = col()
        .key(list_key(&up))
        .role("group")
        .label("Waiting for you")
        .scroll(ScrollSpec::default())
        .w_full()
        .min_h(0.0)
        // Where the card has less room than it wants it scrolls, and not out over the composer.
        .shrink()
        .child(head)
        .children(body(app, &up));
    // Gives way to a tall draft, or it would push the composer out of the window.
    Some(
        row()
            .w_full()
            .max_h_frac(0.7)
            .min_h(0.0)
            .shrink()
            .justify_center()
            .mb(8.0)
            .child(
                col()
                    .w_full()
                    .max_w(shell::COLUMN)
                    .min_h(0.0)
                    .px(12.0)
                    .pt(12.0)
                    .child(list),
            ),
    )
}

/// The card, or that it is still being read. A transcript that was read and
/// holds none draws nothing.
fn body(app: &App, id: &str) -> Option<El> {
    if let Some((unlock, ask)) = cards(app, id) {
        let key = card_key(&ask.id);
        let drawn = unlock.iter().chain([&ask]).filter_map(|e| match &e.payload {
            // No focus: the caret would go to a card the reader was not looking at.
            P::VaultUnlockRequested { names, .. } => Some(ui_vault::unlock_card(
                app,
                &format!("crew-vault/{}", e.id),
                id,
                names,
                false,
            )),
            _ => app.draw(Place::AskBeside(e)),
        });
        return Some(col().key(key).w_full().gap(8.0).px(12.0).pb(12.0).children(drawn));
    }
    if app.store.chats.get(id).is_some_and(|c| c.load == Load::Ready) {
        return None;
    }
    let look = app.look();
    let to = id.to_string();
    let open = Button::new("crew/open")
        .label("Open")
        .variant(Variant::Outline)
        .size(Size::Xs)
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            // Opening is the retry, and the app reads only a chat it does not hold.
            let failed = |c: &ui_base::store::Chat| matches!(c.load, Load::Failed(_));
            if app.store.chats.get(&to).is_some_and(failed) {
                app.read(Read::Transcript(to.clone()));
            }
            app.act(Action::Open(to.clone()), tx);
        });
    let note = text("Loading the request…")
        .font(type_::UI)
        .color(look.c.muted_foreground);
    Some(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(8.0)
            .px(12.0)
            .pb(12.0)
            .child(note)
            .child(open),
    )
}

const TNUM: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};
