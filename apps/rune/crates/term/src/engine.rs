//! The emulator and everything about it that isn't drawn: what a program
//! printed, what is selected, where the view is scrolled to. No I/O: what must
//! leave comes back as [`Out`].

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{GridRow, KeyEvent, KeyPlatform, Mods, Tx};
use terminal::ffi::{GHOSTTY_MODE_BRACKETED_PASTE, GHOSTTY_MODE_DECCKM, GHOSTTY_MODE_FOCUS_EVENT};
use terminal::{CursorShape, Rgb, ScrollOp, TerminalRow, TerminalSnapshot, VtCore};

use crate::buffer::{Buffer, Line};
use crate::keys::{self, Outcome, Press};
use crate::links::{self, Link};
use crate::metrics::{Metrics, Size};
use crate::mouse::{Action, Button, Event, FAST_SCROLL, Mouse};
use crate::rows;
use crate::scan::{Modes, Scanner};
use crate::select::{self, Point, Range, Selection};
use crate::theme::Theme;

/// Lines kept above the screen.
const SCROLLBACK: usize = 2000;
/// What the emulator is asked to keep. It counts in bytes and lets go a page at
/// a time, so it is asked for more and only the last of it is shown.
const KEPT: usize = 2 * SCROLLBACK;
/// How long a program may hold the screen still with synchronized output.
pub const HOLD: Duration = Duration::from_millis(1000);
/// An Alt+click is one let go within this, in seconds.
const CLICK: f64 = 0.5;
/// The scrollbar's shortest thumb.
const THUMB: f32 = 20.0;

/// What leaves the terminal.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// For the shell.
    Data(String),
    /// A link pressed, and the keys held as it was.
    Link(String, Mods),
}

/// The cursor, and the cell it covers in its colours.
pub struct Caret {
    pub col: u16,
    pub row: u16,
    pub width: u16,
    pub shape: CursorShape,
    pub color: Rgb,
    pub cell: GridRow,
}

/// The scrollbar's showing, and since when.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Bar {
    #[default]
    Hidden,
    /// Held up by the pointer.
    Held,
    /// Up for a moment.
    Flash,
    Leaving,
}

#[derive(Clone, Debug, PartialEq)]
enum Gesture {
    Select {
        since: f64,
        past: isize,
    },
    Report(Button),
    /// The thumb, the row it was taken at and where the pointer was.
    Scroll {
        top: f32,
        y: f32,
    },
}

type RowKey = (u64, Option<(usize, usize)>);

pub struct Core {
    vt: VtCore,
    pub theme: Theme,
    /// The colours drawn with, which a program may have changed.
    pub painted: Theme,
    pub metrics: Metrics,
    pub size: Size,
    frame: Option<Arc<TerminalSnapshot>>,
    dirty: bool,
    held: Option<Instant>,
    scanner: Scanner,
    modes: Modes,
    mouse: Mouse,
    selection: Selection,
    gesture: Option<Gesture>,
    alt: bool,
    pub focused: bool,
    /// No cursor is drawn until the terminal is first typed in.
    pub started: bool,
    /// Restarts the cursor's blink each time it changes.
    pub blink: u64,
    cursor: (u16, u16),
    pointer: Option<(f32, f32)>,
    pub link: Option<Link>,
    pressed: Option<Link>,
    pub preedit: Option<String>,
    /// Alt is down, so a drag would select a block.
    pub alt_held: bool,
    /// Where the wheel has scrolled to, between rows and all.
    top: f32,
    extent: (usize, usize),
    pub bar: (Bar, bool, u64),
    bar_at: Instant,
    rows: HashMap<RowKey, Rc<GridRow>>,
}

impl Core {
    pub fn new(theme: Theme) -> Core {
        let size = Size { rows: 24, cols: 80 };
        Core {
            vt: emulator(size, Metrics::new(1.0), &theme),
            painted: theme.clone(),
            theme,
            metrics: Metrics::new(1.0),
            size,
            frame: None,
            dirty: true,
            held: None,
            scanner: Scanner::default(),
            modes: Modes::default(),
            mouse: Mouse::default(),
            selection: Selection::default(),
            gesture: None,
            alt: false,
            focused: false,
            started: false,
            blink: 0,
            cursor: (0, 0),
            pointer: None,
            link: None,
            pressed: None,
            preedit: None,
            alt_held: false,
            top: 0.0,
            extent: (0, 0),
            bar: (Bar::Hidden, false, 0),
            bar_at: Instant::now(),
            rows: HashMap::new(),
        }
    }

    /// Takes a program's output. Answers what the terminal says back to it.
    pub fn write(&mut self, bytes: &[u8]) -> Vec<Out> {
        let anchor = self.anchor();
        let listening = self.modes.protocol;
        self.modes.reset = false;
        self.scanner.feed(bytes, &mut self.modes);
        self.vt.feed(bytes);
        self.vt.take_events();
        self.dirty = true;
        let reset = self.modes.reset;
        if reset {
            self.mouse.reset();
        }
        (self.mouse.protocol, self.mouse.encoding) = (self.modes.protocol, self.modes.encoding);
        let taken = self.mouse.active() && self.modes.protocol != listening;
        self.held = match self.vt.render_held() {
            true => self.held.or_else(|| Some(Instant::now())),
            false => None,
        };
        let now = self.vt.snapshot();
        if reset || taken || now.alt_screen != self.alt {
            self.unselect();
        } else if let Some(anchor) = anchor {
            let lines = bytes.iter().filter(|b| **b == b'\n').count();
            self.follow(anchor, lines);
        }
        // xterm.js shows a cursor to one never focused once a program takes the screen.
        self.started |= now.alt_screen != self.alt;
        self.alt = now.alt_screen;
        self.release(false);
        self.settle();
        self.replies()
    }

    /// [`Core::write`] for output drawn again, whose questions were answered long ago.
    pub fn replay(&mut self, bytes: &[u8]) -> Vec<Out> {
        self.write(bytes);
        Vec::new()
    }

    /// Draws on after a hold the program never let go of. True where one is still on.
    pub fn release(&mut self, force: bool) -> bool {
        if force || self.held.is_some_and(|since| since.elapsed() >= HOLD) {
            self.vt.clear_render_hold();
            self.held = None;
        }
        self.held.is_some()
    }

