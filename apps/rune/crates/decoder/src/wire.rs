//! What the app and `program/dray-media.c` say to each other: a head of 32 bytes,
//! and as many after it as the head says.
//!
//! The program is taken for broken into. All it sends is checked here, and what
//! makes no sense ends it.

use std::io::{self, Read, Write};

use rune::native_surface::{ByteFrame, ColorGamut, ColorInfo, Format, Matrix, Orient, Transfer};

/// Samples a second, of two channels.
pub const RATE: u32 = 48_000;
const SAMPLE: u64 = 8;
const MOST_SIDE: u32 = 8192;
/// The most the program is given at once of a file.
const MOST_READ: u64 = 1 << 20;
const MOST_WORDS: u64 = 4096;
const MOST_SOUND: u64 = 10 * RATE as u64;
const SHAPE: u64 = 32;

/// To the program.
#[derive(Debug, PartialEq)]
pub enum Ask {
    /// To `at` µs in, or to the key frame before it unless `exact`. What is sent from here on
    /// carries `serial`.
    Seek { serial: u32, at: i64, exact: bool },
    /// The frames and samples it may have sent in all since the seek `serial`.
    Want { serial: u32, frames: i64, samples: i64 },
}

pub struct Said {
    /// The seek it belongs to.
    pub serial: u32,
    pub what: What,
}

pub enum What {
    /// Wants this much of the file, and waits for it.
    Read {
        at: u64,
        len: usize,
    },
    Open(About),
    /// Where playing starts after a seek, in µs.
    Start(i64),
    Frame(Frame),
    /// The next samples after those before it.
    Sound(Vec<f32>),
    /// There is no more of its picture, or of its sound.
    Over {
        picture: bool,
    },
    Failed(String),
    Word(String),
    /// It is at work.
    Beat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct About {
    pub length: Option<f64>,
    /// As it is looked at, turned upright.
    pub size: Option<(u32, u32)>,
    pub sound: bool,
}

pub struct Frame {
    /// Seconds in.
    pub at: f64,
    pub orient: Orient,
    pub bytes: ByteFrame,
}

/// Sends `ask` to the program.
pub fn ask(to: &mut impl Write, ask: &Ask) -> io::Result<()> {
    match *ask {
        Ask::Seek { serial, at, exact } => say(to, 2, serial, at, i64::from(exact), &[]),
        Ask::Want {
            serial,
            frames,
            samples,
        } => say(to, 3, serial, frames, samples, &[]),
    }
}

/// Gives what a [`What::Read`] asked for, short at the end of the file.
pub fn give(to: &mut impl Write, piece: &[u8], broken: bool) -> io::Result<()> {
    say(to, 1, 0, 0, i64::from(broken), piece)
}

fn say(to: &mut impl Write, kind: u32, serial: u32, a: i64, b: i64, more: &[u8]) -> io::Result<()> {
    let mut all = Vec::with_capacity(SHAPE as usize + more.len());
    all.extend(kind.to_le_bytes());
    all.extend(serial.to_le_bytes());
    all.extend(a.to_le_bytes());
    all.extend(b.to_le_bytes());
    all.extend((more.len() as u64).to_le_bytes());
    all.extend(more);
    to.write_all(&all)
}

/// Waits for the next thing the program says.
pub fn hear(from: &mut impl Read) -> io::Result<Said> {
    let mut head = [0; 32];
    from.read_exact(&mut head)?;
    let word = |at: usize| u32::from_le_bytes(std::array::from_fn(|i| head[at + i]));
    let long = |at: usize| i64::from_le_bytes(std::array::from_fn(|i| head[at + i]));
    let (kind, serial, a, b, len) = (word(0), word(4), long(8), long(16), long(24) as u64);
    let mut body = |most: u64| {
        if len > most {
            return Err(nonsense());
        }
        let mut body = Vec::with_capacity(len as usize);
        from.take(len).read_to_end(&mut body)?;
        if body.len() as u64 == len {
            Ok(body)
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    };
    let text = |body: Vec<u8>| String::from_utf8_lossy(&body).into_owned();
    let what = match kind {
        1 if (1..=MOST_READ as i64).contains(&b) && a >= 0 && len == 0 => What::Read {
            at: a as u64,
            len: b as usize,
        },
        2 if len == SHAPE => {
            let shape = Shape::of(&body(SHAPE)?);
            What::Open(About {
                length: (a > 0).then(|| seconds(a)),
                size: (b & 1 != 0).then_some(shape.upright()),
                sound: b & 2 != 0,
            })
        }
        3 if len == 0 => What::Start(a),
        4 if len > SHAPE => What::Frame(frame(from, a, len - SHAPE)?),
        5 if len.is_multiple_of(SAMPLE) => {
            let body = body(MOST_SOUND * SAMPLE)?;
            What::Sound(body.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
        }
        6 if len == 0 => What::Over { picture: a == 1 },
        7 => What::Failed(text(body(MOST_WORDS)?)),
        8 => What::Word(text(body(MOST_WORDS)?)),
        9 if len == 0 => What::Beat,
        _ => return Err(nonsense()),
    };
    Ok(Said { serial, what })
}

/// The wire counts in whole µs, the player in seconds.
pub fn seconds(micros: i64) -> f64 {
    micros as f64 / 1e6
}

/// [`seconds`] back again.
pub fn micros(seconds: f64) -> i64 {
    (seconds * 1e6).round() as i64
}

fn nonsense() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "the decoder said something that makes no sense",
    )
}

struct Shape([u32; 8]);

impl Shape {
    fn of(bytes: &[u8]) -> Shape {
        let words = bytes.as_chunks::<4>().0;
        Shape(std::array::from_fn(|i| {
            words.get(i).map_or(0, |w| u32::from_le_bytes(*w))
        }))
    }

