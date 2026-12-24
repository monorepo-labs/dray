//! "Waiting on you" at the foot of a chat: the agent's open questions, and in a
//! bot's chat the tasks that wait on the reader. With it a task's subtasks over
//! its composer, and what each bot is told of its stalled tasks
//! (`StalledTasks.tsx`, `BotReply.tsx`, `Subtasks.tsx`, `useStalledTasks.ts`).

mod card;
mod merge;
mod reply;
mod server_stalls;
mod stalled;
mod subtasks;
#[cfg(test)]
mod testing;
mod watch;

use std::time::Duration;

use rune::{El, Tx};
use ui_base::store::Read;
use ui_base::store::place::{LOCAL, server_of};
use ui_base::store::time::now_millis;
use ui_base::{App, Part, Place, Value};

use crate::watch::{state, state_mut};

/// How often stalls are judged with nothing else moving: they ripen with time alone.
const TICK: Duration = Duration::from_secs(60);

pub struct BotWaiting;

impl Part for BotWaiting {
    fn id(&self) -> &'static str {
        "bot-waiting"
    }

    fn init(&self, app: &mut App) {
        state_mut(app).now = now_millis();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Waiting(chat) => card::draw(app, chat),
            Place::AboveComposer(Some(id)) => subtasks::draw(app, id),
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        let Some(handle) = app.handle().filter(|_| !state(app).ticking) else {
            return;
        };
        state_mut(app).ticking = true;
        // A thread, since no frame comes while the window is covered, and that
        // is when the notice is for.
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(TICK);
                handle.update(watch::tick);
            }
        });
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        match name {
            // One server for now: whose event it is, `machines` will say.
            "live_state" => state_mut(app).cards.connected(LOCAL, payload),
            "bot_stalls_changed" => {
                if let Some(card) = server_stalls::card(payload) {
                    let bot = app.store.bots.iter().find(|b| b.id == card.bot_id);
                    let server = bot.map_or(LOCAL, |b| server_of(&b.path)).to_string();
                    state_mut(app).cards.changed(&server, card);
                }
            }
            _ => {}
        }
        watch::look(app, tx);
    }

    fn landed(&self, _: &Read, app: &mut App, tx: &mut Tx) {
        watch::look(app, tx);
    }

    fn pulls_read(&self, app: &mut App, tx: &mut Tx) {
        watch::pulls_read(app, tx);
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        watch::look(app, tx)
    }
}

/// Presses the row of a task or a question in the open chat's card, for a scene to draw.
pub fn press(app: &mut App, id: &str) {
    let tx = &mut Tx::default();
    watch::look(app, tx);
    card::toggle(app, id, tx);
}
