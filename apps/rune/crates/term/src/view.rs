//! The terminal on screen, and the hands on it: Rune's events in, what must
//! leave handed to the owner's [`Hooks`].

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use rune::{
    Beat, Color, Cursor, Drag, Easing, El, Ime, ImePurpose, KeyEvent, KeyPlatform, Phase, PointerButton, Sequence, Tx,
    WheelEvent, el, text,
};

use terminal::CursorShape;
use ui_base::{App, Heard, Listener};

use crate::engine::{Bar, Core, HOLD, Held, Out};
use crate::keys::Outcome;
use crate::metrics::{self, SCROLLBAR, Size};
use crate::mouse::Button;
use crate::theme::Theme;

/// How long a selection dragged past an edge waits between scrolls.
const SCROLL_EVERY: Duration = Duration::from_millis(50);

/// `step-end`: each pose holds until the next is due.
const BLINK: &[Beat] = &[
    Beat::new(0.0).easing(Easing::LINEAR),
    Beat::new(0.6).easing(Easing::LINEAR),
    Beat::new(0.6001).opacity(0.0).easing(Easing::LINEAR),
    Beat::new(1.2).opacity(0.0).easing(Easing::LINEAR),
];

const fn fade<const N: usize>(at: [(f64, f32); N]) -> [Beat; N] {
    let mut beats = [Beat::new(0.0); N];
    let mut i = 0;
    while i < N {
        beats[i] = Beat::new(at[i].0).opacity(at[i].1).easing(Easing::LINEAR);
        i += 1;
    }
    beats
}

/// The scrollbar comes in 100ms, stays 500ms after a scroll and goes in 800ms.
static SHOW: [Beat; 2] = fade([(0.0, 0.0), (0.1, 1.0)]);
static SHOWN: [Beat; 2] = fade([(0.0, 1.0), (0.1, 1.0)]);
static FLASH: [Beat; 4] = fade([(0.0, 0.0), (0.1, 1.0), (0.5, 1.0), (1.3, 0.0)]);
static FLASH_ON: [Beat; 3] = fade([(0.0, 1.0), (0.5, 1.0), (1.3, 0.0)]);
static LEAVE: [Beat; 2] = fade([(0.0, 1.0), (0.8, 0.0)]);

/// What the terminal tells its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// Typed, pasted, or answered to a program: for the shell.
    Data(String),
    /// A link pressed with the primary button. `outside` says ⌘ (Ctrl elsewhere)
    /// was held.
    Link { url: String, outside: bool },
    /// It has more to show, and nothing else is about to redraw it.
    Changed,
}

/// How a terminal speaks, from any thread.
pub type Say = Arc<dyn Fn(Said) + Send + Sync>;

/// One terminal. A clone is the same one; the last to go takes it down.
///
/// Its owner holds the keyboard: it hands over keys with [`Engine::key`] and says
/// so in [`Engine::view`], which listens for the rest while it does.
#[derive(Clone)]
pub struct Engine {
    core: Rc<RefCell<Core>>,
    say: Say,
    key: Rc<str>,
    /// A timer is running for a screen a program holds still.
    waiting: Arc<AtomicBool>,
}

impl Engine {
    /// An empty terminal, 80 by 24 until it is fitted.
    pub fn new(say: Say) -> Engine {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Engine {
            core: Rc::new(RefCell::new(Core::new(Theme::new(Color::BLACK, Color::WHITE)))),
            say,
            key: format!("term-{}", NEXT.fetch_add(1, Ordering::Relaxed)).into(),
            waiting: Arc::default(),
        }
    }

    /// Takes a shell's output. It is parsed when this returns, so the caller may
    /// acknowledge it there and then.
    pub fn write(&self, bytes: &[u8]) {
        self.with(|core| core.write(bytes));
        self.watch_hold();
    }

    /// [`Engine::write`] for output drawn again: nothing it asks is answered.
    pub fn replay(&self, bytes: &[u8]) {
        self.with(|core| core.replay(bytes));
        self.watch_hold();
    }

    /// Empties it, as if just opened.
    pub fn reset(&self) {
        self.core.borrow_mut().reset();
    }

    /// Sizes the grid to a box `w` by `h`, and answers its size now. A box too
    /// small to hold a cell leaves it as it was.
    pub fn fit(&self, w: f32, h: f32) -> Size {
        self.with(|core| {
            core.set_scale(metrics::scale());
            match core.metrics.fit(w, h) {
                Some(size) => core.resize(size),
                None => Vec::new(),
            }
        });
        self.core.borrow().size
    }

