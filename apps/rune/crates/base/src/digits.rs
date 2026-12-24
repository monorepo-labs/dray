//! The shortcuts that are one modifier set over a row of digits, and the
//! numbers the sidebar's rows wear while one is held (`lib/digitChords.ts`).

use std::time::Duration;

use rune::{El, Tx, WakeKey};
use serde_json::{Value, json};

use crate::platform::MAC;
use crate::{Action, App, Page, Press, Shortcut, ShortcutGroup, chord};

/// A modifier set. Raw flags rather than a [`crate::Chord`]: those read ⌃ as ⌘
/// on a Mac, so ⌃ alone could not be spelled there at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

const NONE: Mods = Mods {
    meta: false,
    ctrl: false,
    alt: false,
    shift: false,
};
/// The system's own accelerator.
const ACCEL: Mods = Mods {
    meta: MAC,
    ctrl: !MAC,
    ..NONE
};

impl Mods {
    /// What Rune says is held, as a browser names it. Rune's `cmd` is the
    /// accelerator, so off a Mac it is Ctrl.
    pub fn of(held: rune::Mods) -> Mods {
        Mods {
            meta: if MAC { held.cmd || held.logo } else { held.logo },
            ctrl: held.ctrl || (!MAC && held.cmd),
            alt: held.alt,
            shift: held.shift,
        }
    }

    pub fn any(self) -> bool {
        self != NONE
    }

    /// Shift alone types `!@#`, and no modifier at all is typing digits.
    pub fn usable(self) -> bool {
        self.meta || self.ctrl || self.alt
    }

    /// The caps, in the order a chord draws its own.
    pub fn caps(self) -> Vec<&'static str> {
        let caps = [
            (self.meta, if MAC { "⌘" } else { "Win" }),
            (self.ctrl, if MAC { "⌃" } else { "Ctrl" }),
            (self.alt, if MAC { "⌥" } else { "Alt" }),
            (self.shift, "Shift"),
        ];
        caps.into_iter().filter(|(on, _)| *on).map(|(_, cap)| cap).collect()
    }

    /// Whether everything in `other` is held here too.
    fn covers(self, other: Mods) -> bool {
        (self.meta || !other.meta)
            && (self.ctrl || !other.ctrl)
            && (self.alt || !other.alt)
            && (self.shift || !other.shift)
    }

    fn read(v: &Value) -> Option<Mods> {
        let on = |name: &str| v[name].as_bool().unwrap_or(false);
        v.is_object().then(|| Mods {
            meta: on("meta"),
            ctrl: on("ctrl"),
            alt: on("alt"),
            shift: on("shift"),
        })
    }

    fn write(self) -> Value {
        json!({ "meta": self.meta, "ctrl": self.ctrl, "alt": self.alt, "shift": self.shift })
    }
}

/// One such shortcut, a single row in Settings rather than one per digit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DigitRow {
    SessionJump,
    PaneFocus,
    /// By position in the titlebar's row, as a browser numbers its tabs.
    TabPick,
}

impl DigitRow {
    pub const ALL: [DigitRow; 3] = [Self::SessionJump, Self::PaneFocus, Self::TabPick];

    /// What a rebinding is stored under.
    pub const fn id(self) -> &'static str {
        match self {
            Self::SessionJump => "session.jump",
            Self::PaneFocus => "pane.focus",
            Self::TabPick => "tab.pick",
        }
    }

    /// What the reader calls it.
    pub const fn label(self) -> &'static str {
        match self {
            Self::SessionJump => "Jump to session",
            Self::PaneFocus => "Focus pane",
            Self::TabPick => "Go to tab (9 is the last)",
        }
    }

    pub const fn group(self) -> ShortcutGroup {
        match self {
            Self::SessionJump | Self::PaneFocus => ShortcutGroup::Sessions,
            Self::TabPick => ShortcutGroup::Panels,
        }
    }

    /// How many digits it takes: 9 is 1 to 9, and 10 adds 0 as the tenth.
    pub const fn slots(self) -> usize {
        match self {
            Self::SessionJump => 10,
            Self::PaneFocus | Self::TabPick => 9,
        }
    }

    /// The modifiers this build ships. ⌥ to jump, not ⌃: off a Mac ⌃ is the
    /// accelerator the tabs hold, and on one a tap of it opens Dray Island.
    pub const fn default_mods(self) -> Mods {
        match self {
            Self::SessionJump => Mods { alt: true, ..NONE },
            Self::PaneFocus => Mods { alt: true, ..ACCEL },
            Self::TabPick => ACCEL,
        }
    }
}

