//! Mouse reports and wheel steps, as xterm.js's `CoreMouseService` makes them.
//! Ported from xterm.js (MIT).

/// Which events a program asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Protocol {
    #[default]
    None,
    /// Presses alone (mode 9).
    X10,
    /// Presses, releases and the wheel (1000).
    Vt200,
    /// Those, and moves with a button down (1002).
    Drag,
    /// Every move (1003).
    Any,
}

/// How a report is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    #[default]
    Default,
    Sgr,
    SgrPixels,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left = 0,
    Middle = 1,
    Right = 2,
    None = 3,
    Wheel = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A release, or the wheel turning up.
    Up = 0,
    /// A press, or the wheel turning down.
    Down = 1,
    Move = 32,
}

/// One event, its cell and pixel counted from zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub col: usize,
    pub row: usize,
    pub x: i64,
    pub y: i64,
    pub button: Button,
    pub action: Action,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// What a program is told of the mouse, and what it was told last.
#[derive(Clone, Debug, Default)]
pub struct Mouse {
    pub protocol: Protocol,
    pub encoding: Encoding,
    last: Option<Event>,
    partial: f32,
}

impl Mouse {
    /// A program is listening, so a press is its own and not a selection's.
    pub fn active(&self) -> bool {
        self.protocol != Protocol::None
    }

    /// The wheel is reported rather than scrolling.
    pub fn wants_wheel(&self) -> bool {
        self.wants_release()
    }

    /// Releases are reported.
    pub fn wants_release(&self) -> bool {
        !matches!(self.protocol, Protocol::None | Protocol::X10)
    }

    pub fn reset(&mut self) {
        *self = Mouse::default();
    }

    fn restrict(&self, e: &mut Event) -> bool {
        match self.protocol {
            Protocol::None => false,
            Protocol::X10 => {
                if e.button == Button::Wheel || e.action != Action::Down {
                    return false;
                }
                (e.ctrl, e.alt, e.shift) = (false, false, false);
                true
            }
            Protocol::Vt200 => e.action != Action::Move,
            Protocol::Drag => !(e.action == Action::Move && e.button == Button::None),
            Protocol::Any => true,
        }
    }

    /// The report for `e` on a grid of `cols` by `rows`, or `None` where none is due.
    ///
    /// The old encoding makes none: xterm emits it as binary data, which the
    /// React app never listens for, so those programs hear nothing there either.
    pub fn report(&mut self, mut e: Event, cols: usize, rows: usize) -> Option<String> {
        let nonsense = match e.button {
            Button::Wheel => e.action == Action::Move,
            Button::None => e.action != Action::Move,
            _ => false,
        };
        if e.col >= cols || e.row >= rows || nonsense {
            return None;
        }
        e.col += 1;
        e.row += 1;
        if e.action == Action::Move && self.last.is_some_and(|last| self.same(&last, &e)) {
            return None;
        }
        if !self.restrict(&mut e) {
            return None;
        }
        self.last = Some(e);
        let end = if e.action == Action::Up && e.button != Button::Wheel {
            'm'
        } else {
            'M'
        };
        let code = code(&e);
        match self.encoding {
            Encoding::Default => None,
            Encoding::Sgr => Some(format!("\x1b[<{code};{};{}{end}", e.col, e.row)),
            Encoding::SgrPixels => Some(format!("\x1b[<{code};{};{}{end}", e.x, e.y)),
        }
    }

    fn same(&self, a: &Event, b: &Event) -> bool {
        let place = match self.encoding {
            Encoding::SgrPixels => (a.x, a.y) == (b.x, b.y),
            _ => (a.col, a.row) == (b.col, b.row),
        };
        place && (a.button, a.action, a.ctrl, a.alt, a.shift) == (b.button, b.action, b.ctrl, b.alt, b.shift)
    }

    /// Whole lines in a wheel turn of `delta` CSS pixels, down being positive,
    /// keeping the rest for the next. A small delta is taken for a trackpad's.
    pub fn wheel_lines(&mut self, delta: f32, cell_h: f32, shift: bool, fast: bool) -> f32 {
        if delta == 0.0 || shift {
            return 0.0;
        }
        let mut amount = if fast { delta * FAST_SCROLL } else { delta } / cell_h;
        if delta.abs() < 50.0 {
            amount *= 0.3;
        }
        self.partial += amount;
        let lines = self.partial.trunc();
        self.partial %= 1.0;
        lines
    }
}

/// `fastScrollSensitivity`, the wheel with a modifier held.
pub const FAST_SCROLL: f32 = 5.0;

