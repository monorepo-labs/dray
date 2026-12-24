//! The least a composer has to do for the menus to work, and what the real one
//! is to copy. The snapshots and the tests both type in it.

use dray_core::harness::Harness;
use rune::{El, KeyEvent, TextEdit, Tx, col, text_input};
use ui_base::kit::shadows;
use ui_base::{Action, App, Page, Part, Place, Typing, radius, type_};

pub struct Composer;

#[derive(Default)]
struct Held {
    edit: TextEdit,
    typing: Typing,
}

impl Composer {
    /// Everything an edit, a caret move or a new session has to say.
    fn tell(app: &mut App, tx: &mut Tx) {
        let held = app.part_mut::<Held>();
        held.typing.text = held.edit.text.clone();
        held.typing.caret = held.edit.focus.min(held.edit.anchor);
        let typing = held.typing.clone();
        app.act(Action::Typed(typing), tx);
    }
}

impl Part for Composer {
    fn id(&self) -> &'static str {
        "composer"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Composer(session) = place else { return None };
        let look = app.look();
        let held = app.part::<Held>()?;
        let own = session.map(String::from);
        let input = text_input(&held.edit, type_::PROMPT)
            .color(look.c.foreground)
            .key(ui_base::composer_field(session))
            .label("Prompt")
            .w_full()
            .min_h(48.0)
            .no_focus_ring()
            .on_edit(|app: &mut App| &mut app.part_mut::<Held>().edit)
            .on_input_change(|app: &mut App, tx: &mut Tx| Composer::tell(app, tx))
            .on_input_selection(|app: &mut App, tx: &mut Tx| Composer::tell(app, tx))
            .on_input_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| app.typing_key(own.as_deref(), key, tx));
        let card = col().w_full().px(12.0).py(12.0).radius(radius::XXL).child(input);
        // An empty new task's card has no surface.
        let card = match session {
            Some(_) => shadows(card, look.shadow("--shadow-composer")).fill(look.c.composer),
            None => card,
        };
        // The menu's parent is the card's own size, and the menu paints over it.
        let menu = app.draw(Place::ComposerMenu(session));
        let anchor = col().w_full().child(card).children(menu);
        Some(anchor)
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        let Action::Compose { text, caret, .. } = action else {
            return false;
        };
        let held = app.part_mut::<Held>();
        // A pick leaves the reader typing, as React's `focus()` does.
        let focused = held.edit.focused;
        held.edit = TextEdit::new(text.clone());
        held.edit.focused = focused;
        held.edit.set_caret(*caret);
        Composer::tell(app, tx);
        true
    }
}

/// Types `prompt` into a composer, its caret where the `|` is, or at the end.
pub fn type_in(app: &mut App, session: Option<&str>, cwd: &str, prompt: &str) {
    let caret = prompt.find('|').unwrap_or(prompt.len());
    let text = prompt.replacen('|', "", 1);
    let (page, own) = match session {
        Some(id) => (Page::Task, Some(id.to_string())),
        None => (Page::NewTask, None),
    };
    app.nav.page = page;
    app.nav.session = own.clone();
    app.part_mut::<Held>().typing = Typing {
        session: own.clone(),
        cwd: Some(cwd.into()),
        harness: Some(Harness::ClaudeCode),
        ..Typing::default()
    };
    let compose = Action::Compose {
        session: own,
        text,
        caret,
    };
    app.act(compose, &mut Tx::default());
}