/// The slot a physical key names, from 0. Not the character: ⌥1 types "¡".
pub fn digit_slot(code: &str) -> Option<usize> {
    let digit = code.strip_prefix("Digit")?.parse::<usize>().ok().filter(|d| *d < 10)?;
    Some(if digit == 0 { 9 } else { digit - 1 })
}

/// The digit a slot answers to: 1 to 9, then 0.
fn digit_of(slot: usize) -> char {
    char::from(b'0' + ((slot + 1) % 10) as u8)
}

const STORED: &str = "ade.digitChords";
/// Long enough that a quick chord never flashes the numbers.
const HOLD: Duration = Duration::from_millis(300);
const WAKE: WakeKey = WakeKey::new(0x6a75_6d70);

/// The numbers on the sidebar's rows.
#[derive(Default)]
pub(crate) struct Jump {
    /// When they go up, on the window's clock.
    due: Option<f64>,
    held: Mods,
}

impl App {
    /// The modifiers a digit row answers to.
    pub fn digit_mods(&self, row: DigitRow) -> Mods {
        self.prefs
            .get(STORED)
            .and_then(|all| Mods::read(all.get(row.id())?))
            .unwrap_or(row.default_mods())
    }

    /// Rebinds a digit row, or puts its default back for `None`.
    pub fn set_digit_mods(&mut self, row: DigitRow, mods: Option<Mods>) {
        let mut all = self
            .prefs
            .get(STORED)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        match mods.filter(|m| *m != row.default_mods()) {
            Some(mods) => drop(all.insert(row.id().into(), mods.write())),
            None => drop(all.remove(row.id())),
        }
        self.prefs.set(STORED, Value::Object(all));
    }

    /// Whether any digit row has left its default.
    pub fn any_digit_rebound(&self) -> bool {
        self.prefs
            .get(STORED)
            .and_then(Value::as_object)
            .is_some_and(|all| !all.is_empty())
    }

    /// Puts every digit row's default back.
    pub fn reset_digit_mods(&mut self) {
        self.prefs.set(STORED, json!({}));
    }

    /// The ordinary shortcut bound on exactly `mods` and this slot's digit,
    /// which wins it. Only the accelerator alone can hold one: a digit row on ⌃
    /// claims those keys outright on a Mac.
    pub fn digit_holder(&self, mods: Mods, slot: usize) -> Option<Shortcut> {
        if (mods.meta, mods.ctrl) != (ACCEL.meta, ACCEL.ctrl) {
            return None;
        }
        let digit = digit_of(slot).to_string();
        let code = format!("Digit{digit}");
        let holds = |s: &Shortcut| {
            chord(self, *s).is_some_and(|c| {
                c.meta
                    && (c.shift, c.alt) == (mods.shift, mods.alt)
                    && (c.key == digit || c.code.as_deref() == Some(&code))
            })
        };
        Shortcut::ALL.iter().copied().find(holds)
    }

    /// The digit `session` wears while the jump modifier is held. Its row draws
    /// this in place of what it has there.
    pub fn jump_digit(&self, session: &str) -> Option<String> {
        let at = self.jumps.iter().position(|id| id == session)?;
        Some(digit_of(at).to_string())
    }

    /// [`App::jump_digit`] as the cap a row shows.
    pub fn jump_badge(&self, session: &str) -> Option<El> {
        let digit = self.jump_digit(session)?;
        Some(ui_kit::kbd(self.look(), &digit))
    }

