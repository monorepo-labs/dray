//! The editor's state: the string, the caret, the chips and the undo stack
//! (`RichInput.tsx`).

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use rune::{Mark, TextEdit, TextStyle, Tx};

use ui_text::highlight::Segment;

use crate::chip::{Placed, place};
use crate::drawn;
use crate::field::{CHIP_PAD, CHIP_SCALE};
use crate::history::{Entry, diff_range, push_entry};
use crate::moved::move_text;

/// Cuts a prompt into its runs: [`highlight_segments`], then [`with_issue_titles`]
/// for the issues picked into it. They must be the prompt back exactly.
///
/// [`highlight_segments`]: ui_text::highlight::highlight_segments
/// [`with_issue_titles`]: ui_text::highlight::with_issue_titles
pub type Parse = Rc<dyn Fn(&str) -> Vec<Segment>>;

/// A paste waiting to hear whether the clipboard held files. See [`Editor::answer_paste`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Paste(u64);

/// How much room a draft takes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    /// Its widest line, in points. A line that ends in a break is drawn a
    /// little past its text.
    pub width: f32,
    /// Its lines, wrapped ones too. None for an empty draft.
    pub lines: usize,
}

impl Drawn {
    /// From the boxes of the runs on each line, and the carets at either end.
    /// Those stand outside the room a chip keeps around its face, and on the
    /// empty line after a last break, where there is no run.
    fn of(runs: &[[f32; 4]], start: [f32; 4], end: [f32; 4]) -> Drawn {
        let caret = |[x, y, w, h]: [f32; 4]| [x + w / 2.0, y, 0.0, h];
        let boxes = [&[caret(start)], runs, &[caret(end)]].concat();
        // The left, right and bottom of each.
        let mut lines: Vec<[f32; 3]> = Vec::new();
        for [x, y, w, h] in boxes {
            match lines.last_mut() {
                Some([left, right, bottom]) if y + h / 2.0 < *bottom => {
                    (*left, *right) = (left.min(x), right.max(x + w));
                }
                _ => lines.push([x, x + w, y + h]),
            }
        }
        Drawn {
            width: lines.iter().map(|[left, right, _]| right - left).fold(0.0, f32::max),
            lines: lines.len(),
        }
    }
}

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
/// draft, each under a key of its own: a new one starts a new undo stack.
pub struct Editor {
    pub(crate) edit: TextEdit,
    parse: Parse,
    value: String,
    caret: usize,
    placed: Vec<Placed>,
    /// Whether a tag can be open. Ahead of the field's own focus in
    /// [`Editor::focus`], and off while the window is not the one in use.
    focused: bool,
    /// Whether the field has focus or was given it, in use or not.
    held: bool,
    /// Whether Rune last said it has.
    pub(crate) heard: bool,
    /// The frame an Escape came in. Rune blurs the field in that same frame,
    /// and React never does.
    pub(crate) escaped: Option<u64>,
    /// The frame focus was asked back in after that, for a field that never
    /// lost it.
    pub(crate) restoring: Option<u64>,
    /// The frame of a press that brings focus, which comes ahead of the caret
    /// the press places.
    pub(crate) pressed: Option<u64>,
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
            heard: false,
            escaped: None,
            restoring: None,
            pressed: None,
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

    /// How wide the draft is drawn on one line, its chips as chips and a file's
    /// with its glyph.
    pub fn width(&self, font: TextStyle) -> f32 {
        let wide = |text: &str, font| rune::text::measure(text, &[], font, None).0;
        let chip = TextStyle {
            size: font.size * CHIP_SCALE,
            ..font
        };
        // Rune's own room for a pill's picture.
        let glyph = |p: &Placed| match p.file() {
            Some(_) => (font.size * 0.95).round() + (font.size * 0.22).max(2.0),
            None => 0.0,
        };
        let run = |p: &Placed| match &p.label {
            Some(face) => wide(face, chip) + CHIP_PAD * 2.0 + glyph(p),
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
        (self.focused, self.held) = (true, true);
        self.restoring = None;
        tx.focus(field, false);
    }

    /// Scrolls the editor drawn under `field` to its caret. For after a draft
    /// was put in: what the reader types is followed without asking.
    pub fn reveal(&self, field: &str, tx: &mut Tx) {
        tx.scroll_into_view_in(format!("{field}/scroll"), format!("{field}/caret"));
    }

    /// Tells `then` how much room the draft takes in the editor drawn under
    /// `field`, once the frame that draws it is laid out.
    ///
    /// Without what is being composed, which Rune neither marks nor reports: ask
    /// again when it lands, and choose no other layout until then.
    pub fn measure<S: 'static>(field: &str, tx: &mut Tx, then: impl FnOnce(&mut S, Drawn, &mut Tx) + 'static) {
        let marks = ["text", "start", "end"].map(|mark| format!("{field}/{mark}"));
        tx.read_highlights_after_layout(format!("{field}/scroll"), marks, move |s: &mut S, read, tx| {
            let drawn = match &read.highlights[..] {
                [Some(text), Some(start), Some(end)] => Drawn::of(&text.lines, start.viewport_rect, end.viewport_rect),
                _ => Drawn::default(),
            };
            then(s, drawn, tx);
        });
    }