    fn replies(&mut self) -> Vec<Out> {
        let bytes = self.vt.take_pty_writes();
        match bytes.is_empty() {
            true => Vec::new(),
            false => vec![Out::Data(String::from_utf8_lossy(&bytes).into_owned())],
        }
    }

    /// What tells, after a write, how far the text under a selection moved.
    fn anchor(&mut self) -> Option<Anchor> {
        self.selection.start?;
        if self.alt {
            let rows = self.vt.snapshot();
            return Some(Anchor::Rows(rows.screen_rows.iter().map(|r| r.content_hash).collect()));
        }
        let mut screen = self.screen();
        let row = (screen.total - screen.rows).saturating_sub(1);
        Some(Anchor::Row(row, screen.raw(row)?.id))
    }

    /// Moves the selection with the text it is on, `lines` having been written.
    fn follow(&mut self, anchor: Anchor, lines: usize) {
        let trimmed = match anchor {
            Anchor::Row(row, id) => {
                let before = self.floor_of(row + 1 + self.size.rows as usize);
                let mut screen = self.screen();
                let from = row.min(screen.total - 1);
                let now = (0..=from).rev().find(|&r| screen.raw(r).is_some_and(|r| r.id == id));
                let floor = screen.floor;
                drop(screen);
                // None: more went by at once than is kept, the selection with it.
                now.map(|now| row - now + floor.saturating_sub(before))
            }
            // Rows are told by their text here: ids stay with the place.
            Anchor::Rows(old) => {
                let snap = self.vt.snapshot();
                let range = self.selected().map_or(0..0, |r| r.rows(old.len()));
                let same = |rows: std::ops::Range<usize>, up: usize| {
                    !rows.is_empty()
                        && rows
                            .into_iter()
                            .all(|r| old[r] == snap.screen_rows[r - up].content_hash)
                };
                let shifts = 0..old.len().min(lines + 1);
                let seen = |&up: &usize| same(range.start.max(up)..range.end, up);
                // Out of sight, by where the rows below it went.
                let gone = |&up: &usize| up >= range.end && same(up..old.len(), up);
                let up = shifts.clone().find(seen).or_else(|| shifts.clone().find(gone));
                up.or((lines < old.len()).then_some(0))
            }
        };
        match trimmed {
            Some(0) => {}
            Some(rows) => self.selection.trim(rows as isize),
            None => self.unselect(),
        }
    }

    fn floor_of(&self, total: usize) -> usize {
        total.saturating_sub(self.size.rows as usize + SCROLLBACK)
    }

    fn screen(&mut self) -> Screen<'_> {
        let snap = self.vt.snapshot();
        let (rows, cols) = (self.size.rows as usize, self.size.cols as usize);
        let total = (snap.scrollbar.total as usize).max(rows);
        let mut screen = Screen {
            floor: self.floor_of(total),
            home: (!snap.scrollbar.at_bottom).then_some(snap.scrollbar.offset as usize),
            vt: &mut self.vt,
            cols,
            rows,
            total,
            moved: false,
            seen: HashMap::new(),
        };
        screen.keep(&snap);
        screen
    }

    /// Keeps the view within the rows shown, and the scrollbar told of a change.
    fn settle(&mut self) {
        let snap = self.vt.snapshot();
        let total = (snap.scrollbar.total as usize).max(self.size.rows as usize);
        let floor = self.floor_of(total);
        let mut offset = snap.scrollbar.offset as usize;
        if offset < floor {
            self.vt.scroll(ScrollOp::Row(floor));
            offset = floor;
            self.dirty = true;
        }
        let extent = (total - floor, offset - floor);
        if extent != self.extent {
            self.extent = extent;
            let h = self.metrics.h();
            if (self.top / h).round() as usize != extent.1 {
                self.top = extent.1 as f32 * h;
            }
            self.flash();
        }
        self.hover();
    }

    /// The screen to draw, the last one while a program holds it.
    pub fn frame(&mut self) -> Arc<TerminalSnapshot> {
        match &self.frame {
            Some(frame) if !self.dirty || self.held.is_some() => frame.clone(),
            _ => {
                let frame = self.vt.snapshot();
                self.dirty = false;
                let at = (frame.cursor.col, frame.cursor.row);
                if at != self.cursor {
                    self.cursor = at;
                    self.blink += 1;
                }
                self.frame = Some(frame.clone());
                frame
            }
        }
    }

    /// The screen's rows, those unchanged since the last drawing handed back as they were.
    pub fn grid(&mut self) -> Vec<Rc<GridRow>> {
        let frame = self.frame();
        let cols = self.size.cols as usize;
        let range = self.selected();
        let painted = Theme {
            background: frame.bg,
            foreground: frame.fg,
            ..self.theme.clone()
        };
        if painted != self.painted {
            self.rows.clear();
            self.painted = painted;
        }
        let look = rows::Look {
            theme: &self.painted,
            metrics: self.metrics,
            cols,
            selected: None,
        };
        let mut kept = HashMap::with_capacity(frame.screen_rows.len());
        let first = self.extent.1 as isize;
        let drawn = frame
            .screen_rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let selected = range.and_then(|r| r.on(first + i as isize, cols));
                let key = (row.content_hash, selected);
                let old = kept.get(&key).cloned().or_else(|| self.rows.remove(&key));
                let built = old.unwrap_or_else(|| Rc::new(rows::build(row, rows::Look { selected, ..look })));
                kept.insert(key, built.clone());
                built
            })
            .collect();
        self.rows = kept;
        drawn
    }

    /// The cursor, while one shows.
    pub fn caret(&mut self) -> Option<Caret> {
        let frame = self.frame();
        let cursor = frame.cursor;
        if !(self.started && cursor.visible && cursor.in_viewport) {
            return None;
        }
        let (col, row) = (cursor.col.min(self.size.cols - 1), cursor.row);
        let on = frame.screen_rows.get(row as usize).map(|r| &**r);
        Some(Caret {
            col,
            row,
            width: rows::cursor_width(on, col as usize) as u16,
            shape: self.modes.shape,
            color: frame.cursor_color,
            cell: rows::cursor(on, col as usize, &self.theme, frame.cursor_color, self.metrics),
        })
    }

    /// Whether the cursor blinks.
    pub fn blinks(&self) -> bool {
        self.modes.blinks()
    }

    /// The cell the cursor is on, seen or not.
    pub fn cursor_cell(&self) -> (usize, usize) {
        (self.cursor.0.min(self.size.cols - 1) as usize, self.cursor.1 as usize)
    }

    /// Everything gone, as a new terminal at the same size.
    pub fn reset(&mut self) {
        self.vt = emulator(self.size, self.metrics, &self.theme);
        self.scanner = Scanner::default();
        self.modes.clear();
        self.mouse.reset();
        self.unselect();
        self.held = None;
        self.dirty = true;
        self.alt = false;
        self.settle();
    }

    pub fn set_theme(&mut self, theme: Theme) {
        if self.theme != theme {
            self.vt.set_theme(theme.core());
            self.theme = theme;
            self.rows.clear();
            self.dirty = true;
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        let metrics = Metrics::new(scale);
        if metrics != self.metrics {
            self.metrics = metrics;
            self.rows.clear();
        }
    }

    /// Sizes the grid to `size`.
    pub fn resize(&mut self, size: Size) -> Vec<Out> {
        if size == self.size {
            return Vec::new();
        }
        if size.rows != self.size.rows {
            self.unselect();
        }
        self.size = size;
        let m = self.metrics;
        self.vt.resize(size.cols, size.rows, m.cell_w as u32, m.cell_h as u32);
        self.rows.clear();
        self.frame = None;
        self.dirty = true;
        self.settle();
        self.replies()
    }

    /// Typed, pasted or pressed: the view goes back to the newest line and nothing stays selected.
    pub fn input(&mut self, text: String) -> Vec<Out> {
        self.scroll_to(usize::MAX);
        self.unselect();
        vec![Out::Data(text)]
    }

    pub fn paste(&mut self, text: &str) -> Vec<Out> {
        if text.is_empty() {
            return Vec::new();
        }
        let bracketed = self.vt.mode_enabled(GHOSTTY_MODE_BRACKETED_PASTE);
        self.input(keys::pasted(text, bracketed))
    }

    /// What a key does here.
    pub fn key(&mut self, event: &KeyEvent, tx: &Tx) -> Outcome {
        let press = Press::read(event, tx);
        self.started = true;
        self.blink += 1;
        let app_cursor = self.vt.mode_enabled(GHOSTTY_MODE_DECCKM);
        keys::evaluate(&press, app_cursor, tx.key_platform())
    }

    pub fn page(&mut self, pages: isize) {
        let rows = pages * (self.size.rows as isize - 1);
        self.scroll_to(self.extent.1.saturating_add_signed(rows));
    }

    pub fn select_all(&mut self) {
        self.selection.all = true;
    }

    fn unselect(&mut self) {
        self.selection.clear();
        if matches!(self.gesture, Some(Gesture::Select { .. })) {
            self.gesture = None;
        }
    }

    fn selected(&self) -> Option<Range> {
        self.selection.range(self.size.cols as usize, self.extent.0)
    }

    /// The text selected.
    pub fn text(&mut self) -> String {
        let range = self.selected();
        let text = range.map_or(String::new(), |r| r.text(&mut self.screen()));
        self.dirty = true;
        text
    }

    /// The keyboard came or went. A program that asked is told.
    pub fn focus(&mut self, on: bool) -> Vec<Out> {
        if self.focused == on {
            return Vec::new();
        }
        self.focused = on;
        self.started |= on;
        self.blink += 1;
        if !on {
            self.preedit = None;
        }
        match self.vt.mode_enabled(GHOSTTY_MODE_FOCUS_EVENT) {
            true => vec![Out::Data(if on { "\x1b[I" } else { "\x1b[O" }.into())],
            false => Vec::new(),
        }
    }
}