    /// The first ten rows of the list, as the sidebar draws them.
    fn jump_rows(&self) -> Vec<String> {
        let mut rows = self
            .parts
            .iter()
            .find_map(|p| p.jump_rows(self))
            .unwrap_or_else(|| self.listed());
        rows.truncate(DigitRow::SessionJump.slots());
        rows
    }

    /// Every unfiltered row, until the sidebar answers with what it draws.
    fn listed(&self) -> Vec<String> {
        let live = ui_store::order::Live {
            status: &|i| self.store.status(i),
            asking: &|id| self.store.asking(id),
            mark: &|_| None,
            now: self.now,
        };
        let items = self.store.listed_sessions();
        let groups = ui_store::order::live_groups(&items, &live);
        let rows = groups.iter().flat_map(|g| g.rows());
        rows.map(|r| r.item.session_id.clone()).collect()
    }

    fn hide_jump(&mut self, tx: &mut Tx) {
        self.jump.due = None;
        self.jumps.clear();
        tx.cancel_wake(WAKE);
    }

    /// The held modifiers moved. The window losing focus says none are.
    pub(crate) fn modifiers(&mut self, held: rune::Mods, tx: &mut Tx) {
        let said = held;
        let held = Mods::of(held);
        let before = std::mem::replace(&mut self.jump.held, held);
        // Letting go of one that leaves exactly the jump's set is no new hold.
        if self.covered() || held != self.digit_mods(DigitRow::SessionJump) || !held.covers(before) {
            self.hide_jump(tx);
        } else if self.jump.due.is_none() && self.jumps.is_empty() {
            self.jump.due = Some(tx.clock() + HOLD.as_secs_f64());
            tx.wake_after_key(WAKE, HOLD);
        }
        let parts = self.parts;
        // Under a full-window page the app reads none as held.
        let said = if self.cover().is_some() {
            rune::Mods::default()
        } else {
            said
        };
        parts.iter().for_each(|p| p.modifiers(said, self));
    }

    /// Puts the numbers up once the hold is long enough. True where it did.
    pub(crate) fn tick_jump(&mut self, clock: f64) -> bool {
        let due = self.jump.due.is_some_and(|due| clock >= due);
        if due {
            self.number_rows();
        }
        due
    }

    pub(crate) fn number_rows(&mut self) {
        self.jump.due = None;
        self.jumps = self.jump_rows();
    }

    /// The digit rows' half of a key going down, ahead of every shortcut. True
    /// where one took it.
    pub(crate) fn digit(&mut self, e: &Press, tx: &mut Tx) -> bool {
        let held = Mods {
            meta: e.meta,
            ctrl: e.ctrl,
            alt: e.alt,
            shift: e.shift,
        };
        let slot = e.code.and_then(digit_slot);
        if !self.covered()
            && held == self.digit_mods(DigitRow::SessionJump)
            && let Some(slot) = slot
            && self.digit_holder(held, slot).is_none()
        {
            // The numbers on screen, not today's order: a row that moved while
            // the modifier was held opens the task wearing the digit.
            let shown = std::mem::take(&mut self.jumps);
            let rows = if shown.is_empty() { self.jump_rows() } else { shown };
            self.hide_jump(tx);
            if let Some(id) = rows.get(slot) {
                // The task the reader is on only loses the page over it: opened
                // again, it would lose an unread mark they just put there.
                let to = match self.selected() == Some(id) {
                    true => Action::Go(Page::Task),
                    false => Action::Open(id.clone()),
                };
                self.act(to, tx);
            }
            return true;
        }
        self.hide_jump(tx);
        let Some(slot) = slot.filter(|_| !self.covered()) else {
            return false;
        };
        let rows = [DigitRow::PaneFocus, DigitRow::TabPick];
        let parts = self.parts;
        rows.into_iter().any(|row| {
            slot < row.slots()
                && held == self.digit_mods(row)
                && self.digit_holder(held, slot).is_none()
                && parts.iter().any(|p| p.digit(row, slot, self, tx))
        })
    }
}

#[cfg(test)]
mod tests;