fn code(e: &Event) -> u32 {
    let mods = (e.shift as u32) << 2 | (e.alt as u32) << 3 | (e.ctrl as u32) << 4;
    mods | match (e.button, e.action) {
        (Button::Wheel, action) => 64 | action as u32,
        (button, Action::Move) => button as u32 | 32,
        (button, _) => button as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(col: usize, row: usize, button: Button, action: Action) -> Event {
        Event {
            col,
            row,
            x: col as i64 * 10,
            y: row as i64 * 10,
            button,
            action,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    fn mouse(protocol: Protocol, encoding: Encoding) -> Mouse {
        Mouse {
            protocol,
            encoding,
            ..Mouse::default()
        }
    }

    /// Every button and action a protocol lets through, as xterm's own test walks them.
    fn passed(protocol: Protocol) -> Vec<(Button, Action)> {
        let mut out = Vec::new();
        for button in [Button::Left, Button::Middle, Button::Right, Button::None, Button::Wheel] {
            for action in [Action::Up, Action::Down, Action::Move] {
                let mut m = mouse(protocol, Encoding::Sgr);
                if m.report(at(0, 0, button, action), 80, 24).is_some() {
                    out.push((button, action));
                }
            }
        }
        out
    }

    #[test]
    fn protocols_let_through_what_they_name() {
        use {Action::*, Button::*};
        assert_eq!(passed(Protocol::None), []);
        assert_eq!(passed(Protocol::X10), [(Left, Down), (Middle, Down), (Right, Down)]);
        let vt200 = [
            (Left, Up),
            (Left, Down),
            (Middle, Up),
            (Middle, Down),
            (Right, Up),
            (Right, Down),
            (Wheel, Up),
            (Wheel, Down),
        ];
        assert_eq!(passed(Protocol::Vt200), vt200);
        assert_eq!(passed(Protocol::Drag).len(), vt200.len() + 3);
        assert_eq!(passed(Protocol::Any).len(), vt200.len() + 4);
    }

    #[test]
    fn x10_drops_modifiers() {
        let mut m = mouse(Protocol::X10, Encoding::Sgr);
        let e = Event {
            ctrl: true,
            shift: true,
            ..at(1, 2, Button::Left, Action::Down)
        };
        assert_eq!(m.report(e, 80, 24).unwrap(), "\x1b[<0;2;3M");
    }

    #[test]
    fn sgr_reports() {
        let mut m = mouse(Protocol::Any, Encoding::Sgr);
        let mut go = |e| m.report(e, 500, 500);
        assert_eq!(go(at(0, 0, Button::Left, Action::Down)).unwrap(), "\x1b[<0;1;1M");
        assert_eq!(go(at(0, 0, Button::Left, Action::Up)).unwrap(), "\x1b[<0;1;1m");
        assert_eq!(
            go(at(300, 299, Button::Left, Action::Move)).unwrap(),
            "\x1b[<32;301;300M"
        );
        assert_eq!(go(at(1, 1, Button::Wheel, Action::Up)).unwrap(), "\x1b[<64;2;2M");
        assert_eq!(go(at(1, 1, Button::Wheel, Action::Down)).unwrap(), "\x1b[<65;2;2M");
        let held = Event {
            ctrl: true,
            alt: true,
            shift: true,
            ..at(1, 1, Button::Right, Action::Down)
        };
        assert_eq!(go(held).unwrap(), "\x1b[<30;2;2M");
    }

    #[test]
    fn sgr_pixels_reports_pixels() {
        let mut m = mouse(Protocol::Any, Encoding::SgrPixels);
        assert_eq!(
            m.report(at(3, 4, Button::Left, Action::Down), 80, 24).unwrap(),
            "\x1b[<0;30;40M"
        );
    }

    #[test]
    fn the_old_encoding_is_dropped_as_the_react_app_drops_it() {
        let mut m = mouse(Protocol::Any, Encoding::Default);
        assert_eq!(m.report(at(0, 0, Button::Left, Action::Down), 80, 24), None);
    }

    #[test]
    fn a_move_is_reported_once_a_cell() {
        let mut m = mouse(Protocol::Any, Encoding::Sgr);
        let e = at(5, 5, Button::None, Action::Move);
        assert!(m.report(e, 80, 24).is_some());
        assert!(m.report(e, 80, 24).is_none());
        assert!(m.report(Event { col: 6, ..e }, 80, 24).is_some());
    }

    #[test]
    fn outside_the_grid_is_not_reported() {
        let mut m = mouse(Protocol::Any, Encoding::Sgr);
        assert!(m.report(at(80, 0, Button::Left, Action::Down), 80, 24).is_none());
        assert!(m.report(at(0, 24, Button::Left, Action::Down), 80, 24).is_none());
    }

    #[test]
    fn small_wheel_deltas_add_up() {
        let mut m = Mouse::default();
        assert_eq!(m.wheel_lines(40.0, 19.0, false, false), 0.0);
        assert_eq!(m.wheel_lines(40.0, 19.0, false, false), 1.0);
        assert_eq!(m.wheel_lines(-190.0, 19.0, false, false), -9.0);
        assert_eq!(m.wheel_lines(100.0, 19.0, true, false), 0.0);
    }
}
