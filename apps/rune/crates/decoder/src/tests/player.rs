use std::io::pipe;
use std::sync::mpsc::channel;

use rune::{ByteStream, MediaStream};

use super::*;

const FRAMES: i64 = 6;
const APART: i64 = 100_000;
const SIDE: u32 = 4;

/// The bytes of a file on another machine.
struct Far(Vec<u8>);

impl ByteStream for Far {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn mime(&self) -> &str {
        "video/webm"
    }

    fn ext(&self) -> &str {
        "webm"
    }

    fn read_at(&self, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
        let rest = self.0.get(offset as usize..).ok_or(io::ErrorKind::BrokenPipe)?;
        let count = rest.len().min(dst.len());
        dst[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

/// What it is asked: kind, serial, `a`, `b` and the bytes after them.
type Asked = (u32, u32, i64, i64, Vec<u8>);

/// The program's side of a player.
struct Program {
    from: io::PipeReader,
    to: io::PipeWriter,
    /// Heard out of turn.
    held: Vec<Asked>,
    /// How long it thinks before frames.
    slow: Duration,
}

impl Program {
    fn hears(&mut self) -> io::Result<Asked> {
        if let Some(asked) = self.held.pop() {
            return Ok(asked);
        }
        let mut head = [0; 32];
        self.from.read_exact(&mut head)?;
        let long = |at: usize| i64::from_le_bytes(head[at..at + 8].try_into().unwrap());
        let word = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap());
        let mut more = vec![0; long(24) as usize];
        self.from.read_exact(&mut more)?;
        Ok((word(0), word(4), long(8), long(16), more))
    }

    fn says(&mut self, kind: u32, serial: u32, a: i64, b: i64, more: &[u8]) -> io::Result<()> {
        let mut all = [kind.to_le_bytes(), serial.to_le_bytes()].concat();
        all.extend([a.to_le_bytes(), b.to_le_bytes(), (more.len() as i64).to_le_bytes()].concat());
        all.extend(more);
        self.to.write_all(&all)
    }

    fn opens(&mut self) -> io::Result<()> {
        self.says(2, 0, FRAMES * APART, 1, &shape())
    }

    /// Plays [`FRAMES`] frames and no sound, as `program/dray-media.c` would.
    fn runs(mut self) -> io::Result<()> {
        self.opens()?;
        let (mut next, mut of, mut ended) = (0, 0, false);
        let mut first = 0;
        loop {
            let (kind, serial, a, _, _) = self.hears()?;
            match kind {
                2 => {
                    first = (a / APART).min(FRAMES - 1);
                    (next, of, ended) = (first, serial, false);
                    self.says(3, of, next * APART, 0, &[])?;
                }
                3 if serial == of => {
                    thread::sleep(self.slow);
                    while next < FRAMES && next - first < a {
                        let picture = [shape(), vec![128; (SIDE * SIDE * 3 / 2) as usize]].concat();
                        self.says(4, of, next * APART, 0, &picture)?;
                        next += 1;
                    }
                    if next == FRAMES && !ended {
                        ended = true;
                        self.says(6, of, 1, 0, &[])?;
                    }
                }
                _ => {}
            }
        }
    }
}

fn shape() -> Vec<u8> {
    [SIDE, SIDE, 0, 1, 1, 0, 0, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect()
}

/// A player over `program`.
fn player(program: impl FnOnce(Program) -> io::Result<()> + Send + 'static) -> Player {
    let ((from, theirs), (ours, to)) = (pipe().unwrap(), pipe().unwrap());
    thread::spawn(move || {
        let _ = program(Program {
            from: ours,
            to: theirs,
            held: Vec::new(),
            slow: Duration::ZERO,
        });
    });
    let source = MediaStream::new(Arc::new(Far(vec![7; 100])));
    Player::over(source.into(), 0.0, from, to, None)
}

fn until(what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(10), "it never came");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn it_opens_on_its_first_frame_and_plays_to_its_end() {
    let player = player(Program::runs);
    player.wait(|| true).unwrap();
    assert!(player.surface().latest_video_frame().is_some());
    assert_eq!(player.natural_size(), Some((SIDE, SIDE)));
    assert_eq!((player.duration(), player.has_sound()), (Some(0.6), Some(false)));
    assert_eq!(player.state(), PlayerState::Ready);
    player.play();
    until(|| player.state() == PlayerState::Ended);
    assert_eq!(player.time(), 0.6);
    player.play();
    until(|| player.is_playing() && player.time() > 0.0 && player.time() < 0.5);
}

#[test]
fn one_that_rested_long_still_has_time_to_answer() {
    let player = player(|mut program| {
        program.slow = Duration::from_millis(50);
        program.runs()
    });
    player.wait(|| true).unwrap();
    thread::sleep(PATIENCE + DRAWN);
    player.play();
    until(|| !player.is_playing());
    assert_eq!(player.state(), PlayerState::Ended);
}

#[test]
fn one_that_falls_silent_is_given_up() {
    let player = player(|mut program| {
        program.opens()?;
        while program.hears().is_ok() {}
        Ok(())
    });
    assert_eq!(player.wait(|| true), Err("the decoder stopped answering".into()));
}

#[test]
fn a_seek_is_told_of_as_it_lands() {
    let player = player(|mut program| {
        program.slow = Duration::from_millis(50);
        program.runs()
    });
    player.wait(|| true).unwrap();
    let told = Arc::new(AtomicU64::new(0));
    let tells = told.clone();
    player.set_waker(Arc::new(move || {
        tells.fetch_add(1, Ordering::Relaxed);
    }));
    player.seek(0.3);
    assert!(player.is_seeking());
    assert_eq!(player.time(), 0.3);
    until(|| !player.is_seeking());
    assert_eq!((player.time(), player.state()), (0.3, PlayerState::Ready));
    player.play();
    until(|| player.state() == PlayerState::Ended);
    assert!(told.load(Ordering::Relaxed) > 1);
}

#[test]
fn it_hands_over_the_pieces_asked_for() {
    let (send, pieces) = channel();
    let player = player(move |mut program| {
        let mut late = Vec::new();
        for at in [90, 1000] {
            program.says(1, 0, at, 64, &[])?;
            let piece = loop {
                let asked = program.hears()?;
                if asked.0 == 1 {
                    break asked;
                }
                late.push(asked);
            };
            send.send((piece.3, piece.4)).unwrap();
        }
        late.reverse();
        program.held = late;
        program.runs()
    });
    player.wait(|| true).unwrap();
    assert_eq!(pieces.recv().unwrap(), (0, vec![7; 10]), "short at its end");
    assert_eq!(pieces.recv().unwrap(), (1, vec![]), "and broken past it");
}

#[test]
fn a_program_that_breaks_fails_its_player() {
    let gone = player(|_| Ok(()));
    assert!(gone.wait(|| true).is_err());
    let odd = player(|mut program| program.says(99, 0, 0, 0, &[]));
    assert!(odd.wait(|| true).is_err());
    let refused = player(|mut program| program.says(7, 0, 0, 0, b"no decoder for it"));
    assert_eq!(refused.wait(|| true), Err("no decoder for it".into()));
    let stops = player(|mut program| {
        program.opens()?;
        let (_, serial, ..) = program.hears()?;
        program.says(3, serial, 0, 0, &[])?;
        let picture = [shape(), vec![128; (SIDE * SIDE * 3 / 2) as usize]].concat();
        program.says(4, serial, 0, 0, &picture)
    });
    let _ = stops.wait(|| true);
    until(|| matches!(stops.state(), PlayerState::Failed(_)));
}

#[test]
fn one_that_never_opens_is_waited_for_as_long_as_it_is_wanted() {
    let player = player(|mut program| {
        while program.hears().is_ok() {}
        Ok(())
    });
    let start = Instant::now();
    assert!(player.wait(|| start.elapsed() < Duration::from_millis(50)).is_err());
}

#[cfg(unix)]
#[test]
fn the_last_clone_to_go_ends_the_program() {
    use std::process::{Command, Stdio};
    let mut child = Command::new("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (_stdin, mut stdout) = (child.stdin.take(), child.stdout.take().unwrap());
    let ((from, theirs), (ours, to)) = (pipe().unwrap(), pipe().unwrap());
    let program = Program {
        from: ours,
        to: theirs,
        held: Vec::new(),
        slow: Duration::ZERO,
    };
    thread::spawn(move || program.runs());
    let source = MediaStream::new(Arc::new(Far(Vec::new())));
    let player = Player::over(source.into(), 0.0, from, to, Some(child));
    player.wait(|| true).unwrap();
    let other = player.clone();
    player.play();
    drop(player);
    assert!(other.is_playing());
    drop(other);
    assert_eq!(stdout.read(&mut [0; 8]).unwrap(), 0);
}
