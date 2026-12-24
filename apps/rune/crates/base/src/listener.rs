//! What a part's own editor hears from the window, beside its keys. Rune's text
//! fields need none of it.

use std::rc::Rc;

use rune::{App as Host, Ime, Mods, Tx};

use crate::App;

pub enum Heard<'a> {
    /// The input method's text, not yet or now meant. True takes it.
    Ime(&'a Ime),
    /// The window came to the front, or went behind another.
    Front(bool),
    /// The modifier keys held changed.
    Mods(Mods),
}

type Hear = Rc<dyn Fn(&mut App, Heard, &mut Tx) -> bool>;

/// The editor that has the keyboard: [`App::listener`].
#[derive(Clone)]
pub struct Listener {
    /// Its own, so letting go of the keyboard can't take another's.
    pub key: String,
    pub hear: Hear,
}

impl App {
    /// Hands `heard` to the editor with the keyboard. False where there is none, or it passed.
    pub(crate) fn heard(&mut self, heard: Heard, tx: &mut Tx) -> bool {
        let listener = self.listener.clone();
        listener.is_some_and(|l| (l.hear)(self, heard, tx))
    }
}

pub(crate) fn hearing(host: Host<App>) -> Host<App> {
    host.on_ime(|app, ime, tx| app.heard(Heard::Ime(ime), tx))
        .on_modifiers(|app, mods, tx| {
            app.modifiers(mods);
            app.hover_mods(crate::hover::is_mod(mods));
            app.heard(Heard::Mods(mods), tx);
        })
}
