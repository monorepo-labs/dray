//! The editor's state: the string, the caret, the chips and the undo stack
//! (`RichInput.tsx`).

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::{Mark, TextEdit, TextStyle, Tx};

use crate::chip::{Placed, place};
use crate::drawn;
use crate::field::{CHIP_PAD, CHIP_SCALE};
use crate::history::{Entry, diff_range, push_entry};
use crate::run::Run;

/// Cuts a prompt into its runs. They must be the prompt back exactly.
pub type Parse = Rc<dyn Fn(&str) -> Vec<Run>>;

/// A paste waiting to hear whether the clipboard held files. See [`Editor::answer_paste`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Paste(u64);

/// A paste as it was asked for: where it goes, if the draft still reads as it did.
struct Held {
    id: Paste,
    text: String,
    value: String,
    at: (usize, usize),
}

/// A draft being written: a plain string and a caret, drawn with its tags as chips.
///
/// Every offset it takes or answers is a byte of [`Editor::value`]. One per
/// draft: a new one starts a new undo stack.
pub struct Editor {
    pub(crate) edit: TextEdit,
    parse: Parse,
    value: String,
    caret: usize,
    placed: Vec<Placed>,
    /// Whether a tag can be open. Ahead of the field's own focus in
    /// [`Editor::focus`], and off while the window is not the one in use.
    focused: bool,
    /// Whether the field has focus, in use or not.
    held: bool,
    /// The frame an Escape came in. Rune blurs the field in that same frame,
    /// and React never does.
    pub(crate) escaped: Option<u64>,
    /// Asks for the clipboard once focus is here: Rune drops a paste asked for
    /// before it moves.
    pub(crate) paste_on_focus: bool,
    history: Vec<Entry>,
    at: usize,
    pasting: VecDeque<Held>,
}

impl Editor {
    pub fn new(parse: Parse) -> Editor {
        Editor::with(parse, "")
    }

    /// Opened on a draft, with the caret at its end.
    pub fn with(parse: Parse, value: impl Into<String>) -> Editor {
        let value = value.into();
        let caret = value.len();
        let mut editor = Editor {
            edit: TextEdit::new(""),
            parse,
            value: String::new(),
            caret,
            placed: Vec::new(),
            focused: false,
            held: false,
            escaped: None,
            paste_on_focus: false,
            history: vec![Entry {
                text: value.clone(),
                caret,
                run: None,
            }],
            at: 0,
            pasting: VecDeque::new(),
        };
        editor.settle(value, caret);
        editor
    }

    /// The draft, exactly as it would be sent.
    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    /// Where the caret is, or where a selection starts.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// What is selected, start and end.
    pub fn selection(&self) -> (usize, usize) {
        let (a, b) = self.edit.range();
        (drawn::value_at(&self.edit, a), drawn::value_at(&self.edit, b))
    }

    /// The runs as drawn, for whoever reads the tags of the draft.
    pub fn placed(&self) -> &[Placed] {
        &self.placed
    }