/// The pointer.
impl Core {
    /// Columns and rows from zero under a point, as `getCoords` rounds them.
    fn cell_at(&self, x: f32, y: f32, selecting: bool) -> (usize, usize) {
        let (w, h) = (self.metrics.w(), self.metrics.h());
        let x = if selecting { x + w / 2.0 } else { x };
        let last = self.size.cols as f32 + if selecting { 1.0 } else { 0.0 };
        let col = (x / w).ceil().clamp(1.0, last);
        let row = (y / h).ceil().clamp(1.0, self.size.rows as f32);
        (col as usize - 1, row as usize - 1)
    }

    fn point(&self, x: f32, y: f32, selecting: bool) -> Point {
        let (col, row) = self.cell_at(x, y, selecting);
        (col as isize, (row + self.extent.1) as isize)
    }

    fn report(&mut self, x: f32, y: f32, button: Button, action: Action, mods: Held) -> Vec<Out> {
        let (cols, rows) = (self.size.cols as usize, self.size.rows as usize);
        let (w, h) = (self.metrics.w(), self.metrics.h());
        let x = x.clamp(0.0, cols as f32 * w - 1.0);
        let y = y.clamp(0.0, rows as f32 * h - 1.0);
        let event = Event {
            col: (x / w) as usize,
            row: (y / h) as usize,
            x: x as i64,
            y: y as i64,
            button,
            action,
            ctrl: mods.ctrl,
            alt: mods.alt,
            shift: mods.shift,
        };
        match self.mouse.report(event, cols, rows) {
            Some(text) => self.input(text),
            None => Vec::new(),
        }
    }

    /// A button went down. True where it began a selection.
    pub fn down(&mut self, (x, y): (f32, f32), button: Button, clicks: u32, mods: Held, now: f64) -> (Vec<Out>, bool) {
        self.moved(x, y);
        self.pressed = self.link.clone();
        let forced = mods.shift && !mods.mac;
        if self.mouse.active() && !forced {
            self.gesture = Some(Gesture::Report(button));
            return (self.report(x, y, button, Action::Down, mods), false);
        }
        let at = self.point(x, y, true);
        let cols = self.size.cols as usize;
        let link = self.link.as_ref().map(|l| (l.start, l.len(cols)));
        let mut selection = std::mem::take(&mut self.selection);
        match button {
            Button::Right if mods.mac => selection.right(at, link, &mut self.screen()),
            Button::Left => {
                let extend = mods.shift && !self.mouse.active();
                match clicks {
                    _ if extend => selection.extend(at),
                    1 => selection.click(at, mods.alt, &mut self.screen()),
                    2 => selection.double(at, link, &mut self.screen()),
                    3 => selection.triple(at, &mut self.screen()),
                    _ => {}
                }
                self.gesture = Some(Gesture::Select { since: now, past: 0 });
            }
            _ => {}
        }
        self.selection = selection;
        self.dirty = true;
        (Vec::new(), true)
    }

