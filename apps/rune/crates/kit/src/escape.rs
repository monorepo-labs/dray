use std::rc::Rc;

use rune::{Key, KeyEvent, Tx};

type Act<S> = Rc<dyn Fn(&mut S, &mut Tx) -> bool>;

/// `lib/escape.ts`: what a bare Escape does once nothing on screen has answered
/// it. One slot, not a list: a second would need an order between the two.
pub struct Escape<S: 'static> {
    act: Option<Act<S>>,
    turn: u64,
}

impl<S> Default for Escape<S> {
    fn default() -> Self {
        Escape { act: None, turn: 0 }
    }
}

impl<S> Escape<S> {
    /// Sets the fallback, over any there was. Hand what this answers to
    /// [`Escape::clear`].
    pub fn set(&mut self, act: impl Fn(&mut S, &mut Tx) -> bool + 'static) -> u64 {
        self.act = Some(Rc::new(act));
        self.turn += 1;
        self.turn
    }

    /// Takes back the fallback set at `turn`. A newer one stays.
    pub fn clear(&mut self, turn: u64) {
        if self.turn == turn {
            self.act = None;
        }
    }

    /// The fallback, where `key` is a bare Escape. The caller runs it, and only
    /// with a key nobody handled.
    pub fn answer(&self, key: &KeyEvent) -> Option<Act<S>> {
        let bare = !(key.mods.cmd || key.mods.ctrl || key.mods.alt || key.mods.shift || key.mods.logo);
        self.act.clone().filter(|_| key.key == Key::Escape && bare)
    }
}

/// Whether macOS would read `key`, left unhandled, as "leave full screen":
/// Escape, and ⌘. beside it.
pub fn cancels_window(key: &KeyEvent) -> bool {
    let command = key.mods.logo || (key.mods.cmd && !key.mods.ctrl);
    let stop = match &key.key {
        Key::Command(c) => *c == '.',
        Key::Text(t) => t == ".",
        _ => false,
    };
    key.key == Key::Escape || (command && stop)
}

/// `lib/escape.test.ts`, case for case. "Something else already answered it" is
/// base's to test: Rune hands the app only the keys nothing took.
#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;

    fn key(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    fn stop(mods: Mods) -> KeyEvent {
        key(Key::Text(".".into()), mods)
    }

    const COMMAND: Mods = Mods {
        cmd: true,
        logo: true,
        ..Mods::NONE
    };

    /// Runs the fallback as the app does. `None` where there is none to run.
    fn run(escape: &Escape<u32>, calls: &mut u32, key: &KeyEvent) -> Option<bool> {
        escape.answer(key).map(|act| act(calls, &mut Tx::default()))
    }

    fn counting() -> Escape<u32> {
        let mut escape = Escape::default();
        escape.set(|calls: &mut u32, _| {
            *calls += 1;
            true
        });
        escape
    }

    #[test]
    fn runs_the_fallback_for_a_bare_escape_nobody_handled() {
        let mut calls = 0;
        assert_eq!(run(&counting(), &mut calls, &key(Key::Escape, Mods::NONE)), Some(true));
        assert_eq!(calls, 1);
    }

    #[test]
    fn leaves_an_escape_with_a_modifier_and_every_other_key() {
        let mut calls = 0;
        assert_eq!(run(&counting(), &mut calls, &key(Key::Escape, Mods::SHIFT)), None);
        assert_eq!(run(&counting(), &mut calls, &key(Key::Enter, Mods::NONE)), None);
        assert_eq!(calls, 0);
    }

    #[test]
    fn keeps_a_newer_fallback_when_an_older_ones_cleanup_runs_late() {
        let mut escape = Escape::default();
        let old = escape.set(|_: &mut u32, _| false);
        let new = escape.set(|_: &mut u32, _| true);
        escape.clear(old);
        let bare = key(Key::Escape, Mods::NONE);
        assert_eq!(run(&escape, &mut 0, &bare), Some(true));
        escape.clear(new);
        assert_eq!(run(&escape, &mut 0, &bare), None);
    }

    #[test]
    fn swallows_escape_and_command_stop_the_two_keys_appkit_reads_as_cancel() {
        assert!(cancels_window(&key(Key::Escape, Mods::NONE)));
        assert!(cancels_window(&stop(COMMAND)));
        assert!(cancels_window(&key(Key::Command('.'), COMMAND)));
    }

    #[test]
    fn leaves_a_plain_full_stop_and_other_chords_alone() {
        assert!(!cancels_window(&stop(Mods::NONE)));
        assert!(!cancels_window(&key(Key::Command(','), COMMAND)));
    }

    #[test]
    fn never_runs_the_escape_fallback_for_command_stop() {
        let mut calls = 0;
        assert_eq!(run(&counting(), &mut calls, &stop(COMMAND)), None);
        assert_eq!(calls, 0);
    }
}