    /// How wide the draft is drawn on one line, its chips as chips.
    pub fn width(&self, font: TextStyle) -> f32 {
        let wide = |text: &str, font| rune::text::measure(text, &[], font, None).0;
        let chip = TextStyle {
            size: font.size * CHIP_SCALE,
            ..font
        };
        let run = |p: &Placed| match &p.label {
            Some(face) => wide(face, chip) + CHIP_PAD * 2.0,
            None => wide(&p.run.text, font),
        };
        self.placed.iter().map(run).sum()
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    /// Whether an input method is composing, when Return and the arrows are its own.
    pub fn composing(&self) -> bool {
        self.edit.is_composing()
    }

    /// The draft and caret with what is being composed in them, for the menus and
    /// Send. React's draft has it all along; Rune says nothing until it lands,
    /// so read this while drawing.
    pub fn composed(&self) -> (String, usize) {
        let (start, end) = self.selection();
        let mut value = self.value.clone();
        let Some((text, at)) = self.edit.preedit() else {
            return (value, self.caret);
        };
        value.replace_range(start..end, text);
        (value, start + at.map_or(text.len(), |(from, _)| from))
    }

    /// Reads the draft again with another parser: the agent's commands arrived.
    pub fn set_parse(&mut self, parse: Parse) {
        self.parse = parse;
        self.settle(self.value.clone(), self.caret);
    }

    /// Puts a whole new draft in: a pick, a line break, a sent prompt's clearing.
    ///
    /// A `caret` where it already is counts as not asked for, and goes to the
    /// end of what was put in, as [`Editor::write`] has it.
    pub fn set(&mut self, value: impl Into<String>, caret: usize) {
        let value = value.into();
        let caret = self.landing(&value, caret);
        self.settle(value, caret);
        self.record();
    }

    /// [`Editor::set`] for text that comes with no caret, as dictation's does.
    pub fn write(&mut self, value: impl Into<String>) {
        self.set(value, self.caret);
    }

    /// Puts `text` in at the caret, over whatever is selected.
    pub fn insert(&mut self, text: &str) {
        self.insert_over(self.selection(), text);
    }

    /// Moves focus here, to the editor drawn under `field`, where the caret was.
    ///
    /// Before putting a draft in, not after: a tag the caret lands in is only
    /// open in a box that has focus.
    pub fn focus(&mut self, field: &str, tx: &mut Tx) {
        self.focused = true;
        tx.focus(field, false);
    }

    /// Scrolls the editor drawn under `field` to its caret. For after a draft
    /// was put in: what the reader types is followed without asking.
    pub fn reveal(&self, field: &str, tx: &mut Tx) {
        tx.scroll_into_view_in(format!("{field}/scroll"), format!("{field}/caret"));
    }

    /// The window came to the front or left it. A browser blurs its box then,
    /// and Rune's field keeps its focus, so the app has to say.
    pub fn window_focused(&mut self, focused: bool) {
        if self.held {
            self.refocus(focused);
        }
    }

    pub(crate) fn go_to_end(&mut self) {
        self.settle(self.value.clone(), self.value.len());
        self.record();
    }

    fn insert_over(&mut self, (start, end): (usize, usize), text: &str) {
        if text.is_empty() {
            return;
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let value = [&self.value[..start], &text, &self.value[end..]].concat();
        self.set(value, start + text.len());
    }

    /// Goes back one state. Answers false where there is none.
    pub fn undo(&mut self) -> bool {
        self.at.checked_sub(1).is_some_and(|to| self.restore(to))
    }

    pub fn redo(&mut self) -> bool {
        self.restore(self.at + 1)
    }

    fn restore(&mut self, to: usize) -> bool {
        let Some(entry) = self.history.get(to).cloned() else {
            return false;
        };
        self.at = to;
        let caret = self.landing(&entry.text, entry.caret);
        self.history[to].caret = caret;
        self.settle(entry.text, caret);
        true
    }

    /// Where the caret goes with a new draft: where it was asked to, or the end
    /// of what changed.
    fn landing(&self, value: &str, asked: usize) -> usize {
        if asked != self.caret || value == self.value {
            return value.floor_char_boundary(asked);
        }
        let edit = diff_range(&self.value, value);
        edit.start + edit.text.len()
    }

    /// Takes in what the reader did to the field. Answers whether the draft
    /// changed, and whether the caret moved.
    pub(crate) fn edited(&mut self) -> (bool, bool) {
        // What is being composed is not in the text yet, and a redraw would end it.
        if self.composing() {
            return (false, false);
        }
        let value = drawn::read(&self.edit);
        let caret = drawn::value_at(&self.edit, self.edit.range().0);
        let (wrote, moved) = (value != self.value, caret != self.caret);
        if wrote || moved {
            self.settle(value, caret);
            self.record();
        }
        (wrote, moved)
    }

    /// The field took or lost focus. Answers whether the caret moved.
    pub(crate) fn focus_changed(&mut self, focused: bool) -> bool {
        self.held = focused;
        self.refocus(focused)
    }

    fn refocus(&mut self, focused: bool) -> bool {
        self.focused = focused;
        if self.composing() {
            return false;
        }
        if !focused {
            // Nothing is being edited, so every tag is a chip.
            self.settle(self.value.clone(), self.caret);
            return false;
        }
        // React's box puts its caret back, which drops a selection. One left
        // inside a tag that has since closed lands on its edge, and opens it;
        // one already at an edge has not moved, and opens nothing.
        self.edit.set_caret(drawn::drawn_at(&self.edit, self.caret));
        let caret = drawn::value_at(&self.edit, self.edit.range().0);
        let moved = caret != self.caret;
        if moved {
            self.settle(self.value.clone(), caret);
            self.record();
        }
        moved
    }

    /// Holds a paste until its owner has asked the clipboard about files.
    /// Answers it where nothing is being asked already.
    pub(crate) fn hold_paste(&mut self, text: &str) -> Option<Paste> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = Paste(NEXT.fetch_add(1, Ordering::Relaxed));
        self.pasting.push_back(Held {
            id,
            text: text.to_string(),
            value: self.value.clone(),
            at: self.selection(),
        });
        (self.pasting.len() == 1).then_some(id)
    }

    /// Says whether a paste was taken as files. If not its text lands where the
    /// caret was, or is now where the draft has moved on since.
    ///
    /// Pastes land in the order they were made, so one more may be waiting: ask
    /// about the one answered next. A paste made in another editor is ignored.
    ///
    /// [`Field::on_change`] has gone by, so tell whoever it tells, and
    /// [`Editor::reveal`] the caret.
    ///
    /// [`Field::on_change`]: crate::Field::on_change
    pub fn answer_paste(&mut self, paste: Paste, files: bool) -> Option<Paste> {
        let held = self.pasting.pop_front_if(|held| held.id == paste)?;
        if !files {
            let at = if held.value == self.value {
                held.at
            } else {
                self.selection()
            };
            self.insert_over(at, &held.text);
        }
        self.pasting.front().map(|next| next.id)
    }

    fn record(&mut self) {
        self.at = push_entry(&mut self.history, self.at, &self.value, self.caret);
    }

    /// Draws `value`, with the caret at `caret`.
    ///
    /// The field is written to only where its chips or its text are not already
    /// right, so ordinary typing leaves it, and a selection, alone.
    fn settle(&mut self, value: String, caret: usize) {
        self.placed = place((self.parse)(&value), self.focused.then_some(caret));
        debug_assert_eq!(
            self.placed.iter().map(|p| p.run.text.as_str()).collect::<String>(),
            value,
            "the runs are not the draft"
        );
        let (text, marks) = drawn::draw(&self.placed);
        let chips = marks.iter().filter_map(|m| match &m.mark {
            Mark::Pill(id) => Some((m.range(), id.as_str())),
            _ => None,
        });
        let right = text == self.edit.text && chips.eq(self.edit.pills());
        if !right {
            self.edit.replace_text(text);
            self.edit.set_marks(marks);
        }
        if !right || caret != drawn::value_at(&self.edit, self.edit.range().0) {
            self.edit.set_caret(drawn::drawn_at(&self.edit, caret));
        }
        self.value = value;
        self.caret = caret;
    }
}
