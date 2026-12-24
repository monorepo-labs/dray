//! The few modes xterm.js keeps another way than the emulator does, read off
//! the output on its way in: which mouse protocol was asked for last, and the
//! cursor's shape and blink.

use terminal::CursorShape;

use crate::mouse::{Encoding, Protocol};

/// What a program asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Modes {
    pub protocol: Protocol,
    pub encoding: Encoding,
    /// What mode 12 last said, which outlives a reset as xterm.js's option does.
    blink: bool,
    /// What the cursor's shape was asked for with, over that.
    shape_blink: Option<bool>,
    pub shape: CursorShape,
    /// The terminal was reset whole.
    pub reset: bool,
}

impl Default for Modes {
    fn default() -> Modes {
        Modes {
            protocol: Protocol::None,
            encoding: Encoding::Default,
            blink: true,
            shape_blink: None,
            shape: CursorShape::Block,
            reset: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Ground,
    Escape,
    Csi,
}

/// A reader that keeps its place between writes.
#[derive(Clone, Debug, Default)]
pub struct Scanner {
    state: State,
    /// A sequence's parameters and what sits between them and its last byte.
    body: Vec<u8>,
}

const LONGEST: usize = 256;

impl Scanner {
    /// Reads `bytes`, changing `modes` as they ask.
    pub fn feed(&mut self, bytes: &[u8], modes: &mut Modes) {
        for &b in bytes {
            match (self.state, b) {
                (_, 0x1b) => self.state = State::Escape,
                (State::Ground, _) => {}
                (_, 0x18 | 0x1a) => self.state = State::Ground,
                (State::Escape, b'[') => {
                    self.body.clear();
                    self.state = State::Csi;
                }
                (State::Escape, _) => {
                    if b == b'c' {
                        modes.clear();
                        modes.reset = true;
                    }
                    self.state = State::Ground;
                }
                (State::Csi, 0x20..=0x3f) if self.body.len() < LONGEST => self.body.push(b),
                (State::Csi, 0x40..=0x7e) => {
                    self.end(b, modes);
                    self.state = State::Ground;
                }
                (State::Csi, _) => {}
            }
        }
    }

    fn end(&self, last: u8, modes: &mut Modes) {
        let number = |p: &[u8]| std::str::from_utf8(p).ok()?.parse::<u32>().ok();
        match (&self.body[..], last) {
            ([b'?', params @ ..], b'h' | b'l') => {
                for mode in params.split(|b| *b == b';').filter_map(number) {
                    modes.set(mode, last == b'h');
                }
            }
            (b"!", b'p') => modes.draw_cursor(0),
            ([shape @ .., b' '], b'q') => modes.draw_cursor(number(shape).unwrap_or(0)),
            _ => {}
        }
    }
}

impl Modes {
    /// Back to the start, but for a blink turned off.
    pub fn clear(&mut self) {
        *self = Modes {
            blink: self.blink,
            ..Modes::default()
        };
    }

    /// The cursor blinks.
    pub fn blinks(&self) -> bool {
        self.shape_blink.unwrap_or(self.blink)
    }

    /// DECSCUSR's numbers: nought is the terminal's own.
    fn draw_cursor(&mut self, n: u32) {
        self.shape_blink = (n != 0).then_some(n % 2 == 1);
        self.shape = match n {
            0..=2 => CursorShape::Block,
            3 | 4 => CursorShape::Underline,
            5 | 6 => CursorShape::Bar,
            _ => self.shape,
        };
    }

    fn set(&mut self, mode: u32, on: bool) {
        match mode {
            9 | 1000 | 1002 | 1003 => {
                self.protocol = match (on, mode) {
                    (false, _) => Protocol::None,
                    (_, 9) => Protocol::X10,
                    (_, 1000) => Protocol::Vt200,
                    (_, 1002) => Protocol::Drag,
                    _ => Protocol::Any,
                }
            }
            1006 | 1016 => {
                self.encoding = match (on, mode) {
                    (false, _) => Encoding::Default,
                    (_, 1006) => Encoding::Sgr,
                    _ => Encoding::SgrPixels,
                }
            }
            12 => self.blink = on,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(parts: &[&str]) -> Modes {
        let (mut scanner, mut modes) = (Scanner::default(), Modes::default());
        for part in parts {
            scanner.feed(part.as_bytes(), &mut modes);
        }
        modes
    }

    #[test]
    fn the_last_protocol_asked_for_stands() {
        assert_eq!(read(&["\x1b[?1000;1006h"]).protocol, Protocol::Vt200);
        assert_eq!(read(&["\x1b[?1000;1006h"]).encoding, Encoding::Sgr);
        assert_eq!(read(&["\x1b[?1003h\x1b[?1000h"]).protocol, Protocol::Vt200);
        assert_eq!(read(&["\x1b[?1003h\x1b[?1000l"]).protocol, Protocol::None);
        assert_eq!(read(&["\x1b[?1006h\x1b[?1016l"]).encoding, Encoding::Default);
    }

    #[test]
    fn a_sequence_split_between_writes_is_whole() {
        let modes = read(&["text\x1b", "[?10", "02", "h more"]);
        assert_eq!(modes.protocol, Protocol::Drag);
        assert_eq!(read(&["\x1b[?1002\x18h"]).protocol, Protocol::None);
        assert_eq!(read(&["\x1b[1002h"]).protocol, Protocol::None);
    }

    #[test]
    fn the_cursor_blinks_by_its_shape() {
        for (output, blinks) in [
            ("", true),
            ("\x1b[2 q", false),
            ("\x1b[5 q", true),
            ("\x1b[2 q\x1b[ q", true),
            ("\x1b[2 q\x1b[0 q", true),
            ("\x1b[2 q\x1b[!p", true),
            ("\x1b[?12l", false),
            ("\x1b[?12l\x1b[1 q", true),
            ("\x1b[?12l\x1b[1 q\x1bc", false),
        ] {
            assert_eq!(read(&[output]).blinks(), blinks, "{output:?}");
        }
    }

    #[test]
    fn a_reset_forgets_it_all() {
        let modes = read(&["\x1b[?1003;1006h\x1b[2 q\x1bc"]);
        assert!(modes.reset && modes.blinks());
        assert_eq!(modes.protocol, Protocol::None);
        assert_eq!(modes.encoding, Encoding::Default);
    }

    #[test]
    fn a_cursor_is_a_block_until_asked_otherwise() {
        for (asked, shape) in [
            ("", CursorShape::Block),
            ("\x1b[2 q", CursorShape::Block),
            ("\x1b[4 q", CursorShape::Underline),
            ("\x1b[5 q", CursorShape::Bar),
            ("\x1b[5 q\x1b[0 q", CursorShape::Block),
            ("\x1b[5 q\x1b[!p", CursorShape::Block),
            ("\x1b[5 q\x1bc", CursorShape::Block),
        ] {
            assert_eq!(read(&[asked]).shape, shape, "{asked:?}");
        }
    }
}