    fn with(&self, f: impl FnOnce(&mut Core) -> Vec<Out>) {
        let out = f(&mut self.core.borrow_mut());
        for out in out {
            (self.say)(match out {
                Out::Data(data) => Said::Data(data),
                Out::Link(url, mods) => Said::Link {
                    url,
                    outside: mods.cmd || mods.ctrl,
                },
            });
        }
    }

    /// Sees that a held screen draws again, should its program never let go.
    fn watch_hold(&self) {
        if !self.core.borrow_mut().release(false) || self.waiting.swap(true, Ordering::Relaxed) {
            return;
        }
        let (say, waiting) = (self.say.clone(), self.waiting.clone());
        std::thread::spawn(move || {
            std::thread::sleep(HOLD);
            waiting.store(false, Ordering::Relaxed);
            say(Said::Changed);
        });
    }

    /// A key while it has the keyboard. False for one that is not the terminal's.
    pub fn key(&self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let outcome = self.core.borrow_mut().key(event, tx);
        match outcome {
            Outcome::Send(text) => self.with(|core| core.input(text)),
            Outcome::PageUp => self.core.borrow_mut().page(-1),
            Outcome::PageDown => self.core.borrow_mut().page(1),
            Outcome::SelectAll => self.core.borrow_mut().select_all(),
            Outcome::Copy => {
                let text = self.core.borrow_mut().text();
                if text.is_empty() {
                    return false;
                }
                tx.copy(text);
            }
            Outcome::Paste => {
                let engine = self.clone();
                tx.read_clipboard(move |_: &mut App, content, _| engine.paste(content.text()));
            }
            Outcome::Pass => return false,
        }
        true
    }

    fn paste(&self, text: &str) {
        self.with(|core| core.paste(text));
    }

    fn hear(&self, heard: Heard) -> bool {
        match heard {
            Heard::Front(front) => self.with(|core| core.focus(front)),
            Heard::Mods(mods) => self.core.borrow_mut().alt_held = mods.alt,
            Heard::Ime(Ime::Preedit(text, ..)) => {
                self.core.borrow_mut().preedit = Some(text.clone()).filter(|t| !t.is_empty());
            }
            Heard::Ime(Ime::Commit(text)) => {
                self.core.borrow_mut().preedit = None;
                self.with(|core| core.input(text.clone()));
            }
            Heard::Ime(_) => return false,
        }
        true
    }

    fn focused(&self, app: &mut App, on: bool) {
        let engine = self.clone();
        let mine = app.listener.as_ref().is_some_and(|l| *l.key == *self.key);
        if on {
            app.listener = Some(Listener {
                key: self.key.to_string(),
                hear: Rc::new(move |_, heard, _| engine.hear(heard)),
            });
        } else if mine {
            app.listener = None;
        }
        self.with(|core| {
            core.alt_held &= on;
            core.focus(on)
        });
    }

    fn pressed(&self, d: &mut Drag, tx: &mut Tx) {
        let button = match tx.button() {
            PointerButton::Primary => Button::Left,
            PointerButton::Middle => Button::Middle,
            PointerButton::Secondary => Button::Right,
            _ => return,
        };
        let platform = tx.key_platform();
        let held = Held::read(tx.mods(), platform);
        match d.phase {
            Phase::Down => {
                let mut free = false;
                self.with(|core| {
                    let (out, on) = core.down((d.x, d.y), button, d.clicks, held, d.time());
                    free = on;
                    out
                });
                if free && button == Button::Middle && platform == KeyPlatform::Linux {
                    let engine = self.clone();
                    tx.read_primary_selection(move |_: &mut App, text, _| {
                        engine.paste(&text.unwrap_or_default());
                    });
                }
            }
            Phase::Move => {
                let again = tx.drag_repeat();
                let mut more = false;
                self.with(|core| {
                    let (out, on) = core.drag(d.x, d.y, held, again);
                    more = on;
                    out
                });
                if more {
                    tx.drag_repeat_after(SCROLL_EVERY);
                }
            }
            Phase::Up => {
                let mods = tx.mods();
                self.with(|core| {
                    if d.cancelled() {
                        core.forget_press();
                    }
                    core.up(d.x, d.y, held, mods, d.time())
                });
                let text = self.core.borrow_mut().text();
                if button == Button::Left && !text.is_empty() {
                    tx.offer_primary_selection(move |_: &App| text.clone());
                }
            }
        }
    }

