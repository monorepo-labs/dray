//! The editor on screen.

use std::collections::HashMap;
use std::rc::Rc;

use rune::{
    ClipboardContent, Color, El, Key, KeyEvent, KeyPlatform, Mods, PillStyle, ScrollSpec, Span, TextHighlight,
    TextStyle, Tx, col, row, text, text_input,
};
use ui_icons::file_pixels;
use ui_theme::{Theme, fade, radius, type_};

use crate::drawn::drawn_at;
use crate::{Editor, Paste};

/// A chip is a wider, denser mark than the words beside it, so its text is set
/// a notch under theirs to sit level.
pub(crate) const CHIP_SCALE: f32 = 0.94;
pub(crate) const CHIP_PAD: f32 = 4.0;

type Access<S> = Rc<dyn for<'a> Fn(&'a mut S) -> Option<&'a mut Editor>>;
type Hook<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type OnKey<S> = Rc<dyn Fn(&mut S, &KeyEvent, &mut Tx) -> bool>;
type OnPaste<S> = Rc<dyn Fn(&mut S, Paste, &mut Tx)>;
type OnFiles<S> = Rc<dyn Fn(&mut S, &ClipboardContent, &mut Tx) -> bool>;

/// An [`Editor`] drawn: text that grows to `rows` and then scrolls.
///
/// It draws no box of its own. Give focus to it with `tx.focus(key, false)`.
pub struct Field<'a, S: 'static> {
    key: String,
    editor: &'a Editor,
    access: Access<S>,
    placeholder: String,
    hint: Option<El>,
    font: TextStyle,
    rows: f32,
    padding: (f32, f32),
    mark: Option<usize>,
    on_change: Option<Hook<S>>,
    on_caret: Option<Hook<S>>,
    on_key: Option<OnKey<S>>,
    on_paste: Option<OnPaste<S>>,
    on_files: Option<OnFiles<S>>,
}