    /// Tells `then` where the first line of what [`Field::mark`](crate::Field::mark) marks
    /// begins, in the box drawn under `field`, once that frame is laid out.
    pub fn first_mark<S: 'static>(field: &str, tx: &mut Tx, then: impl FnOnce(&mut S, [f32; 2], &mut Tx) + 'static) {
        let mark = format!("{field}/mark");
        tx.read_highlights_after_layout(format!("{field}/scroll"), [mark], move |s: &mut S, read, tx| {
            if let Some([x, y, ..]) = read.highlights[0].as_ref().and_then(|m| m.lines.first()) {
                then(s, [*x, *y], tx);
            }
        });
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

    /// Moves what is selected to `at` in the drawn text, where a drag let it go.
    pub(crate) fn move_selection(&mut self, at: usize) {
        let (start, end) = self.selection();
        let tags = place((self.parse)(&self.value), None).into_iter();
        let tags: Vec<_> = tags.filter(|p| p.label.is_some()).map(|p| p.start..p.end()).collect();
        let to = drawn::value_at(&self.edit, at);
        if let Some((value, caret)) = move_text(&self.value, start..end, to, &tags) {
            self.set(value, caret);
        }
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
        // It holds what is drawn, and would put a chip's face back as text.
        self.edit.clear_history();
        (wrote, moved)
    }

    /// The field is about to take focus from a press at `at` in the drawn text,
    /// which `extends` the selection with Shift.
    pub(crate) fn press(&mut self, at: usize, extends: bool) {
        // As coming back by any other road, it starts from the caret alone.
        let here = drawn::drawn_at(&self.edit, self.caret);
        self.edit.set_caret(here);
        // Rune says nothing of a caret put where it was, and the tag it is on
        // would stay closed. A place inside a chip becomes one of its edges.
        let mut after = self.edit.clone();
        after.set_selection(if extends { here } else { at }, at);
        if after.range() == self.edit.range() {
            let away = if here == 0 { self.edit.text.len() } else { 0 };
            self.edit.set_selection(here, away);
        }
    }

    /// The field took or lost focus, by a press if `pressed`. Answers whether
    /// the caret moved.
    ///
    /// A press puts the caret down next, in the text as it is drawn now, so
    /// nothing may be redrawn under it, and what it lands in is opened after.
    pub(crate) fn focus_changed(&mut self, focused: bool, pressed: bool) -> bool {
        self.held = focused;
        if focused && pressed {
            self.focused = true;
            return false;
        }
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
        let now = place((self.parse)(&value), self.focused.then_some(caret));
        let was = std::mem::replace(&mut self.placed, now);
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
        // One reaching a chip opens it, and has to outlive that, or the
        // Backspace after a select all deletes nothing.
        let held = (self.focused && value == self.value && !self.edit.selected().is_empty())
            .then(|| [self.edit.anchor, self.edit.focus].map(|at| drawn::value_at(&self.edit, at)))
            .filter(|[anchor, focus]| *anchor.min(focus) == caret);
        if !right {
            if self.composing() {
                self.edit.replace_text(text);
            } else {
                // A drag goes on over this, from where it started. One tag at a
                // time: a start between two is lost in a change that spans both.
                if value == self.value && was.len() == self.placed.len() {
                    for i in (0..was.len()).filter(|&i| was[i].label != self.placed[i].label) {
                        let step = [&self.placed[..=i], &was[i + 1..]].concat();
                        self.edit.amend_text(drawn::draw(&step).0);
                    }
                }
                self.edit.amend_text(text);
                self.edit.clear_history();
            }
            self.edit.set_marks(marks);
        }
        if let Some([anchor, focus]) = held.filter(|_| !right) {
            let [anchor, focus] = [anchor, focus].map(|at| drawn::drawn_at(&self.edit, at));
            self.edit.set_selection(anchor, focus);
        } else if !right || caret != drawn::value_at(&self.edit, self.edit.range().0) {
            self.edit.set_caret(drawn::drawn_at(&self.edit, caret));
        }
        self.value = value;
        self.caret = caret;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Edit menu asks the field, not the editor, and would undo a chip into
    /// the text of its face.
    #[test]
    fn the_field_has_nothing_of_its_own_to_undo() {
        let mut editor = Editor::new(Rc::new(|text: &str| {
            ui_text::highlight::highlight_segments(text, &Default::default())
        }));
        editor.edit.insert("see @src/a.ts ");
        editor.edited();
        editor.edit.undo();
        assert_eq!(editor.edit.text, "see a.ts ");
        editor.edit.insert("now");
        editor.edited();
        editor.edit.undo();
        assert_eq!(editor.edit.text, "see a.ts now");
    }
}