    fn wheel(&self, e: WheelEvent, tx: &mut Tx) {
        let down = match e.ticks {
            Some(ticks) if !e.precise => -ticks,
            _ => -e.dy / 40.0,
        };
        let held = Held::read(e.mods, tx.key_platform());
        let sideways = e.dx.abs() > e.dy.abs();
        if down != 0.0 {
            self.with(|core| core.wheel(e.x, e.y, down, sideways, held));
        }
    }

    /// Draws it in `theme`, filling its parent. `focused` while its owner has the
    /// keyboard and hands it the keys.
    pub fn view(&self, theme: Theme, focused: bool) -> El {
        self.watch_hold();
        let mut core = self.core.borrow_mut();
        core.set_theme(theme);
        core.set_scale(metrics::scale());
        let core = &mut *core;
        let m = core.metrics;
        let (w, h) = (m.w(), m.h());
        let px = 1.0 / m.scale;
        let cols = core.size.cols;
        let rows = core.grid();
        let ink = core.painted.foreground.to_rune();
        let background = core.painted.background.to_rune();

        let mut screen = rune::grid(cols, w, h, rows).key("screen").absolute(0.0, 0.0);
        let links = core.link_runs().into_iter().enumerate().map(|(i, (row, from, to))| {
            // The renderer's own rounding: a device pixel short of the cell's end.
            let y = ((row + 1) as f32 * m.cell_h - m.scale.floor() - 1.0) * px;
            el().key(format!("link-{i}"))
                .absolute(from as f32 * w, y)
                .size((to - from) as f32 * w, m.scale.floor().max(1.0) * px)
                .fill(ink)
                .inert()
        });
        let links: Vec<El> = links.collect();
        let caret = core.caret().map(|c| {
            screen = std::mem::replace(&mut screen, el()).grid_caret(c.col, c.row);
            let line = m.scale.floor().max(1.0) * px;
            let (x, y) = (c.col as f32 * w, c.row as f32 * h);
            let wide = c.width as f32 * w;
            let ink = c.color.to_rune();
            let drawn = match c.shape {
                _ if !core.focused => el().absolute(x, y).size(wide, h).border(line, ink),
                CursorShape::Bar => el().absolute(x, y).size(line, h).fill(ink),
                CursorShape::Underline => el().absolute(x, y + h - line).size(wide, line).fill(ink),
                CursorShape::HollowBlock => el().absolute(x, y).size(wide, h).border(line, ink),
                CursorShape::Block => rune::grid(c.width, w, h, vec![Rc::new(c.cell)]).absolute(x, y),
            };
            let drawn = drawn.key(format!("cursor-{}", core.blink)).inert();
            match core.focused && core.blinks() {
                true => drawn.sequence(Sequence::new(BLINK).repeating()),
                false => drawn,
            }
        });
        let (col, row) = core.cursor_cell();
        let (x, y) = (col as f32 * w, row as f32 * h);
        let (got, lost) = (self.clone(), self.clone());
        let typing = focused.then(|| {
            el().key("ime")
                .on_mount(move |app: &mut App, _| got.focused(app, true))
                .on_unmount(move |app: &mut App, _| lost.focused(app, false))
                .absolute(x, y)
                .size(w, h)
                .ime_cursor()
                .ime_purpose(ImePurpose::Terminal)
                .inert()
        });
        let preedit = core.preedit.as_ref().map(|t| {
            text(t.clone())
                .key("preedit")
                .font(m.single())
                .color(Color::WHITE)
                .nowrap()
                .absolute(x, y)
                .h(h)
                .fill(Color::BLACK)
                .inert()
        });
        let (on_link, taken) = core.pointing();
        let shape = match (on_link, taken) {
            (true, _) => Cursor::Pointer,
            (_, true) => Cursor::Default,
            _ if core.focused && core.alt_held => Cursor::Crosshair,
            _ => Cursor::Text,
        };
        let bar = self.scrollbar(core, core.theme.foreground.to_rune());

        let me = || self.clone();
        let (press, hover, over, wheel) = (me(), me(), me(), me());
        el().key(&*self.key)
            .w_full()
            .h_full()
            .min_h(0.0)
            .clip_rounded(0.0)
            .instant_changes()
            .fill(background)
            .cursor(shape)
            .pointer_buttons([PointerButton::Middle, PointerButton::Secondary])
            .control_click_presses()
            .on_drag(move |_: &mut App, d: &mut Drag, tx: &mut Tx| press.pressed(d, tx))
            .on_hover_change(move |_: &mut App, on, _| hover.core.borrow_mut().entered(on))
            .on_pointer_move_local(move |_: &mut App, e, tx| {
                if e.pressing {
                    return tx.live_only();
                }
                let held = Held::read(tx.mods(), tx.key_platform());
                let before = over.core.borrow().link.clone();
                over.with(|core| core.over(e.x, e.y, held));
                if over.core.borrow().link == before {
                    tx.live_only();
                }
            })
            .on_wheel(move |_: &mut App, e, tx| {
                wheel.wheel(e, tx);
                true
            })
            .child(screen)
            .children(links)
            .children(caret)
            .children(typing)
            .children(preedit)
            .children(bar)
    }