impl<'a, S: 'static> Field<'a, S> {
    /// `key` is this editor's own, as React's box has its session's: another
    /// editor under it would take over its focus, and neither would hear.
    /// `access` finds this same editor in the app's state, whichever is on
    /// screen by then, or `None` once it is gone.
    pub fn new(
        key: impl Into<String>,
        editor: &'a Editor,
        access: impl for<'b> Fn(&'b mut S) -> Option<&'b mut Editor> + 'static,
    ) -> Field<'a, S> {
        Field {
            key: key.into(),
            editor,
            access: Rc::new(access),
            placeholder: String::new(),
            hint: None,
            font: type_::PROMPT,
            rows: 10.0,
            padding: (0.0, 0.0),
            mark: None,
            on_change: None,
            on_caret: None,
            on_key: None,
            on_paste: None,
            on_files: None,
        }
    }

    /// Shown muted, cut to one line, while the draft is empty, and its name to a screen reader.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Drawn after the placeholder, which is then cut with an ellipsis before it:
    /// the key that takes it in.
    pub fn placeholder_key(mut self, key: Option<El>) -> Self {
        self.hint = key;
        self
    }

    pub fn font(mut self, font: TextStyle) -> Self {
        self.font = font;
        self
    }

    /// How tall it grows before it scrolls. Its padding counts, as in CSS.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows as f32;
        self
    }

    pub fn padding(mut self, x: f32, y: f32) -> Self {
        self.padding = (x, y);
        self
    }

    /// The reader changed the draft here: typed, cut, undid, or pasted with no
    /// [`Field::on_paste`] to wait for.
    pub fn on_change(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// The caret moved, by typing too.
    pub fn on_caret(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_caret = Some(Rc::new(f));
        self
    }

    /// A key before the editor sees it, undo aside. Answer true to keep it.
    ///
    /// Return is a line break and Escape nothing unless taken here. Escape goes
    /// no further than this, so it is this one's to pass on. One that moves the
    /// focus must be kept, or the editor takes the focus back.
    pub fn on_key(mut self, f: impl Fn(&mut S, &KeyEvent, &mut Tx) -> bool + 'static) -> Self {
        self.on_key = Some(Rc::new(f));
        self
    }

    /// Asks the clipboard for files before a paste lands as text. Reply with
    /// [`Editor::answer_paste`], and ask again for the paste it answers.
    pub fn on_paste(mut self, f: impl Fn(&mut S, Paste, &mut Tx) + 'static) -> Self {
        self.on_paste = Some(Rc::new(f));
        self
    }

    /// What was pasted, before the draft sees it. Answer true to keep it, as
    /// whoever holds attachments does and then says which text is to go in.
    pub fn on_files(mut self, f: impl Fn(&mut S, &ClipboardContent, &mut Tx) -> bool + 'static) -> Self {
        self.on_files = Some(Rc::new(f));
        self
    }

    /// Marks the draft from here on, for [`Editor::first_mark`] to find.
    pub fn mark(mut self, from: Option<usize>) -> Self {
        self.mark = from;
        self
    }

    pub fn build(mut self, look: &Theme) -> El {
        let line = self.font.line_height;
        let (px, py) = self.padding;
        let input = self.wire(self.paint(look)).px(px).py(py);
        // Not the field's own placeholder, which wraps. React's runs on and is cut
        // by the box: its `truncate` never bites on an absolute element.
        let empty = self.editor.is_empty() && !self.editor.composing();
        let hint = (empty && !self.placeholder.is_empty()).then(|| {
            let hint = text(self.placeholder.clone())
                .font(self.font)
                .color(look.c.muted_foreground)
                .nowrap();
            let hint = match self.hint.take() {
                Some(key) => row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(hint.min_w(0.0).shrink().truncate())
                    .child(key.shrink_by(0.0)),
                None => hint,
            };
            col()
                .absolute(0.0, py)
                .w_full()
                .px(px)
                .child(hint)
                .a11y_hidden()
                .inert()
        });
        let text = col()
            .w_full()
            .shrink()
            .max_h(self.rows * line)
            .scroll_margin(py)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().child(input).children(hint));
        look.scroll_box(format!("{}/scroll", self.key), text)
    }

    /// The text, its colours and its chips.
    fn paint(&self, look: &Theme) -> El {
        let edit = &self.editor.edit;
        let faces: Vec<_> = edit.pills().map(|(face, _)| face).collect();

        let mut spans = Vec::new();
        let mut chips = HashMap::new();
        let mut files = HashMap::new();
        let mut at = 0;
        let mut face = faces.iter();
        for p in self.editor.placed() {
            let color = p.run.kind.color().map(|name| look.var(name));
            if p.label.is_some() {
                let Some(face) = face.next() else { break };
                spans.push(Span::new(face.start, face.end).size(self.font.size * CHIP_SCALE));
                chips.insert(p.run.text.clone(), color.unwrap_or(look.c.foreground));
                if let Some(file) = p.file() {
                    files.insert(p.run.text.clone(), file);
                }
                at = face.end;
                continue;
            }
            let start = at;
            at += p.run.text.len();
            if let Some(color) = color {
                spans.push(Span::new(start, at).color(color));
            }
        }

        // Dark draws the accents brighter than the prose, so filled they carry
        // the page as ink. Light draws them darker, and a wash is enough.
        let (dark, page) = (look.dark, look.c.background);
        let style = move |id: &str| {
            let accent: Color = chips.get(id).copied().unwrap_or(page);
            let style = PillStyle::new().radius(radius::SM).pad_x(CHIP_PAD).margin_x(0.0);
            if dark {
                style.bg(accent).fg(page)
            } else {
                style.bg(fade(accent, 0.12)).fg(accent)
            }
        };
        // Unseen marks, for `Editor::reveal` and `Editor::measure` to find.
        let end = edit.text.len();
        let marks = [
            TextHighlight::caret(edit.range().0, Color::TRANSPARENT).key(format!("{}/caret", self.key)),
            TextHighlight::new(0..end, Color::TRANSPARENT).key(format!("{}/text", self.key)),
            TextHighlight::caret(0, Color::TRANSPARENT).key(format!("{}/start", self.key)),
            TextHighlight::caret(end, Color::TRANSPARENT).key(format!("{}/end", self.key)),
        ];
        let from = self.mark.map(|at| drawn_at(edit, at)..end);
        let marked = from.map(|from| TextHighlight::new(from, Color::TRANSPARENT).key(format!("{}/mark", self.key)));
        text_input(edit, self.font)
            .key(self.key.clone())
            .text_highlights(marks.into_iter().chain(marked))
            .reveal_caret_on_focus(true)
            .w_full()
            .wrap_anywhere()
            .color(look.c.foreground)
            .caret_color(look.c.foreground)
            .no_focus_ring()
            .label(self.placeholder.clone())
            .return_inserts_newline(true)
            .spans(spans)
            .no_wrap_ranges(faces)
            // `break-words`: a word wider than the box goes on over the next line.
            .wrap_anywhere()
            .pill_style(style)
            // What it stands for, as its face is not its path.
            .pill_copy_text(|id| Some(id.to_string()))
            .pill_image(move |id| file_pixels(files.get(id)?, false))
    }

    fn wire(&self, field: El) -> El {
        let edit = self.access.clone();
        let tell = Tell {
            access: self.access.clone(),
            on_change: self.on_change.clone(),
            on_caret: self.on_caret.clone(),
        };
        let (typed, moved, keyed, pasted, dropped) =
            (tell.clone(), tell.clone(), tell.clone(), tell.clone(), tell.clone());
        // With it Rune starts no drag of the selected text, so only while the
        // press is one that brings focus.
        let field = if self.editor.heard {
            field
        } else {
            let pressed = self.access.clone();
            field.on_input_press(move |s: &mut S, press, tx| {
                if let (Some(editor), Some(at)) = (pressed(s), press.offset()) {
                    editor.press(at, press.mods().shift);
                    editor.pressed = Some(tx.frame_id());
                }
                false
            })
        };
        let (on_key, on_paste, on_files) = (self.on_key.clone(), self.on_paste.clone(), self.on_files.clone());
        let (key, name, field_key) = (self.key.clone(), self.key.clone(), self.key.clone());

        field
            .on_edit_opt(move |s: &mut S| edit(s).map(|e| &mut e.edit))
            .on_input_change(move |s: &mut S, tx| typed.after(s, tx, Editor::edited))
            .on_input_selection(move |s: &mut S, tx| moved.after(s, tx, Editor::edited))
            .on_input_key(move |s: &mut S, ev, tx| {
                let Some(editor) = (keyed.access)(s) else { return false };
                editor.escaped = None;
                if let Some(back) = undo_key(ev) {
                    keyed.after(s, tx, |e| told(e, |e| if back { e.undo() } else { e.redo() }));
                    return true;
                }
                if on_key.as_ref().is_some_and(|f| f(s, ev, tx)) {
                    return true;
                }
                if (keyed.access)(s).is_some_and(|e| word_key(e, ev)) {
                    keyed.after(s, tx, Editor::edited);
                    if let Some(editor) = (keyed.access)(s) {
                        editor.reveal(&name, tx);
                    }
                    return true;
                }
                if ev.key == Key::Escape
                    && let Some(editor) = (keyed.access)(s)
                {
                    editor.escaped = Some(tx.frame_id());
                }
                false
            })
            .on_input_paste(move |s: &mut S, content, tx| {
                if on_files.as_ref().is_some_and(|f| f(s, content, tx)) {
                    return true;
                }
                let Some(editor) = (pasted.access)(s) else { return true };
                match &on_paste {
                    Some(ask) => {
                        if let Some(paste) = editor.hold_paste(content.text()) {
                            ask(s, paste, tx);
                        }
                    }
                    None => pasted.after(s, tx, |e| told(e, |e| e.insert(content.text()))),
                }
                true
            })
            // Rune would move a chip's face. Text from elsewhere goes in where the
            // caret is, as in React.
            .accepts_text_drop(false)
            .on_drop_text(move |s: &mut S, text, tx| {
                let Some(editor) = (dropped.access)(s) else { return };
                let (start, end) = editor.selection();
                let own = start < end && editor.value()[start..end] == *text;
                let Some(to) = tx.drop_point().filter(|_| own) else {
                    return dropped.after(s, tx, |e| told(e, |e| e.insert(text)));
                };
                let dropped = dropped.clone();
                tx.text_offset_at(field_key.clone(), to.x, to.y, move |s: &mut S, at, tx| {
                    if let Some(at) = at {
                        dropped.after(s, tx, |e| told(e, |e| e.move_selection(at)));
                    }
                });
            })
            .on_focus_change(move |s: &mut S, on, tx| {
                let Some(editor) = (tell.access)(s) else { return };
                let now = tx.frame_id();
                editor.heard = on;
                if !on && editor.escaped.take() == Some(now) {
                    editor.restoring = Some(now);
                    tx.focus(key.clone(), false);
                    return;
                }
                // It lands on the next frame, or the field has gone.
                if editor.restoring.take().is_some_and(|asked| now <= asked + 1) && on {
                    return;
                }
                let pressed = editor.pressed.take() == Some(now);
                if std::mem::take(&mut editor.paste_on_focus) && on {
                    tx.request_paste();
                }
                tell.after(s, tx, |e| (false, e.focus_changed(on, pressed)));
            })
    }
}

