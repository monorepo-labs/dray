//! The real program on real files. Wants `DRAY_MEDIA_SAMPLES`, the folder that
//! `samples.sh` filled, and the program where `program/build.sh` left it, or off a
//! Mac under `DRAY_MEDIA_PROGRAM`:
//!
//!     cargo test -p ui-decoder --test program -- --ignored --nocapture

use std::hash::{Hash, Hasher};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use rune::native_surface::{Format, Orient};
use rune::{AudioOutput, AudioOutputSpec, ByteStream, MediaSource, MediaStream, PlayerState, SampleFormat};
use ui_decoder::{Player, open};

/// A file on another machine, which answers each read `late`.
struct Far {
    bytes: Vec<u8>,
    ext: String,
    late: Duration,
}

impl ByteStream for Far {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn mime(&self) -> &str {
        "application/octet-stream"
    }

    fn ext(&self) -> &str {
        &self.ext
    }

    fn read_at(&self, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
        thread::sleep(self.late);
        let rest = self.bytes.get(offset as usize..).unwrap_or_default();
        let count = rest.len().min(dst.len());
        dst[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

/// Prints what the program says of itself.
struct Words;

impl log::Log for Words {
    fn enabled(&self, of: &log::Metadata) -> bool {
        of.target().starts_with("ui_decoder")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            println!("    {}", record.args());
        }
    }

    fn flush(&self) {}
}

fn samples() -> Vec<PathBuf> {
    rune::media::audio::set_headless_audio(true);
    let _ = log::set_logger(&Words).map(|()| log::set_max_level(log::LevelFilter::Info));
    let dir = std::env::var_os("DRAY_MEDIA_SAMPLES").expect("DRAY_MEDIA_SAMPLES");
    let mut all: Vec<_> = Path::new(&dir).read_dir().unwrap().map(|f| f.unwrap().path()).collect();
    all.sort();
    assert!(all.len() > 20, "samples.sh makes more than {}", all.len());
    all
}

fn name(path: &Path) -> &str {
    path.file_name().unwrap().to_str().unwrap()
}

fn far(path: &Path) -> MediaSource {
    let ext = path.extension().unwrap().to_str().unwrap().into();
    let bytes = std::fs::read(path).unwrap();
    let late = Duration::from_millis(15);
    MediaStream::new(Arc::new(Far { bytes, ext, late })).into()
}

fn until(name: &str, what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > Duration::from_secs(15) {
            stuck();
            panic!("{name}: {what} never came");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Where the program is, as far as a Mac can say.
fn stuck() {
    if cfg!(target_os = "macos") {
        let script = "for p in $(pgrep -P $0 dray-media); do sample $p 1 -mayDie -file /dev/stdout; done";
        let _ = Command::new("sh")
            .args(["-c", script, &std::process::id().to_string()])
            .status();
    }
}

/// Opens, seeks, plays and ends it as a reader would.
fn goes(name: &str, source: MediaSource) {
    let player = open(source, 0.0, false, || true).unwrap_or_else(|e| panic!("{name}: {e}"));
    let length = player.duration().unwrap_or_else(|| panic!("{name}: no length"));
    assert!((length - 3.0).abs() < 0.2, "{name}: {length} s long");
    let sounds = !["silent", "red", "deep", "unsaid"].iter().any(|n| name.contains(n));
    assert_eq!(player.has_sound(), Some(sounds), "{name}: its sound");
    if name.starts_with("sound") {
        assert!(
            player.is_audio() && player.natural_size().is_none(),
            "{name}: a sound alone"
        );
    } else {
        pictured(name, &player);
    }
    player.seek(1.0);
    until(name, "a seek", || !player.is_seeking());
    assert!(
        (player.time() - 1.0).abs() < 0.06,
        "{name}: sought to {}",
        player.time()
    );
    player.play();
    until(name, "its first second", || player.time() > 1.0);
    let bare = bare_sound();
    let (from, at, bare_at) = (Instant::now(), player.time(), bare.heard_duration());
    thread::sleep(Duration::from_millis(700));
    let (went, took) = (player.time() - at, from.elapsed().as_secs_f64());
    let bare = (bare.heard_duration() - bare_at).as_secs_f64();
    if went < took - 0.1 {
        println!("    {name}: {went:.2} s went by in {took:.2}, and {bare:.2} of a bare sound");
    }
    // The silent device loses time whenever its thread wakes late, as on a shared Mac.
    let least = if cfg!(target_os = "macos") { 0.1 } else { took - 0.1 };
    assert!(
        (least..took + 0.1).contains(&went),
        "{name}: {went} s went by in {took}"
    );
    player.seek(2.7);
    until(name, "its end", || player.state() == PlayerState::Ended);
    assert!(
        (player.time() - length).abs() < 0.2,
        "{name}: ended at {}",
        player.time()
    );
}

/// A second and more of silence, playing with nothing of ours in it.
fn bare_sound() -> AudioOutput {
    let spec = AudioOutputSpec::new(SampleFormat::F32, 48_000, 2).buffer_duration(Duration::from_secs(2));
    let out = AudioOutput::open(spec).unwrap();
    out.push_f32(&vec![0.0; 48_000 * 3]).unwrap();
    out.play();
    out
}

fn pictured(name: &str, player: &Player) {
    let size = match name.split('-').next() {
        Some("turned") => (360, 640),
        Some("big") if name == "big-h264.mkv" => (3840, 2160),
        Some("big") => (1920, 1080),
        // No side is sent longer than this.
        Some("wide") => (8192, 922),
        _ => (640, 360),
    };
    assert_eq!(player.natural_size(), Some(size), "{name}: its size");
    let frame = player
        .surface()
        .latest_video_frame()
        .unwrap_or_else(|| panic!("{name}: no frame"));
    assert_eq!(
        frame.orient() != Orient::UP,
        name.starts_with("turned"),
        "{name}: which way up"
    );
    let bytes = &frame.as_strided_bytes().unwrap().frame;
    let deep = matches!(bytes.format, Format::P010Video | Format::P010Full);
    assert_eq!(deep, name.starts_with("deep"), "{name}: {:?}", bytes.format);
    if name.starts_with("red") {
        let middle = (bytes.width * (bytes.height / 2 + 1) / 2) as usize;
        let tint = (bytes.width * (bytes.height / 4 + 1) / 2) as usize & !1;
        let seen = [
            bytes.planes[0][middle],
            bytes.planes[1][tint],
            bytes.planes[1][tint + 1],
        ];
        let near = seen.iter().zip([81_u8, 90, 240]).all(|(a, b)| a.abs_diff(b) < 5);
        assert!(near, "{name}: red came out as {seen:?}");
    }
}

/// Checks each on its own, as a small machine can't play several in time, and says all that is wrong.
fn each(files: &[PathBuf], check: impl Fn(&Path)) {
    let wrong: Vec<_> = files
        .iter()
        .filter(|file| {
            let start = Instant::now();
            let went = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(file)));
            println!("{}: {:.1} s", name(file), start.elapsed().as_secs_f64());
            went.is_err()
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
#[ignore = "wants the program and samples"]
fn each_kind_plays_from_here_and_from_afar() {
    let good: Vec<_> = samples()
        .into_iter()
        .filter(|f| !name(f).starts_with("broken"))
        .collect();
    each(&good, |file| {
        goes(name(file), MediaSource::File(file.into()));
        goes(name(file), far(file));
    });
}

/// What the program sends of the pictures from `to` on, `frames` at most: when each is due, and its bytes.
fn pictures(file: &Path, to: i64, frames: i64, late: Duration, mut each: impl FnMut(i64, &[u8])) {
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("built/dray-media");
    let program = std::env::var_os("DRAY_MEDIA_PROGRAM").map_or(built, PathBuf::from);
    let bytes = std::fs::read(file).unwrap();
    let mut child = Command::new(&program)
        .args([bytes.len().to_string(), "0".into()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (mut input, mut from) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let mut say = |kind: u32, serial: u32, a: i64, b: i64, more: &[u8]| {
        let mut all = [kind.to_le_bytes(), serial.to_le_bytes()].concat();
        all.extend([a, b, more.len() as i64].map(i64::to_le_bytes).concat());
        all.extend(more);
        input.write_all(&all).unwrap();
    };
    let mut left = frames;
    while left > 0 {
        let mut head = [0; 32];
        from.read_exact(&mut head).unwrap();
        let long = |at: usize| i64::from_le_bytes(head[at..at + 8].try_into().unwrap());
        let mut more = vec![0; long(24) as usize];
        from.read_exact(&mut more).unwrap();
        match head[0] {
            1 => {
                let at = long(8) as usize;
                say(1, 0, 0, 0, &bytes[at..(at + long(16) as usize).min(bytes.len())]);
            }
            2 => {
                thread::sleep(late);
                say(2, 1, to, 1, &[]);
                say(3, 1, frames, 0, &[]);
            }
            4 => {
                each(long(8), &more);
                left -= 1;
            }
            6 => break,
            7 => panic!("{}: {}", name(file), String::from_utf8_lossy(&more)),
            _ => {}
        }
    }
    child.kill().unwrap();
    child.wait().unwrap();
}

/// The app may be slow to say where to start, and the program must not run ahead.
#[test]
#[ignore = "wants the program and samples"]
fn a_first_seek_that_comes_late_misses_nothing() {
    let files = samples().into_iter().filter(|f| name(f).starts_with("red"));
    each(&files.collect::<Vec<_>>(), |file| {
        let late = Duration::from_millis(200);
        pictures(file, 0, 1, late, |at, _| {
            assert_eq!(at, 0, "{}: its first frame", name(file));
        });
    });
}

/// An avi says in what order its frames are decoded, and not when each is due.
#[test]
#[ignore = "wants the program and samples"]
fn a_picture_is_due_when_it_is_in_any_file() {
    let twins = samples().into_iter();
    let twins: Vec<_> = twins
        .filter(|f| name(f).starts_with("twin") && f.extension().unwrap() == "avi")
        .collect();
    assert!(!twins.is_empty());
    each(&twins, |avi| {
        for to in [0, 400_000, 1_510_000, 2_700_000] {
            let all = |file: &Path| {
                let mut all = Vec::new();
                pictures(file, to, 1000, Duration::ZERO, |at, bytes| {
                    let mut sum = std::hash::DefaultHasher::new();
                    bytes.hash(&mut sum);
                    all.push((at, sum.finish()));
                });
                all
            };
            let (seen, told) = (all(avi), all(&avi.with_extension("mkv")));
            assert_eq!(seen.len(), told.len(), "{}: pictures from {to}", name(avi));
            for ((at, picture), (due, same)) in seen.into_iter().zip(told) {
                assert!(
                    at.abs_diff(due) <= 1000,
                    "{}: {at} where {due} was due, from {to}",
                    name(avi)
                );
                assert_eq!(picture, same, "{}: the picture at {due}, from {to}", name(avi));
            }
        }
    });
}

#[test]
#[ignore = "wants the program and samples"]
fn a_still_has_eight_bits_a_colour() {
    for file in samples().iter().filter(|f| name(f).starts_with("deep")) {
        let player = open(MediaSource::File(file.into()), 1.0, true, || true).unwrap();
        let frame = player.surface().latest_video_frame().unwrap();
        assert_eq!(frame.as_strided_bytes().unwrap().frame.format, Format::Nv12Video);
    }
}

#[test]
#[ignore = "wants the program and samples"]
fn a_broken_file_says_why() {
    let all = samples();
    for file in all.iter().filter(|f| name(f).starts_with("broken")) {
        let why = open(MediaSource::File(file.into()), 0.0, false, || true).err();
        println!(
            "{}: {}",
            name(file),
            why.unwrap_or_else(|| panic!("{} opened", name(file)))
        );
    }
    // One cut off or spoilt along the way plays as far as it can, and never hangs.
    each(&all, |file| {
        let mut bytes = std::fs::read(file).unwrap();
        bytes.truncate(bytes.len() * 2 / 3);
        bytes.iter_mut().skip(700).step_by(613).for_each(|b| *b ^= 0x5a);
        let source = MediaStream::new(Arc::new(Far {
            bytes,
            ext: "mp4".into(),
            // All of it is gone through for the next good frame, which is long enough.
            late: Duration::ZERO,
        }));
        if let Ok(player) = open(source.into(), 0.0, false, || true) {
            player.play();
            thread::sleep(Duration::from_millis(300));
            player.seek(2.9);
            // What is left of it may be over already.
            player.play();
            until(name(file), "an end of any kind", || {
                matches!(player.state(), PlayerState::Ended | PlayerState::Failed(_))
            });
        }
    });
}