    fn scrollbar(&self, core: &Core, ink: Color) -> Option<El> {
        let (y, tall) = core.thumb_rect()?;
        let height = core.size.rows as f32 * core.metrics.h();
        let (bar, up, epoch) = core.bar;
        let frames: &'static [Beat] = match (bar, up) {
            (Bar::Hidden, _) => return None,
            (Bar::Held, false) => &SHOW,
            (Bar::Held, true) => &SHOWN,
            (Bar::Flash, false) => &FLASH,
            (Bar::Flash, true) => &FLASH_ON,
            (Bar::Leaving, _) => &LEAVE,
        };
        let engine = self.clone();
        let grabbed = core.grabbed();
        let thumb = el()
            .key("thumb")
            .absolute(0.0, y)
            .size(SCROLLBAR, tall)
            .fill(ink.alpha(if grabbed { 0.5 } else { 0.2 }))
            .hover_fill(ink.alpha(if grabbed { 0.5 } else { 0.4 }))
            .hit();
        let fade = el()
            .key(format!("bar-{epoch}"))
            .absolute(0.0, 0.0)
            .size(SCROLLBAR, height)
            .sequence(Sequence::new(frames))
            .animated_changes()
            .child(thumb);
        Some(
            el().key("bar")
                .pin(None, Some(0.0), Some(0.0), None)
                .size(SCROLLBAR, height)
                .cursor(Cursor::Default)
                .on_drag(move |_: &mut App, d: &mut Drag, tx: &mut Tx| {
                    let held = Held::read(tx.mods(), tx.key_platform());
                    engine.with(|core| match d.phase {
                        Phase::Down => {
                            core.grab(d.y);
                            Vec::new()
                        }
                        Phase::Move => core.drag(d.x, d.y, held, false).0,
                        Phase::Up => {
                            core.let_go((0.0..d.w).contains(&d.x) && (0.0..d.h).contains(&d.y));
                            Vec::new()
                        }
                    });
                })
                .child(fade),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    fn engine() -> (Engine, Arc<Mutex<Vec<Said>>>) {
        let told = Arc::new(Mutex::new(Vec::new()));
        let to = told.clone();
        (Engine::new(Arc::new(move |said| to.lock().unwrap().push(said))), told)
    }

    fn data(text: &str) -> Said {
        Said::Data(text.into())
    }

    #[test]
    fn it_fills_its_box_and_keeps_its_size_in_none() {
        let (engine, _) = engine();
        assert_eq!(engine.fit(0.0, 0.0), Size { rows: 24, cols: 80 });
        assert_eq!(engine.fit(300.0, 200.0), Size { rows: 10, cols: 40 });
        assert_eq!(engine.fit(0.0, 200.0), Size { rows: 10, cols: 40 });
    }

    #[test]
    fn a_program_s_question_is_answered() {
        let (engine, told) = engine();
        engine.write(b"ab\x1b[6n");
        assert_eq!(*told.lock().unwrap(), [data("\x1b[1;3R")]);
    }

    #[test]
    fn a_screen_held_for_good_asks_to_be_drawn_once() {
        let (engine, told) = engine();
        engine.write(b"\x1b[?2026hheld");
        engine.write(b" on");
        std::thread::sleep(HOLD + Duration::from_millis(200));
        assert_eq!(*told.lock().unwrap(), [Said::Changed]);
        assert!(!engine.core.borrow_mut().release(false));
    }

    #[test]
    fn whoever_has_the_keyboard_hears_the_window() {
        let mut app = App::bare();
        let ((one, _), (two, told)) = (engine(), engine());
        one.focused(&mut app, true);
        two.focused(&mut app, true);
        one.focused(&mut app, false);
        let listener = app.listener.clone().expect("the second still has it");
        assert_eq!(listener.key, &*two.key);
        (listener.hear)(&mut app, Heard::Ime(&Ime::Commit("é".into())), &mut Tx::default());
        assert_eq!(*told.lock().unwrap(), [data("é")]);
        two.focused(&mut app, false);
        assert!(app.listener.is_none());
    }
}