    /// The pointer moved with a button down. True where the drag asks to be heard again.
    pub fn drag(&mut self, x: f32, y: f32, mods: Held, again: bool) -> (Vec<Out>, bool) {
        match self.gesture.clone() {
            Some(Gesture::Report(button)) => (self.report(x, y, button, Action::Move, mods), false),
            Some(Gesture::Scroll { top, y: from }) => {
                let (_, ratio) = self.thumb().unwrap_or((0.0, 1.0));
                self.scroll_px(top + (y - from) / ratio);
                (Vec::new(), false)
            }
            Some(Gesture::Select { since, past }) => {
                let mut selection = std::mem::take(&mut self.selection);
                let mut next = past;
                if again && past != 0 {
                    self.scroll_to(self.extent.1.saturating_add_signed(past));
                    let top = self.extent.1 as isize;
                    selection.scrolled(past, top, &self.screen());
                } else {
                    let height = self.size.rows as f32 * self.metrics.h();
                    next = select::scroll_speed(y, height);
                    let at = self.point(x, y, true);
                    selection.drag(at, next, &mut self.screen());
                }
                self.selection = selection;
                self.gesture = Some(Gesture::Select { since, past: next });
                self.dirty = true;
                (Vec::new(), next != 0)
            }
            None => (Vec::new(), false),
        }
    }

    /// The press was taken away: nothing it began opens or walks.
    pub fn forget_press(&mut self) {
        self.pressed = None;
        if let Some(Gesture::Select { since, .. }) = &mut self.gesture {
            *since = f64::NEG_INFINITY;
        }
    }

    /// A button came up.
    pub fn up(&mut self, x: f32, y: f32, mods: Held, keys: Mods, now: f64) -> Vec<Out> {
        self.moved(x, y);
        let mut out = Vec::new();
        let primary = match self.gesture.take() {
            Some(Gesture::Report(button)) => {
                if self.mouse.wants_release() {
                    out = self.report(x, y, button, Action::Up, mods);
                }
                button == Button::Left
            }
            Some(Gesture::Select { since, .. }) => {
                let quick = now - since < CLICK && mods.alt;
                if quick && self.text().encode_utf16().count() <= 1 {
                    out = self.walk(x, y);
                }
                true
            }
            Some(Gesture::Scroll { .. }) | None => false,
        };
        let pressed = self.pressed.take();
        if let Some(link) = self.link.clone().filter(|l| primary && Some(l) == pressed.as_ref()) {
            out.push(Out::Link(link.url, keys));
        }
        out
    }

    /// Alt+click: the shell's cursor walks to the cell.
    fn walk(&mut self, x: f32, y: f32) -> Vec<Out> {
        if self.scrolled_up() {
            return Vec::new();
        }
        let (col, row) = self.cell_at(x, y, false);
        self.frame();
        let from = (self.cursor.0 as isize, self.cursor.1 as isize);
        let app_cursor = self.vt.mode_enabled(GHOSTTY_MODE_DECCKM);
        let (alt, top) = (self.alt, self.extent.1 as isize);
        let to = (col as isize, row as isize);
        let keys = select::walk(from, to, alt, app_cursor, top, &mut self.screen());
        self.dirty = true;
        self.input(keys)
    }

    /// The pointer moved with nothing held.
    pub fn over(&mut self, x: f32, y: f32, mods: Held) -> Vec<Out> {
        self.moved(x, y);
        match self.mouse.active() {
            true => self.report(x, y, Button::None, Action::Move, mods),
            false => Vec::new(),
        }
    }

    fn moved(&mut self, x: f32, y: f32) {
        let new = self
            .pointer
            .is_none_or(|(a, b)| self.cell_at(a, b, false) != self.cell_at(x, y, false));
        self.pointer = Some((x, y));
        if new {
            self.hover();
        }
    }

    pub fn entered(&mut self, on: bool) {
        if !on {
            self.pointer = None;
            self.hover();
        }
        if !matches!(self.gesture, Some(Gesture::Scroll { .. })) {
            self.show_bar(if on { Bar::Held } else { Bar::Leaving });
        }
    }

    /// Finds the link under the pointer.
    fn hover(&mut self) {
        self.link = self.pointer.and_then(|(x, y)| {
            let (col, row) = self.cell_at(x, y, false);
            let at = self.point(x, y, false);
            let snap = self.vt.snapshot();
            // One it won't open may still hold an address in its text.
            if let Some(url) = snap
                .hyperlink_at(col as u16, row as u16)
                .filter(|url| links::opens(url))
            {
                let same = |c: &usize| snap.hyperlink_at(*c as u16, row as u16) == Some(url);
                let from = (0..col).rev().take_while(same).last().unwrap_or(col);
                let to = (col..self.size.cols as usize).take_while(same).last();
                return Some(Link {
                    start: (from as isize, at.1),
                    end: (to.unwrap_or(col) as isize + 1, at.1),
                    url: url.to_string(),
                });
            }
            let found = links::find(at.1, &mut self.screen());
            found.into_iter().find(|l| l.contains(at))
        });
    }

    /// The pointer's shape: whether over a link, and whether a program has the mouse.
    pub fn pointing(&self) -> (bool, bool) {
        (self.link.is_some(), self.mouse.active())
    }

    /// The hovered link's columns on each row in view.
    pub fn link_runs(&self) -> Vec<(usize, usize, usize)> {
        let Some(link) = &self.link else {
            return Vec::new();
        };
        let cols = self.size.cols as usize;
        (0..self.size.rows as usize)
            .filter_map(|row| {
                let (a, b) = link.on((row + self.extent.1) as isize, cols)?;
                Some((row, a, b))
            })
            .collect()
    }
}

/// Scrolling.
impl Core {
    fn scrolled_up(&self) -> bool {
        self.extent.1 + (self.size.rows as usize) < self.extent.0
    }

