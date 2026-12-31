//! Making a bot, editing one, and asking before one is deleted
//! (`NewBotDialog.tsx`, and what `App.tsx` does around it).

mod form;
mod launch;
mod pick;
mod server;
#[cfg(test)]
mod tests;
mod unsent;
mod view;

use rune::{El, Tx, el};
use serde_json::{Value, json};
use ui_base::cloud::{Unsent, server_of_path};
use ui_base::dray_core::bots::Bot;
use ui_base::servers::SERVER_CONNECTED;
use ui_base::store::Read;
use ui_base::{Action, App, Page, Part, Place, error_text};

pub use form::{Form, sign_in};
pub use server::{CLOUD, said};

pub struct Bots;

/// What the dialogs hold. Public for the snapshots, which put it in odd states.
#[derive(Default)]
pub struct State {
    pub form: Option<Form>,
    /// New bot has just opened. The page under it takes the focus as it arrives,
    /// so the name asks for it after.
    named: bool,
    /// The bot whose delete is being asked about.
    pub deleting: Option<Bot>,
    /// One just deleted, until the list without it lands.
    deleted: Option<String>,
    /// One that moved server, opened once its chat there is listed.
    moved: Option<Bot>,
    launch: launch::Launch,
    unsent: unsent::Texts,
    /// Numbers each read of who is signed in, so a late one of another machine
    /// marks nothing.
    reads: u64,
    /// The machine last asked, and whether it was up.
    asked: Option<(String, bool)>,
}

impl Part for Bots {
    fn id(&self) -> &'static str {
        "bots"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            // The dialog is up over the new-task page, which is a place of its own.
            Place::Page(Page::NewBot) => app.draw(Place::Page(Page::NewTask)),
            Place::Overlay => {
                view::float(app);
                // The sidebar's row sets the page, and only a handler can open the form.
                (app.nav.page == Page::NewBot).then(|| el().key("bot-form/ask").on_mount(form::open_new))
            }
            _ => None,
        }
    }

    fn event(&self, name: &str, _payload: &Value, app: &mut App, tx: &mut Tx) {
        if ["servers_changed", SERVER_CONNECTED].contains(&name) {
            form::follow_sign_ins(app);
        }
        after_delete(app, tx);
        open_moved(app, tx);
    }

    fn landed(&self, read: &Read, app: &mut App, tx: &mut Tx) {
        // One just installed can be asked who it is signed in as.
        if *read == Read::Agents {
            form::read_sign_ins(app);
        }
        after_delete(app, tx);
        open_moved(app, tx);
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        unsent::heard(app, action);
        if let Action::FeedTurned(false) = action {
            launch::again(app);
        }
        let bot = |id: &str| app.store.bots.iter().find(|b| b.id == id).cloned();
        match action {
            Action::Go(Page::NewBot) => form::open_new(app, tx),
            Action::PickAgent { harness, step } => return form::pick_agent(app, *harness, *step),
            Action::PickModel { model, effort, step } => return form::pick_model(app, model, *effort, *step),
            Action::EditBot(id) => {
                if let Some(bot) = bot(id) {
                    form::open_edit(app, bot);
                }
            }
            Action::DeleteBot(id) => {
                let bot = bot(id);
                app.part_mut::<State>().deleting = bot;
            }
            _ => return false,
        }
        true
    }

    fn connected(&self, app: &mut App) {
        form::read_sign_ins(app);
    }

    // The reader may be back from signing an agent in.
    fn focus(&self, focused: bool, app: &mut App, _tx: &mut Tx) {
        if focused {
            form::read_sign_ins(app);
        }
    }

    fn take_unsent(&self, session: &str, app: &mut App, tx: &mut Tx) -> Option<Unsent> {
        Some(unsent::take(app, session, tx))
    }

    fn put_unsent(&self, session: &str, unsent: &Unsent, app: &mut App, tx: &mut Tx) -> bool {
        unsent::put(app, session, unsent, tx);
        true
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        if std::mem::take(&mut app.part_mut::<State>().named) {
            tx.focus_when_shown(view::NAME_TEXT, true);
        }
        launch::open_first(app, tx)
    }
}

/// Deletes the bot being asked about. The server settles its open chat itself.
fn delete(app: &mut App) {
    let Some(bot) = app.part_mut::<State>().deleting.take() else {
        return;
    };
    let at = server_of_path(&bot.path).to_string();
    let args = json!({ "id": bot.id });
    server::call(app, &at.clone(), "delete_bot", args, move |app, reply, tx| {
        if let Err(e) = reply {
            app.act(Action::Notice(error_text(&e)), tx);
        }
        server::refresh_bots(app, &at, |app, tx| {
            app.part_mut::<State>().deleted = Some(bot.id);
            after_delete(app, tx);
        });
    });
}

/// After a delete, the first bot left, else the new-task page. Once the list
/// without it has landed, so the bot opened is one still here.
fn after_delete(app: &mut App, tx: &mut Tx) {
    let deleted = app.part::<State>().and_then(|s| s.deleted.as_ref());
    if !deleted.is_some_and(|id| app.store.bots.iter().all(|b| b.id != *id)) {
        return;
    }
    app.part_mut::<State>().deleted = None;
    let next = match app.bots_here().first() {
        Some(first) => Action::OpenBot(first.id.clone()),
        None => Action::Go(Page::NewTask),
    };
    app.act(next, tx);
}

/// Opens a moved bot once its chat is listed on the new server, so the reader
/// lands on that rather than on an empty composer.
fn open_moved(app: &mut App, tx: &mut Tx) {
    let moved = app.part::<State>().and_then(|s| s.moved.as_ref());
    let here = moved.and_then(|m| app.store.bots.iter().find(|b| b.id == m.id));
    let listed = here.filter(|b| app.store.bot_session(b).is_some());
    if let Some(id) = listed.map(|b| b.id.clone()) {
        app.part_mut::<State>().moved = None;
        app.act(Action::OpenBot(id), tx);
    }
}