/// Whether a key is undo (`Some(true)`) or redo. The editor answers both even
/// with nowhere to go, since Rune's own stack holds what is drawn.
fn undo_key(ev: &KeyEvent) -> Option<bool> {
    let held = ev.mods.cmd || ev.mods.ctrl || ev.mods.logo;
    let z = match &ev.key {
        Key::Command(c) => *c == 'z',
        Key::Text(text) => held && text.eq_ignore_ascii_case("z"),
        _ => false,
    };
    z.then_some(!ev.mods.shift)
}

/// A move or a delete by a word where Linux's pages differ from Rune: forward it
/// ends with the word and not at the next, as on a Mac, and back over spaces it
/// takes the chip before them too.
fn word_key(editor: &mut Editor, ev: &KeyEvent) -> bool {
    if !cfg!(target_os = "linux") || !ev.mods.ctrl || ev.mods.alt || ev.mods.logo || editor.composing() {
        return false;
    }
    let edit = &mut editor.edit;
    match ev.key {
        Key::Right | Key::Delete => {
            let mods = Mods {
                alt: true,
                shift: ev.mods.shift,
                ..Mods::NONE
            };
            let key = ev.key.clone();
            edit.key_in_on(&KeyEvent { key, mods }, None, KeyPlatform::Mac);
        }
        Key::Left | Key::Backspace => {
            let before = edit.text[..edit.focus].trim_end_matches(' ').len();
            let chip = before < edit.focus && edit.pills().any(|(face, _)| face.end == before);
            if !chip || (ev.key == Key::Backspace && edit.range().0 < edit.range().1) {
                return false;
            }
            edit.key(ev, None);
            edit.key(ev, None);
        }
        _ => return false,
    }
    true
}

/// Runs `act` and answers whether the draft changed, and whether the caret moved.
fn told<R>(editor: &mut Editor, act: impl FnOnce(&mut Editor) -> R) -> (bool, bool) {
    let (value, caret) = (editor.value().to_string(), editor.caret());
    act(editor);
    (value != editor.value(), caret != editor.caret())
}

/// Tells the owner what an edit did.
struct Tell<S: 'static> {
    access: Access<S>,
    on_change: Option<Hook<S>>,
    on_caret: Option<Hook<S>>,
}

impl<S> Clone for Tell<S> {
    fn clone(&self) -> Self {
        Tell {
            access: self.access.clone(),
            on_change: self.on_change.clone(),
            on_caret: self.on_caret.clone(),
        }
    }
}

impl<S> Tell<S> {
    fn after(&self, s: &mut S, tx: &mut Tx, act: impl FnOnce(&mut Editor) -> (bool, bool)) {
        let Some(editor) = (self.access)(s) else { return };
        let (wrote, moved) = act(editor);
        if wrote && let Some(f) = &self.on_change {
            f(s, tx);
        }
        if moved && let Some(f) = &self.on_caret {
            f(s, tx);
        }
    }
}