    /// Puts `row` of the rows shown at the top, or the nearest that can be.
    fn scroll_to(&mut self, row: usize) {
        let bottom = self.extent.0.saturating_sub(self.size.rows as usize);
        let row = row.min(bottom);
        if row == self.extent.1 {
            return;
        }
        let floor = self.floor();
        self.vt.scroll(match row == bottom {
            true => ScrollOp::Bottom,
            false => ScrollOp::Row(floor + row),
        });
        self.dirty = true;
        self.settle();
    }

    fn floor(&mut self) -> usize {
        self.screen().floor
    }

    fn scroll_px(&mut self, top: f32) {
        let h = self.metrics.h();
        let bottom = self.extent.0.saturating_sub(self.size.rows as usize) as f32 * h;
        let top = top.clamp(0.0, bottom);
        if top != self.top {
            self.top = top;
            self.flash();
            self.scroll_to((top / h).round() as usize);
        }
    }

    /// Turns the wheel: `units` notches down, forty points of a trackpad making one.
    pub fn wheel(&mut self, x: f32, y: f32, units: f32, sideways: bool, mods: Held) -> Vec<Out> {
        let fast = mods.alt || mods.ctrl;
        if self.mouse.wants_wheel() || self.alt {
            let h = self.metrics.h();
            if self.mouse.wheel_lines(units * 40.0, h, mods.shift, fast) == 0.0 {
                return Vec::new();
            }
            let down = units > 0.0;
            if self.mouse.wants_wheel() {
                let action = if down { Action::Down } else { Action::Up };
                return self.report(x, y, Button::Wheel, action, mods);
            }
            let lead = match self.vt.mode_enabled(GHOSTTY_MODE_DECCKM) {
                true => "\x1bO",
                false => "\x1b[",
            };
            return self.input(format!("{lead}{}", if down { 'B' } else { 'A' }));
        }
        if sideways || (mods.shift && !mods.mac) {
            return Vec::new();
        }
        let by = 50.0 * if mods.alt { units * FAST_SCROLL } else { units };
        let by = if by < 0.0 { by.floor() } else { by.ceil() };
        self.scroll_px(self.top + by);
        Vec::new()
    }

    /// The scrollbar's thumb: its height, and points of it a point scrolled. `None` with nothing to scroll.
    fn thumb(&self) -> Option<(f32, f32)> {
        let h = self.metrics.h();
        let seen = self.size.rows as f32 * h;
        let whole = self.extent.0 as f32 * h;
        if whole <= seen {
            return None;
        }
        let thumb = (seen * seen / whole).floor().max(THUMB).round();
        Some((thumb, (seen - thumb) / (whole - seen)))
    }

    /// Where the thumb is and how tall.
    pub fn thumb_rect(&self) -> Option<(f32, f32)> {
        let (thumb, ratio) = self.thumb()?;
        Some(((self.top * ratio).round(), thumb))
    }

    /// Takes hold of the scrollbar, a press off its thumb bringing the thumb there.
    pub fn grab(&mut self, y: f32) {
        let Some((thumb, ratio)) = self.thumb() else {
            return;
        };
        let at = (self.top * ratio).round();
        if !(at..at + thumb).contains(&y) {
            self.scroll_px((y - thumb / 2.0) / ratio);
        }
        self.gesture = Some(Gesture::Scroll { top: self.top, y });
        self.show_bar(Bar::Held);
    }

    pub fn grabbed(&self) -> bool {
        matches!(self.gesture, Some(Gesture::Scroll { .. }))
    }

    /// Lets go of the scrollbar.
    pub fn let_go(&mut self, inside: bool) {
        self.gesture = None;
        self.show_bar(if inside { Bar::Held } else { Bar::Leaving });
    }

    fn flash(&mut self) {
        if self.bar.0 != Bar::Held {
            self.show_bar(Bar::Flash);
        }
    }

    /// Changes how the scrollbar shows. One already up doesn't fade in again.
    fn show_bar(&mut self, bar: Bar) {
        let up = match self.bar.0 {
            Bar::Held => true,
            Bar::Flash => self.bar_at.elapsed() < Duration::from_millis(500),
            _ => false,
        };
        if bar == self.bar.0 && bar != Bar::Flash || bar == Bar::Leaving && !up {
            return;
        }
        self.bar = (bar, up, self.bar.2 + 1);
        self.bar_at = Instant::now();
    }
}

/// Keys held in a mouse event, by the names a browser gives them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    /// On a Mac, whose terminal has other habits.
    pub mac: bool,
}

impl Held {
    pub fn read(mods: Mods, platform: KeyPlatform) -> Held {
        let mac = platform == KeyPlatform::Mac;
        Held {
            shift: mods.shift,
            alt: mods.alt,
            ctrl: mods.ctrl || (!mac && mods.cmd),
            mac,
        }
    }
}

fn emulator(size: Size, m: Metrics, theme: &Theme) -> VtCore {
    let mut vt =
        VtCore::new(size.cols, size.rows, KEPT, theme.core()).expect("the terminal emulator has memory for one more");
    vt.resize(size.cols, size.rows, m.cell_w as u32, m.cell_h as u32);
    vt
}

/// The emulator's rows by number, those out of view read by scrolling to them
/// and back.
/// See [`Core::anchor`].
enum Anchor {
    /// A row of the scrollback, and its id.
    Row(usize, u128),
    /// What each row of a screen without one held.
    Rows(Vec<u64>),
}

struct Screen<'a> {
    vt: &'a mut VtCore,
    cols: usize,
    rows: usize,
    total: usize,
    /// The first row shown.
    floor: usize,
    /// Where the view was, unless at the bottom.
    home: Option<usize>,
    moved: bool,
    seen: HashMap<usize, Arc<TerminalRow>>,
}

impl Screen<'_> {
    fn keep(&mut self, snap: &TerminalSnapshot) {
        let offset = snap.scrollbar.offset as usize;
        for (i, row) in snap.screen_rows.iter().enumerate() {
            self.seen.insert(offset + i, row.clone());
        }
    }

    fn raw(&mut self, row: usize) -> Option<Arc<TerminalRow>> {
        if row >= self.total {
            return None;
        }
        if !self.seen.contains_key(&row) {
            self.moved = true;
            self.vt.scroll(ScrollOp::Row(row / self.rows * self.rows));
            let snap = self.vt.snapshot();
            self.keep(&snap);
        }
        self.seen.get(&row).cloned()
    }
}