    fn orient(&self) -> Orient {
        match self.0[6] {
            1 => Orient::ROTATE_90_CW,
            2 => Orient::ROTATE_180,
            3 => Orient::ROTATE_270_CW,
            _ => Orient::UP,
        }
    }

    fn upright(&self) -> (u32, u32) {
        let [w, h] = self.orient().upright([self.0[0], self.0[1]]);
        (w, h)
    }
}

fn frame(from: &mut impl Read, at: i64, len: u64) -> io::Result<Frame> {
    let mut head = [0; SHAPE as usize];
    from.read_exact(&mut head)?;
    let shape = Shape::of(&head);
    let [width, height, format, matrix, transfer, gamut, ..] = shape.0;
    let (format, deep) = match format {
        0 => (Format::Nv12Video, 1),
        1 => (Format::Nv12Full, 1),
        2 => (Format::P010Video, 2),
        3 => (Format::P010Full, 2),
        _ => return Err(nonsense()),
    };
    let even = |side: u32| (2..=MOST_SIDE).contains(&side) && side.is_multiple_of(2);
    let bright = u64::from(width) * u64::from(height) * deep;
    if !even(width) || !even(height) || len != bright + bright / 2 {
        return Err(nonsense());
    }
    let mut plane = |len: u64| {
        let mut plane = Vec::with_capacity(len as usize);
        from.take(len).read_to_end(&mut plane)?;
        if plane.len() as u64 == len {
            Ok(plane)
        } else {
            Err(io::Error::from(io::ErrorKind::UnexpectedEof))
        }
    };
    let color = ColorInfo {
        matrix: match matrix {
            0 => Matrix::Bt601,
            2 => Matrix::Bt2020,
            _ => Matrix::Bt709,
        },
        transfer: match transfer {
            0 => Transfer::Srgb,
            2 => Transfer::Linear,
            3 => Transfer::Pq,
            4 => Transfer::Hlg,
            _ => Transfer::Bt709,
        },
        gamut: match gamut {
            1 => ColorGamut::DisplayP3,
            2 => ColorGamut::Bt2020,
            _ => ColorGamut::Srgb,
        },
    };
    let planes = [plane(bright)?, plane(bright / 2)?];
    Ok(Frame {
        at: seconds(at),
        orient: shape.orient(),
        bytes: ByteFrame::new(width, height, format, color, planes),
    })
}

#[cfg(test)]
#[path = "tests/wire.rs"]
mod tests;
