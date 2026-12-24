//! What is half written to a bot, which goes along where it moves (`liftDraft`
//! and `landDraft` in `lib/botMove.ts`).

use std::collections::HashMap;

use rune::Tx;
use ui_base::cloud::Unsent;
use ui_base::{Action, App};

use crate::State;

/// Each session's composer text, as it was last told. Emptied is the same as
/// absent, so a long run holds only composers with text.
pub type Texts = HashMap<String, String>;

/// Keeps up with every composer, on screen or not.
pub fn heard(app: &mut App, action: &Action) {
    let (session, text) = match action {
        Action::Typed(typing) => (&typing.session, &typing.text),
        Action::Compose { session, text, .. } => (session, text),
        _ => return,
    };
    let Some(session) = session else { return };
    let texts = &mut app.part_mut::<State>().unsent;
    if text.is_empty() {
        texts.remove(session);
    } else if texts.get(session) != Some(text) {
        texts.insert(session.clone(), text.clone());
    }
}

fn compose(app: &mut App, session: &str, text: String, tx: &mut Tx) {
    let action = Action::Compose {
        session: Some(session.into()),
        caret: text.len(),
        text,
    };
    // Heard here too: the composer may take it before this part is asked.
    heard(app, &action);
    app.act(action, tx);
}

/// Empties the old chat's composer and its tray, and answers what they held.
pub fn take(app: &mut App, session: &str, tx: &mut Tx) -> Unsent {
    let text = app.part_mut::<State>().unsent.remove(session).unwrap_or_default();
    let files = ui_attachments::files(app, Some(session));
    if !text.is_empty() {
        compose(app, session, String::new(), tx);
    }
    if !files.is_empty() {
        ui_attachments::clear(app, Some(session), tx);
    }
    Unsent { text, files }
}

/// Puts it in the new chat's, its text ahead of anything already there.
pub fn put(app: &mut App, session: &str, unsent: &Unsent, tx: &mut Tx) {
    if !unsent.text.is_empty() {
        let there = app.part_mut::<State>().unsent.get(session).cloned();
        let text = [Some(unsent.text.clone()), there].into_iter().flatten();
        let text = text.collect::<Vec<_>>().join("\n\n");
        compose(app, session, text, tx);
    }
    ui_attachments::restore(app, Some(session), unsent.files.clone(), tx);
}