impl Drop for Screen<'_> {
    fn drop(&mut self) {
        if self.moved {
            self.vt.scroll(match self.home {
                Some(row) => ScrollOp::Row(row),
                None => ScrollOp::Bottom,
            });
        }
    }
}

impl Buffer for Screen<'_> {
    fn cols(&self) -> usize {
        self.cols
    }

    fn rows(&self) -> usize {
        self.rows
    }

    fn len(&self) -> usize {
        self.total - self.floor
    }

    fn line(&mut self, y: isize) -> Option<Rc<Line>> {
        let y = usize::try_from(y).ok().filter(|&y| y < self.len())?;
        let row = self.raw(self.floor + y)?;
        let wrapped = y > 0 && self.raw(self.floor + y - 1).is_some_and(|r| r.wrapped);
        Some(Rc::new(Line::read(&row, self.cols, wrapped)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::select::Mode;

    fn core(cols: u16, rows: u16) -> Core {
        let mut core = Core::new(Theme::new(rune::Color::BLACK, rune::Color::WHITE));
        core.resize(Size { rows, cols });
        core
    }

    fn core_of(cols: u16, rows: u16, bytes: &[u8]) -> Core {
        let mut core = core(cols, rows);
        core.write(bytes);
        core
    }

    fn data(out: Vec<Out>) -> String {
        out.into_iter()
            .filter_map(|o| match o {
                Out::Data(d) => Some(d),
                _ => None,
            })
            .collect()
    }

    fn top_line(core: &mut Core) -> String {
        core.frame().line_text(0).to_string()
    }

    fn click(core: &mut Core, col: f32, row: f32, clicks: u32, mods: Held) -> Vec<Out> {
        let at = (col * 7.0 + 1.0, row * 19.0 + 9.0);
        let mut out = core.down(at, Button::Left, clicks, mods, 0.0).0;
        out.extend(core.up(at.0, at.1, mods, Mods::NONE, 0.1));
        out
    }

    fn lines(range: std::ops::Range<usize>) -> String {
        range.map(|i| format!("line {i}\r\n")).collect()
    }

    /// The app takes its digit rows before a key gets here, wherever they are bound.
    #[test]
    fn a_digit_the_app_left_is_the_shells() {
        let alt = Mods {
            alt: true,
            ..Mods::NONE
        };
        let key = KeyEvent {
            key: rune::Key::Text("1".into()),
            mods: alt,
        };
        assert!(matches!(core(10, 2).key(&key, &Tx::default()), Outcome::Send(_)));
    }

    /// What xterm.js copied after the same clicks on the same screen.
    #[test]
    fn clicks_select_what_xterm_does() {
        const URL: &str = "https://example.com/";
        let all: HashMap<String, String> = serde_json::from_str(include_str!("../fixtures/scenes.json")).unwrap();
        let wrapped = format!("{URL}{}end", "a-long-path/".repeat(8));
        let (first, second) = (
            "gypsy, jog; quiz  single coloured  bold gypsy faint",
            "double gypsy, jog; quiz  double coloured  bold gypsy faint",
        );
        let dragged = format!("gle {first}\n{second}\ncurly ");
        let mut core = core(80, 16);
        core.write(all["styles"].as_bytes());
        let none = Held::default();
        for (col, row, clicks, want) in [
            (9.0, 0.0, 2, "gypsy"),
            (35.0, 6.0, 2, "http://localhost:5173/login?next=%2F"),
            (66.0, 6.0, 2, " "),
            (22.0, 0.0, 2, "quiz"),
            (5.0, 9.0, 2, &*wrapped),
            (5.0, 9.0, 3, &*wrapped),
            (5.0, 1.0, 3, second),
        ] {
            click(&mut core, col, row, clicks, none);
            assert_eq!(core.text(), want, "{clicks} at {col}, {row}");
        }
        let at = |(col, row): (f32, f32)| (col * 7.0 + 3.0, row * 19.0 + 9.0);
        let mut drag = |from, to, mods| {
            let (from, to) = (at(from), at(to));
            core.down(from, Button::Left, 1, mods, 0.0);
            core.drag(to.0, to.1, mods, false);
            core.up(to.0, to.1, mods, Mods::NONE, 0.0);
            core.text()
        };
        assert_eq!(drag((3.0, 0.0), (6.0, 2.0), none), dragged);
        assert_eq!(drag((6.0, 2.0), (3.0, 0.0), none), dragged);
        let block = Held { alt: true, ..none };
        assert_eq!(drag((3.0, 0.0), (6.0, 2.0), block), "gle\nble\nly ");
        click(&mut core, 3.0, 0.0, 1, none);
        click(&mut core, 8.0, 1.0, 1, Held { shift: true, ..none });
        assert_eq!(core.text(), format!("gle {first}\ndouble g"));
        core.input(String::new());
        let walked = data(click(&mut core, 4.0, 3.0, 1, block));
        assert_eq!(walked, "\x1b[D".repeat(515));
    }

    #[test]
    fn blanks_before_a_wrap_are_kept_for_copies_and_links() {
        let none = Held::default();
        let mut core = core_of(10, 4, b"abcdefghi jkl");
        click(&mut core, 1.0, 0.0, 3, none);
        assert_eq!(core.text(), "abcdefghi jkl");
        let mut core = core_of(13, 4, b"http://a.b/c next");
        core.over(8.0, 9.0, none);
        assert_eq!(core.link.unwrap().url, "http://a.b/c");
        let mut core = core_of(3, 4, "abｗ".as_bytes());
        click(&mut core, 1.0, 0.0, 3, none);
        assert_eq!(core.text(), "abｗ");
    }

    #[test]
    fn a_program_may_change_the_page_s_colours() {
        let mut core = core_of(10, 2, b"a\x1b]10;#00ff00\x07\x1b]11;#ff0000\x07\x1b]12;#0000ff\x07");
        core.focus(true);
        core.grid();
        assert_eq!(core.painted.background, Rgb::new(255, 0, 0));
        assert_eq!(core.painted.foreground, Rgb::new(0, 255, 0));
        assert_eq!(core.caret().unwrap().color, Rgb::new(0, 0, 255));
        core.write(b"\x1b]110\x07\x1b]111\x07\x1b]112\x07");
        core.grid();
        assert_eq!(core.painted, core.theme);
        assert_eq!(core.caret().unwrap().color, core.theme.foreground);
    }

    #[test]
    fn a_selection_scrolls_with_a_full_screen_program() {
        let none = Held::default();
        let mut core = core_of(20, 4, b"\x1b[?1049hone\r\ntwo\r\nthree\r\nfour");
        click(&mut core, 1.0, 2.0, 2, none);
        core.write(b"\r\nfive");
        assert_eq!(core.text(), "three");
        core.write(b"\x1b[4;1Hlast");
        assert_eq!(core.text(), "three", "a row rewritten below moves nothing");
        // A drag: a double click's word has no end, which xterm.js never sees leave.
        core.down((1.0, 28.0), Button::Left, 1, none, 0.0);
        core.drag(36.0, 28.0, none, false);
        core.up(36.0, 28.0, none, Mods::NONE, 0.0);
        assert_eq!(core.text(), "three");
        core.write(b"\r\nsix\r\nseven");
        assert_eq!(core.text(), "", "it left by the top");
    }

    #[test]
    fn a_flood_takes_the_selection_with_it() {
        let mut core = core_of(20, 4, b"one\r\ntwo\r\n");
        click(&mut core, 1.0, 0.0, 2, Held::default());
        core.write(lines(0..20_000).as_bytes());
        assert_eq!(core.text(), "");
    }

    #[test]
    fn an_address_under_a_link_it_won_t_open_still_opens() {
        let mut core = core_of(40, 4, b"\x1b]8;;file:///x\x1b\\http://a.b\x1b]8;;\x1b\\");
        core.over(8.0, 9.0, Held::default());
        assert_eq!(core.link.unwrap().url, "http://a.b");
    }

    #[test]
    fn a_reset_keeps_a_blink_turned_off() {
        let mut core = core_of(20, 4, b"\x1b[?12l");
        core.reset();
        assert!(!core.blinks());
    }

    #[test]
    fn a_full_screen_program_shows_the_cursor_of_one_never_focused() {
        let mut core = core_of(20, 4, b"$ ");
        assert!(core.caret().is_none());
        core.write(b"\x1b[?1049h");
        assert!(core.caret().is_some());
    }

    #[test]
    fn it_answers_a_program_that_asks() {
        let mut core = core(20, 4);
        assert_eq!(data(core.write(b"ab\x1b[6n")), "\x1b[1;3R");
        assert_eq!(data(core.write(b"plain")), "");
    }

    #[test]
    fn a_reset_empties_the_screen_and_keeps_the_size() {
        let mut core = core(20, 4);
        core.write(lines(0..50).as_bytes());
        core.write(b"\x1b[?1003;1006h\x1b[31m");
        core.reset();
        assert_eq!(core.extent, (4, 0));
        assert_eq!(top_line(&mut core), "");
        assert!(!core.mouse.active());
        assert_eq!(core.size, Size { rows: 4, cols: 20 });
    }

    #[test]
    fn only_the_last_two_thousand_lines_are_kept() {
        let mut core = core(20, 4);
        core.write(lines(0..9000).as_bytes());
        assert_eq!(core.extent, (2004, 2000));
        core.scroll_to(0);
        assert_eq!(top_line(&mut core), "line 6997");
        core.write(lines(9000..9010).as_bytes());
        assert_eq!(core.extent, (2004, 0));
        assert_eq!(top_line(&mut core), "line 7007");
    }

    #[test]
    fn scrolled_up_it_stays_with_its_lines_until_typed_in() {
        let mut core = core(20, 4);
        core.write(lines(0..100).as_bytes());
        core.scroll_to(50);
        core.write(lines(100..110).as_bytes());
        assert_eq!(top_line(&mut core), "line 50");
        assert_eq!(data(core.input("x".into())), "x");
        assert_eq!(top_line(&mut core), "line 107");
    }

    #[test]
    fn a_selection_stays_on_its_text() {
        let mut core = core(20, 4);
        core.write(lines(0..100).as_bytes());
        core.scroll_to(10);
        core.down((1.0, 9.0), Button::Left, 1, Held::default(), 0.0);
        core.drag(60.0, 9.0, Held::default(), false);
        core.up(60.0, 9.0, Held::default(), Mods::NONE, 1.0);
        assert_eq!(core.text(), "line 10");
        for n in 1..60 {
            core.write(lines(n * 100..n * 100 + 100).as_bytes());
            match core.selected() {
                Some(_) => assert_eq!(core.text(), "line 10", "{n}"),
                None => {
                    assert!(n >= 20, "gone after {n}");
                    return;
                }
            }
        }
        panic!("still there");
    }

    #[test]
    fn selecting_reaches_rows_out_of_view() {
        let mut core = core(20, 4);
        core.write(lines(0..300).as_bytes());
        core.select_all();
        let text = core.text();
        assert!(text.starts_with("line 0\nline 1\n") && text.ends_with("line 299\n"));
        assert_eq!(text.lines().count(), 300);
        assert_eq!(top_line(&mut core), "line 297");
    }

    #[test]
    fn a_wrapped_line_is_copied_whole() {
        let mut core = core(10, 4);
        core.write(b"abcdefghijklmno\r\nnext");
        click(&mut core, 2.0, 1.0, 3, Held::default());
        assert_eq!(core.text(), "abcdefghijklmno");
        click(&mut core, 2.0, 0.0, 2, Held::default());
        assert_eq!(core.text(), "abcdefghijklmno");
    }

    #[test]
    fn typing_the_other_screen_and_a_reset_drop_the_selection() {
        let mut core = core(20, 4);
        for undo in ["type", "\x1b[?1049h", "\x1bc", "\x1b[?1000h"] {
            core.reset();
            core.write(b"hello");
            click(&mut core, 1.0, 0.0, 2, Held::default());
            assert_eq!(core.text(), "hello");
            match undo {
                "type" => core.input("x".into()),
                undo => core.write(undo.as_bytes()),
            };
            assert_eq!(core.text(), "", "{undo:?}");
        }
    }

    #[test]
    fn a_link_opens_where_it_was_pressed() {
        let mut core = core(40, 4);
        core.write(b"see http://a.b/c ok\r\n\x1b]8;;https://x.y/z\x1b\\name\x1b]8;;\x1b\\");
        let open = |url: &str| vec![Out::Link(url.into(), Mods::NONE)];
        assert_eq!(click(&mut core, 6.0, 0.0, 1, Held::default()), open("http://a.b/c"));
        assert_eq!(click(&mut core, 1.0, 0.0, 1, Held::default()), []);
        assert_eq!(click(&mut core, 2.0, 1.0, 1, Held::default()), open("https://x.y/z"));
        core.down((50.0, 9.0), Button::Left, 1, Held::default(), 0.0);
        assert_eq!(core.up(8.0, 9.0, Held::default(), Mods::NONE, 0.1), []);
        core.down((50.0, 9.0), Button::Right, 1, Held::default(), 0.0);
        assert_eq!(core.up(50.0, 9.0, Held::default(), Mods::NONE, 0.1), []);
    }

    #[test]
    fn a_program_with_the_mouse_hears_it() {
        let mut core = core(20, 4);
        core.write(b"hello\x1b[?1000;1006h");
        let sent = data(click(&mut core, 2.0, 1.0, 1, Held::default()));
        assert_eq!(sent, "\x1b[<0;3;2M\x1b[<0;3;2m");
        let forced = Held {
            shift: true,
            ..Held::default()
        };
        assert_eq!(click(&mut core, 1.0, 0.0, 2, forced), []);
        assert_eq!(core.text(), "hello");
        core.write(b"\x1b[?1006l");
        assert_eq!(click(&mut core, 2.0, 1.0, 1, Held::default()), []);
    }

    #[test]
    fn the_wheel_scrolls_types_or_reports() {
        let mut core = core(20, 4);
        core.write(lines(0..100).as_bytes());
        let none = Held::default();
        assert_eq!(core.wheel(1.0, 1.0, -1.0, false, none), []);
        assert_eq!(core.extent.1, 97 - 3);
        core.wheel(1.0, 1.0, -0.25, false, none);
        assert_eq!(core.extent.1, 97 - 3);
        core.wheel(1.0, 1.0, -0.25, false, none);
        assert_eq!(core.extent.1, 97 - 4);
        core.write(b"\x1b[?1049h");
        assert_eq!(data(core.wheel(1.0, 1.0, 1.0, false, none)), "");
        assert_eq!(data(core.wheel(1.0, 1.0, 1.0, false, none)), "\x1b[B");
        core.write(b"\x1b[?1h");
        core.wheel(1.0, 1.0, -2.0, false, none);
        assert_eq!(data(core.wheel(1.0, 1.0, -2.0, false, none)), "\x1bOA");
        core.write(b"\x1b[?1000;1006h");
        assert_eq!(data(core.wheel(1.0, 1.0, -2.0, false, none)), "\x1b[<64;1;1M");
    }

    #[test]
    fn focus_is_told_to_a_program_that_asked() {
        let mut core = core(20, 4);
        assert_eq!(core.focus(true), []);
        core.write(b"\x1b[?1004h");
        assert_eq!(data(core.focus(false)), "\x1b[O");
        assert_eq!(data(core.focus(true)), "\x1b[I");
        assert_eq!(core.focus(true), []);
    }

    #[test]
    fn a_held_screen_draws_when_let_go_or_after_a_second() {
        let mut core = core(20, 4);
        core.write(b"old");
        assert_eq!(top_line(&mut core), "old");
        core.write(b"\x1b[?2026h\r\x1b[Knew");
        assert_eq!(top_line(&mut core), "old");
        core.write(b"\x1b[?2026l");
        assert_eq!(top_line(&mut core), "new");
        core.write(b"\x1b[?2026h\r\x1b[Kstuck");
        assert!(core.release(false));
        assert!(!core.release(true));
        assert_eq!(top_line(&mut core), "stuck");
    }

    #[test]
    fn an_alt_click_walks_the_cursor() {
        let mut core = core(20, 4);
        core.write(b"$ hello");
        let alt = Held {
            alt: true,
            ..Held::default()
        };
        assert_eq!(data(click(&mut core, 3.0, 0.0, 1, alt)), "\x1b[D".repeat(4));
        assert_eq!(data(click(&mut core, 3.0, 0.0, 1, Held::default())), "");
    }

    #[test]
    fn a_paste_is_bracketed_where_asked() {
        let mut core = core(20, 4);
        assert_eq!(data(core.paste("a\nb")), "a\rb");
        core.write(b"\x1b[?2004h");
        assert_eq!(data(core.paste("a\nb")), "\x1b[200~a\rb\x1b[201~");
        assert_eq!(core.paste(""), []);
    }

    #[test]
    fn the_scrollbar_follows_and_is_dragged() {
        let mut core = core(20, 4);
        assert_eq!(core.thumb_rect(), None);
        core.write(lines(0..100).as_bytes());
        assert_eq!(core.thumb_rect(), Some((56.0, 20.0)));
        core.grab(60.0);
        core.drag(5.0, 32.0, Held::default(), false);
        assert_eq!(core.thumb_rect(), Some((28.0, 20.0)));
        core.drag(5.0, -400.0, Held::default(), false);
        assert_eq!(core.extent.1, 0);
        assert!(core.grabbed());
    }

    #[test]
    fn answers_a_running_shells_questions_and_none_in_output_drawn_again() {
        const ASKS: &[u8] = b"\x1b[c\x1b[>c\x1b[5n\x1b[6n\x1b[?6n\x1b[?2004$p\x1b[4$p\x1bP$qm\x1b\\";
        let mut core = core(20, 3);
        assert_eq!(core.replay(&[b"$ vim\r\n", ASKS].concat()), []);
        assert!(!data(core.write(ASKS)).is_empty());
    }

    #[test]
    fn unchanged_rows_are_not_built_again() {
        let mut core = core(20, 3);
        core.write(b"one\r\ntwo\r\nthree");
        let before = core.grid();
        core.write(b"!");
        let after = core.grid();
        assert!(Rc::ptr_eq(&before[0], &after[0]));
        assert!(!Rc::ptr_eq(&before[2], &after[2]));
    }

    #[test]
    fn selection_mode_is_the_clicks() {
        let mut core = core(20, 3);
        core.write(b"one two");
        click(&mut core, 1.0, 0.0, 2, Held::default());
        assert_eq!(core.selection.mode, Mode::Word);
        click(&mut core, 1.0, 0.0, 1, Held::default());
        assert_eq!(core.text(), "");
    }
}
