//! A video on disk. [`add`] files one the agent made some other way; the rest
//! is a browser recording: the page's JPEG frames streamed into a
//! Photo-JPEG QuickTime file, then handed to macOS's own `avconvert` for an
//! H.264 MP4 anything can play — or, on Linux, where no `avconvert` exists,
//! to `ffmpeg`.
//!
//! Hand-muxed rather than encoded here, because the frames arrive already
//! compressed: the `.mov` is those bytes plus a table of where each starts
//! and how long it shows, so recording costs a file append per frame and no
//! encoder. `avconvert` is AVFoundation behind a command line and ships with
//! every Mac, which is what keeps the app free of ffmpeg and of new crates; a
//! server asks for ffmpeg in `dray server install` instead.

use base64::Engine;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Longest a frame is held for. The agent thinks for seconds between
/// actions and a frame identical to the last is never sent here, so a
/// real-time video is mostly a still page; capping each gap keeps the page's
/// own timing and drops the thinking.
const GAP_CAP: Duration = Duration::from_secs(1);
/// How long the last frame stays up, so the final state can be read before
/// the video ends.
const HOLD_LAST: Duration = Duration::from_millis(1500);
/// Sample offsets are `stco`'s 32 bits. ponytail: frames past this are
/// dropped; `co64` if recordings ever need to be longer than ~4GB of JPEG.
const MAX_BYTES: u64 = u32::MAX as u64 - (64 << 20);
/// Divides by both of [`STEPS`]' rates.
const TIMESCALE: u32 = 3000;
/// The rate ffmpeg encodes a recording at. Left to guess, it read one off the
/// first frames' timing: 1.9 fps for one capture, which dropped most of its
/// frames, and 29.97 for another.
const FPS: u32 = 30;
/// Steps a second a frame may start on: ffmpeg's frames, so each capture
/// lands in a frame of its own and the encode repeats frames but never drops
/// one, or milliseconds for `avconvert`, which keeps the timing it is given.
const STEPS: u32 = if cfg!(target_os = "macos") { 1000 } else { FPS };
/// Frames waiting for the writer. Each is ~100KB of base64, so this is a few
/// megabytes at most; a frame arriving to a full queue is turned away, since
/// the sender is the capture loop and must never wait on a disk.
const QUEUE: usize = 64;

struct Frame {
    jpeg_base64: String,
    at: Instant,
}

struct Sample {
    offset: u32,
    size: u32,
    at: Instant,
}

/// A recording under way, ended by `finish` or `discard`.
pub struct Recorder {
    tx: mpsc::SyncSender<Frame>,
    /// The newest frame a full queue turned away, sent at `finish`: the page
    /// may stop painting right after it, and it is the final state the video
    /// exists to show. Cleared by any later frame that got through.
    dropped: Mutex<Option<Frame>>,
    thread: JoinHandle<Result<bool, String>>,
    mov: PathBuf,
}

impl Recorder {
    /// Starts writing `<stem>.mov` in `dir`; `finish` turns it into
    /// `<stem>.mp4` beside it.
    pub fn start(dir: &Path, stem: &str) -> Result<Recorder, String> {
        // Refused before anything is filmed: a recording that cannot be
        // converted is one the agent would only find out about at the end.
        if !cfg!(target_os = "macos") && ffmpeg().is_none() {
            return Err(if cfg!(windows) {
                "recording needs ffmpeg on this machine; install it with `winget install Gyan.FFmpeg`".into()
            } else {
                "recording needs ffmpeg on this server; run `dray server install` and pick it".into()
            });
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        let mov = dir.join(format!("{stem}.mov"));
        let file = File::create(&mov).map_err(|e| format!("could not create {}: {e}", mov.display()))?;
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        let thread = std::thread::spawn(move || write(file, rx).map_err(|e| e.to_string()));
        Ok(Recorder { tx, dropped: Mutex::new(None), thread, mov })
    }

    /// One frame, stamped where it arrived. Never blocks: the
    /// capture loop must not wait on the writer, so a full queue sets the frame aside.
    pub fn frame(&self, jpeg_base64: String, at: Instant) {
        let mut dropped = self.dropped.lock().unwrap();
        *dropped = match self.tx.try_send(Frame { jpeg_base64, at }) {
            Err(mpsc::TrySendError::Full(frame)) => Some(frame),
            _ => None,
        };
    }

    /// Ends the recording without converting it and removes the `.mov`, for
    /// a session settled or deleted mid-recording. Blocking, like `finish`.
    pub fn discard(self) {
        let Recorder { tx, thread, mov, .. } = self;
        drop(tx);
        let _ = thread.join();
        let _ = std::fs::remove_file(&mov);
    }

    /// Closes the `.mov`, converts it and answers the `.mp4`'s path and
    /// whether frames were dropped at the size cap. The file is named after
    /// `name` where it slugs to anything, else after the start time.
    /// Blocking: the join and the conversion both take real time.
    pub fn finish(self, name: Option<&str>) -> Result<(PathBuf, bool), String> {
        let Recorder { tx, dropped, thread, mov } = self;
        // Blocking is fine here, off the UI thread: the writer drains the
        // queue and makes room.
        if let Some(last) = dropped.into_inner().unwrap() {
            let _ = tx.send(last);
        }
        drop(tx);
        let written = thread.join().map_err(|_| "the recording thread panicked".to_string()).and_then(|w| w);
        let truncated = match written {
            Ok(truncated) => truncated,
            // Nothing playable was written, so nothing is worth keeping.
            Err(e) => {
                let _ = std::fs::remove_file(&mov);
                return Err(e);
            }
        };
        let mp4 = match name.map(slug).filter(|s| !s.is_empty()) {
            Some(stem) => unclaimed(mov.parent().unwrap_or(Path::new(".")), &stem),
            None => mov.with_extension("mp4"),
        };
        convert_or_discard(&mov, &mp4, convert)?;
        Ok((mp4, truncated))
    }
}

/// How many times a conversion is tried before the recording is let go.
const CONVERT_TRIES: u32 = 3;

/// Converts, trying again on a failure, and deletes the `.mov` either way.
///
/// The `.mov` is uncompressed JPEG and runs to gigabytes, and nothing plays it
/// in the chat, so one a conversion left behind was disk spent on a file
/// nobody would open, until the session was deleted. A failure that holds over
/// every try deletes it, and says so.
fn convert_or_discard(
    mov: &Path,
    mp4: &Path,
    convert: impl Fn(&Path, &Path) -> Result<(), String>,
) -> Result<(), String> {
    let mut said = String::new();
    for attempt in 1..=CONVERT_TRIES {
        match convert(mov, mp4) {
            Ok(()) => {
                let _ = std::fs::remove_file(mov);
                return Ok(());
            }
            Err(e) => said = e,
        }
        if attempt < CONVERT_TRIES {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
    let _ = std::fs::remove_file(mov);
    let _ = std::fs::remove_file(mp4);
    Err(format!("{said} (tried {CONVERT_TRIES} times; the recording was deleted)"))
}

/// A name made safe to be a file's: lowercase letters and digits, every
/// other run of characters one hyphen, capped so a sentence stays a name.
/// Slashes and leading dots cannot survive it, so it never leaves the
/// directory or hides.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(60);
    out.trim_end_matches('-').to_string()
}

/// `<stem>.mp4` in `dir`, or `<stem>-2.mp4` and upward where that is taken:
/// a second recording of the same feature must not overwrite the first.
fn unclaimed(dir: &Path, stem: &str) -> PathBuf {
    let mut path = dir.join(format!("{stem}.mp4"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}-{n}.mp4"));
        n += 1;
    }
    path
}

/// `<stem>.<ext>` in `dir` or the first free `<stem>-n.<ext>`, created empty so
/// two `dray video add`s running at once, each on its own connection, can
/// never pick the same name.
fn claim(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    for n in 1.. {
        let path = match n {
            1 => dir.join(format!("{stem}.{ext}")),
            n => dir.join(format!("{stem}-{n}.{ext}")),
        };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("could not create {}: {e}", path.display())),
        }
    }
    unreachable!()
}

/// Files a video or screenshot the agent made some other way into `dir`, for
/// `dray video add` and `dray image add`, and answers the file the chat draws.
/// An MP4, PNG or JPEG is copied and any other video converted, built under a
/// hidden name of its own so a failed run leaves no player on half a file. One
/// already in `dir` under a name the chat matches is answered as it stands.
pub fn add(source: &Path, dir: &Path, name: Option<&str>) -> Result<PathBuf, String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let image = image_kind(source);
    let copied = image.is_some() || holds_mp4(source);
    let ext = image.unwrap_or("mp4");
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let lowercase = source.extension().is_some_and(|e| e == ext);
    if copied && lowercase && name.is_none() && source.parent().is_some_and(|parent| same_dir(parent, dir)) {
        return Ok(source.to_path_buf());
    }
    let stem = name
        .map(slug)
        .filter(|s| !s.is_empty())
        .or_else(|| source.file_stem().map(|s| slug(&s.to_string_lossy())).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| if image.is_some() { "screenshot" } else { "video" }.into());
    let dest = claim(dir, &stem, ext)?;
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let part = dir.join(format!(".{stem}.{}-{n}.part.{ext}", std::process::id()));
    let built = if copied {
        std::fs::copy(source, &part).map(drop).map_err(|e| format!("could not copy {}: {e}", source.display()))
    } else {
        to_mp4(source, &part)
    };
    let filed = built.and_then(|()| {
        std::fs::rename(&part, &dest).map_err(|e| format!("could not file {}: {e}", dest.display()))
    });
    if let Err(e) = filed {
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_file(&dest);
        return Err(e);
    }
    Ok(dest)
}

/// Whether `path` holds a PNG or JPEG, for `dray image add`.
pub fn is_image(path: &Path) -> bool {
    image_kind(path).is_some()
}

/// `png` or `jpg` for a file that opens as one, whatever it is named: the
/// chat's extension for it, which is how the chat tells a picture from a video.
fn image_kind(path: &Path) -> Option<&'static str> {
    use std::io::Read;
    let mut head = [0u8; 8];
    File::open(path).and_then(|mut f| f.read_exact(&mut head)).ok()?;
    match head {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        _ => None,
    }
}

/// Named `.mp4` and carrying an MP4's `ftyp` box, so a text file called
/// `x.mp4` goes to the converter and is refused rather than copied into a
/// player that never plays.
fn holds_mp4(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 8];
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
        && File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && &head[4..] == b"ftyp"
}

fn same_dir(a: &Path, b: &Path) -> bool {
    matches!((dunce::canonicalize(a), dunce::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// macOS converts what AVFoundation reads and turns to ffmpeg, where there is
/// one, for what it cannot (`.webm`, `.mkv`). Elsewhere ffmpeg is the only way.
fn to_mp4(source: &Path, mp4: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let refused = match avconvert(source, mp4) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    #[cfg(not(target_os = "macos"))]
    let refused = format!("{} is not an MP4", source.display());
    match ffmpeg() {
        Some(ffmpeg) => ffmpeg_convert(&ffmpeg, source, mp4, None),
        None => Err(format!(
            "{refused}. Converting it needs ffmpeg on this machine and there is none: \
             install ffmpeg (on a server, `dray server install` offers it), or send an H.264 MP4."
        )),
    }
}

/// `avconvert` picks the container off the extension and the codec off the
/// preset: `.mp4` with `PresetHighestQuality` is H.264 at the source size.
/// Apple's Photo-JPEG decoder takes 4:2:0 frames, which is what Chromium
/// sends, and answers "Cannot Decode" for 4:4:4 — hence the fixtures' format.
#[cfg(target_os = "macos")]
fn convert(mov: &Path, mp4: &Path) -> Result<(), String> {
    avconvert(mov, mp4)
}

#[cfg(target_os = "macos")]
fn avconvert(mov: &Path, mp4: &Path) -> Result<(), String> {
    let mut command = std::process::Command::new("/usr/bin/avconvert");
    command
        .args(["--preset", "PresetHighestQuality", "--replace", "--source"])
        .arg(mov)
        .arg("--output")
        .arg(mp4);
    run("avconvert", command)
}

#[cfg(not(target_os = "macos"))]
fn convert(mov: &Path, mp4: &Path) -> Result<(), String> {
    let ffmpeg = ffmpeg().ok_or("ffmpeg is gone; run `dray server install` and pick it")?;
    ffmpeg_convert(&ffmpeg, mov, mp4, Some(&FPS.to_string()))
}

/// `yuv420p` and `faststart`, or the file is one some players refuse and the
/// webview cannot start until it is whole. Even dimensions, since libx264
/// refuses odd ones at 4:2:0 and a screen region can be any size. A keyframe
/// every two seconds, since a seek decodes from the one before it and
/// libx264's default is every 250 frames: over 8s at 30 fps, and 132s at the
/// 1.9 fps a recording was once guessed at.
fn ffmpeg_convert(ffmpeg: &Path, source: &Path, mp4: &Path, fps: Option<&str>) -> Result<(), String> {
    let mut command = std::process::Command::new(ffmpeg);
    command
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(source)
        .args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]);
    if let Some(fps) = fps {
        command.args(["-r", fps]);
    }
    command
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-force_key_frames", "expr:gte(t,n_forced*2)"])
        .args(["-movflags", "+faststart"])
        .arg(mp4);
    run("ffmpeg", command)
}

fn run(name: &str, mut command: std::process::Command) -> Result<(), String> {
    let out = command.output().map_err(|e| format!("could not run {name}: {e}"))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        let said = said.trim();
        let said = if said.is_empty() { String::from_utf8_lossy(&out.stdout).trim().to_string() } else { said.into() };
        return Err(format!("{name} could not encode the video: {said}"));
    }
    Ok(())
}

/// `ffmpeg` on `PATH`, or where a package manager puts it — a server started
/// by systemd or launchd has a short `PATH`.
fn ffmpeg() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    // winget's links, which a process started before the install has no
    // `PATH` entry for.
    let winget = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\WinGet\Links"));
    std::env::split_paths(&path)
        .chain(["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin", "/snap/bin"].map(PathBuf::from))
        .chain(winget.filter(|_| cfg!(windows)))
        .map(|dir| dir.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }))
        .find(|p| p.is_file())
}

/// The writer thread: frames go straight into `mdat` as they arrive, and the
/// index describing them is written once the channel closes.
fn write(mut file: File, rx: mpsc::Receiver<Frame>) -> io::Result<bool> {
    let ftyp = atom(b"ftyp", &[b"qt  ".as_slice(), &0x2005_0300u32.to_be_bytes(), b"qt  "].concat());
    file.write_all(&ftyp)?;
    let mdat_at = file.stream_position()?;
    file.write_all(&[0, 0, 0, 0])?;
    file.write_all(b"mdat")?;
    let mut samples: Vec<Sample> = Vec::new();
    let mut size: Option<(u16, u16)> = None;
    let mut truncated = false;
    for frame in rx {
        let Ok(jpeg) = base64::engine::general_purpose::STANDARD.decode(&frame.jpeg_base64) else { continue };
        let offset = file.stream_position()?;
        if offset + jpeg.len() as u64 > MAX_BYTES {
            truncated = true;
            continue;
        }
        if size.is_none() {
            size = jpeg_size(&jpeg);
        }
        file.write_all(&jpeg)?;
        samples.push(Sample { offset: offset as u32, size: jpeg.len() as u32, at: frame.at });
    }
    let Some((width, height)) = size.filter(|_| !samples.is_empty()) else {
        return Err(io::Error::other("no frames arrived: the page never painted while recording"));
    };
    let end = file.stream_position()?;
    file.seek(SeekFrom::Start(mdat_at))?;
    file.write_all(&((end - mdat_at) as u32).to_be_bytes())?;
    file.seek(SeekFrom::Start(end))?;
    let times: Vec<Instant> = samples.iter().map(|s| s.at).collect();
    file.write_all(&moov(&samples, &durations(&times), width, height))?;
    file.sync_all()?;
    Ok(truncated)
}

/// Each frame shows until the next arrives, capped at `GAP_CAP`, in
/// `TIMESCALE` units; the last is held for `HOLD_LAST`. Every frame starts on
/// the step nearest its time and after the last frame's ([`STEPS`]), so two
/// frames arriving within one step both survive, the later a step late, and
/// none is zero-length, which a player may skip.
fn durations(times: &[Instant]) -> Vec<u32> {
    let step = TIMESCALE / STEPS;
    let mut clock = Duration::ZERO;
    let mut steps: Vec<u32> = Vec::with_capacity(times.len() + 1);
    for (i, at) in times.iter().enumerate() {
        if i > 0 {
            clock += (*at - times[i - 1]).min(GAP_CAP);
        }
        let nearest = (clock.as_secs_f64() * STEPS as f64).round() as u32;
        steps.push(steps.last().map_or(nearest, |&last| nearest.max(last + 1)));
    }
    if let Some(&last) = steps.last() {
        steps.push(last + (HOLD_LAST.as_secs_f64() * STEPS as f64).round() as u32);
    }
    steps.windows(2).map(|w| (w[1] - w[0]) * step).collect()
}

/// A JPEG's width and height, off its start-of-frame marker.
fn jpeg_size(jpeg: &[u8]) -> Option<(u16, u16)> {
    let mut i = 2;
    while i + 9 < jpeg.len() {
        if jpeg[i] != 0xFF {
            return None;
        }
        let marker = jpeg[i + 1];
        let len = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
        // SOF0–SOF15, less DHT (C4), JPG (C8) and DAC (CC), which share the range.
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            let h = u16::from_be_bytes([jpeg[i + 5], jpeg[i + 6]]);
            let w = u16::from_be_bytes([jpeg[i + 7], jpeg[i + 8]]);
            return Some((w, h));
        }
        i += 2 + len;
    }
    None
}

fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

/// A version-0 full atom: one zero byte of version, three of flags.
fn full(kind: &[u8; 4], flags: u32, body: &[u8]) -> Vec<u8> {
    atom(kind, &[&flags.to_be_bytes()[..], body].concat())
}

const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

fn be(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// The movie's index: one video track, one sample per chunk, so every frame
/// carries its own offset and nothing needs grouping.
fn moov(samples: &[Sample], durations: &[u32], width: u16, height: u16) -> Vec<u8> {
    let total: u32 = durations.iter().sum();
    let n = samples.len() as u32;

    let mvhd = full(
        b"mvhd",
        0,
        &[
            be(&[0, 0, TIMESCALE, total, 0x0001_0000]),
            vec![0x01, 0x00],
            vec![0; 10],
            be(&MATRIX),
            vec![0; 24],
            be(&[2]),
        ]
        .concat(),
    );
    let tkhd = full(
        b"tkhd",
        0x3,
        &[
            be(&[0, 0, 1, 0, total, 0, 0]),
            vec![0; 8],
            be(&MATRIX),
            be(&[(width as u32) << 16, (height as u32) << 16]),
        ]
        .concat(),
    );
    let mdhd = full(b"mdhd", 0, &[be(&[0, 0, TIMESCALE, total]), vec![0x55, 0xC4, 0, 0]].concat());
    let hdlr = |kind: &[u8; 4], sub: &[u8; 4]| full(b"hdlr", 0, &[&kind[..], sub, &[0; 12], &[0]].concat());
    let vmhd = full(b"vmhd", 0x1, &[0; 8]);
    let dinf = atom(b"dinf", &full(b"dref", 0, &[be(&[1]), full(b"alis", 0x1, &[])].concat()));

    let mut compressor = [0u8; 32];
    compressor[0] = 10;
    compressor[1..11].copy_from_slice(b"Photo-JPEG");
    let entry = atom(
        b"jpeg",
        &[
            vec![0; 6],
            vec![0, 1],
            vec![0; 4],
            vec![0; 4],
            be(&[0, 0x200]),
            [width.to_be_bytes(), height.to_be_bytes()].concat(),
            be(&[72 << 16, 72 << 16, 0]),
            vec![0, 1],
            compressor.to_vec(),
            vec![0, 24, 0xFF, 0xFF],
        ]
        .concat(),
    );
    let stsd = full(b"stsd", 0, &[be(&[1]), entry].concat());
    let stts = full(
        b"stts",
        0,
        &[be(&[n]), durations.iter().flat_map(|d| be(&[1, *d])).collect()].concat(),
    );
    let stsc = full(b"stsc", 0, &be(&[1, 1, 1, 1]));
    let stsz = full(b"stsz", 0, &[be(&[0, n]), samples.iter().flat_map(|s| be(&[s.size])).collect()].concat());
    let stco = full(b"stco", 0, &[be(&[n]), samples.iter().flat_map(|s| be(&[s.offset])).collect()].concat());
    let stbl = atom(b"stbl", &[stsd, stts, stsc, stsz, stco].concat());

    let minf = atom(b"minf", &[vmhd, hdlr(b"dhlr", b"alis"), dinf, stbl].concat());
    let mdia = atom(b"mdia", &[mdhd, hdlr(b"mhlr", b"vide"), minf].concat());
    let trak = atom(b"trak", &[tkhd, mdia].concat());
    atom(b"moov", &[mvhd, trak].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dray-add-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const MP4_HEAD: &[u8] = b"\0\0\0\x18ftypmp42rest of a movie";

    #[test]
    fn an_mp4_is_copied_under_its_name_and_never_over_another() {
        let dir = temp_dir("copy");
        let filed = dir.join("recordings/s1");
        let source = dir.join("Login Flow.MP4");
        std::fs::write(&source, MP4_HEAD).unwrap();

        let first = add(&source, &filed, None).unwrap();
        assert_eq!(first, filed.join("login-flow.mp4"));
        assert_eq!(std::fs::read(&first).unwrap(), MP4_HEAD);
        assert_eq!(add(&source, &filed, None).unwrap(), filed.join("login-flow-2.mp4"));
        assert_eq!(add(&source, &filed, Some("the checkout")).unwrap(), filed.join("the-checkout.mp4"));
        assert!(source.exists(), "the source stays where the agent left it");
    }

    #[test]
    fn an_uppercase_mp4_in_place_is_filed_under_a_name_the_players_match() {
        let dir = temp_dir("upper");
        let source = dir.join("FLOW.MP4");
        std::fs::write(&source, MP4_HEAD).unwrap();
        let filed = add(&source, &dir, None).unwrap();
        // `flow-2.mp4` on a case-insensitive disk, where `FLOW.MP4` is `flow.mp4`.
        let name = filed.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("flow") && name.ends_with(".mp4"), "{name}");
        assert_eq!(std::fs::read(&filed).unwrap(), MP4_HEAD);
    }

    #[test]
    fn adds_at_once_never_share_a_name() {
        let dir = temp_dir("race");
        let filed = dir.join("recordings");
        let source = dir.join("clip.mp4");
        std::fs::write(&source, MP4_HEAD).unwrap();
        let runs: Vec<_> = (0..8)
            .map(|_| {
                let (source, filed) = (source.clone(), filed.clone());
                std::thread::spawn(move || add(&source, &filed, None).unwrap())
            })
            .collect();
        let mut paths: Vec<_> = runs.into_iter().map(|r| r.join().unwrap()).collect();
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), 8);
        for path in &paths {
            assert_eq!(std::fs::read(path).unwrap(), MP4_HEAD);
        }
        assert_eq!(std::fs::read_dir(&filed).unwrap().count(), 8, "no part file left behind");
    }

    #[test]
    fn a_screenshot_is_copied_as_the_picture_it_holds() {
        let dir = temp_dir("image");
        let filed = dir.join("recordings/s1");
        let png = dir.join("Sim Shot.PNG");
        let png_bytes = b"\x89PNG\r\n\x1a\nrest of a picture";
        std::fs::write(&png, png_bytes).unwrap();
        let first = add(&png, &filed, None).unwrap();
        assert_eq!(first, filed.join("sim-shot.png"));
        assert_eq!(std::fs::read(&first).unwrap(), png_bytes);
        // Named by what it holds: a JPEG saved as `.jpeg` is still `.jpg` here.
        let jpeg = dir.join("after.jpeg");
        std::fs::write(&jpeg, b"\xff\xd8\xff\xe0 a photo").unwrap();
        assert_eq!(add(&jpeg, &filed, None).unwrap(), filed.join("after.jpg"));
        assert_eq!(std::fs::read_dir(&filed).unwrap().count(), 2, "no part file left behind");
    }

    #[test]
    fn a_video_already_filed_answers_itself() {
        let dir = temp_dir("filed");
        let source = dir.join("flow.mp4");
        std::fs::write(&source, MP4_HEAD).unwrap();
        assert_eq!(add(&source, &dir, None).unwrap(), source);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    /// What the agent reads when nothing here can convert it, and nothing left
    /// behind for the chat to draw a player on. On a Mac this also proves
    /// `avconvert`'s refusal reaches the message.
    #[test]
    fn what_cannot_be_converted_is_refused_and_leaves_nothing() {
        let dir = temp_dir("refuse");
        let filed = dir.join("recordings");
        for name in ["notes.mov", "notes.mp4"] {
            let source = dir.join(name);
            std::fs::write(&source, "not a video at all").unwrap();
            let refused = add(&source, &filed, None).unwrap_err();
            assert!(!refused.is_empty());
            assert_eq!(std::fs::read_dir(&filed).unwrap().count(), 0, "{refused}");
        }
    }

    /// T3 Code found an agent asks for a secret in chat unless the way to ask
    /// is always in front of it, so every harness and the skill carry it.
    #[test]
    fn every_prompt_and_the_skill_say_how_to_ask_for_a_secret() {
        for prompt in [
            include_str!("harness/claude_code/system_prompt.md"),
            include_str!("harness/codex/developer_instructions.md"),
            include_str!("harness/fx/system_prompt.md"),
            include_str!("harness/grok/system_prompt.md"),
            include_str!("harness/pi/system_prompt.md"),
            include_str!("harness/opencode/system_prompt.md"),
            include_str!("../../../cli/skill/SKILL.md"),
        ] {
            assert!(prompt.contains("dray secret request"));
            assert!(prompt.contains("never invent one"));
        }
    }

    /// One line each, and a harness missing it is an agent whose videos draw as
    /// links on that harness alone.
    #[test]
    fn every_prompt_and_the_skill_name_the_command() {
        for prompt in [
            include_str!("harness/claude_code/system_prompt.md"),
            include_str!("harness/codex/developer_instructions.md"),
            include_str!("harness/fx/system_prompt.md"),
            include_str!("harness/grok/system_prompt.md"),
            include_str!("harness/pi/system_prompt.md"),
            include_str!("../../../cli/skill/SKILL.md"),
        ] {
            assert!(prompt.contains("dray video add"));
            assert!(prompt.contains("another machine"));
        }
    }

    const FRAME1: &[u8] = include_bytes!("fixtures/recording/frame1.jpg");
    const FRAME2: &[u8] = include_bytes!("fixtures/recording/frame2.jpg");

    #[test]
    fn gaps_are_capped_and_the_last_frame_held() {
        let t = Instant::now();
        let times = [t, t + Duration::from_millis(40), t + Duration::from_secs(20), t + Duration::from_secs(20)];
        // A second is 3000 units. On ffmpeg's 1/30s steps, 40ms rounds to one
        // step; on a Mac it stays 40ms. The frame arriving with the 20s gap
        // takes the next step either way.
        let held = if cfg!(target_os = "macos") { [120, 3000, 3, 4500] } else { [100, 3000, 100, 4500] };
        assert_eq!(durations(&times), held);
        assert!(durations(&[]).is_empty());
    }

    /// Frames a few milliseconds apart each keep a step of their own, so the
    /// 30 fps encode drops none of them.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn frames_closer_than_a_step_all_survive() {
        let t = Instant::now();
        let times: Vec<Instant> = (0..10).map(|i| t + Duration::from_millis(i * 5)).collect();
        let out = durations(&times);
        assert_eq!(out.len(), 10);
        assert!(out[..9].iter().all(|&d| d == TIMESCALE / FPS), "{out:?}");
    }

    /// `avconvert` keeps the timing it is given, so evenly spaced frames stay
    /// even rather than snapping to ffmpeg's steps.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_keeps_millisecond_timing() {
        let t = Instant::now();
        let times: Vec<Instant> = (0..3).map(|i| t + Duration::from_millis(i * 50)).collect();
        assert_eq!(durations(&times), vec![150, 150, 4500]);
    }

    #[test]
    fn reads_the_frame_size() {
        assert_eq!(jpeg_size(FRAME1), Some((160, 120)));
        assert_eq!(jpeg_size(b"not a jpeg at all"), None);
    }

    /// A recorder, or `None` on a Linux machine with no ffmpeg — where the
    /// refusal is what gets checked instead.
    fn started(dir: &Path, stem: &str) -> Option<Recorder> {
        match Recorder::start(dir, stem) {
            Ok(recorder) => Some(recorder),
            Err(e) if !cfg!(target_os = "macos") && ffmpeg().is_none() => {
                assert!(e.contains("dray server install"), "{e}");
                None
            }
            Err(e) => panic!("{e}"),
        }
    }

    /// The whole path, `avconvert` included: a muxer that writes an index
    /// AVFoundation cannot read fails here rather than on the reader's screen.
    #[test]
    fn records_frames_into_a_playable_mp4() {
        let dir = std::env::temp_dir().join(format!("dray-recording-{}", std::process::id()));
        let Some(recorder) = started(&dir, "test") else { return };
        let t = Instant::now();
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        recorder.frame(b64(FRAME1), t);
        recorder.frame(b64(FRAME2), t + Duration::from_millis(500));
        let (mp4, truncated) = recorder.finish(None).unwrap();
        assert!(!truncated);
        assert_eq!(mp4, dir.join("test.mp4"));
        assert!(std::fs::metadata(&mp4).unwrap().len() > 0);
        assert!(!dir.join("test.mov").exists());

        // Named, twice: the second takes a number rather than the first's place.
        for expected in ["checkout-flow.mp4", "checkout-flow-2.mp4"] {
            let recorder = Recorder::start(&dir, "again").unwrap();
            recorder.frame(b64(FRAME1), t);
            let (mp4, _) = recorder.finish(Some("Checkout flow")).unwrap();
            assert_eq!(mp4, dir.join(expected));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Frames a second apart come out at 30 fps rather than a rate guessed
    /// off them, with a keyframe every two seconds for a seek to start from.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_recording_plays_at_a_fixed_rate_with_frequent_keyframes() {
        let dir = std::env::temp_dir().join(format!("dray-recording-rate-{}", std::process::id()));
        let Some(recorder) = started(&dir, "rate") else { return };
        let t = Instant::now();
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        for i in 0..6u64 {
            recorder.frame(b64(if i % 2 == 0 { FRAME1 } else { FRAME2 }), t + Duration::from_secs(i));
        }
        let (mp4, _) = recorder.finish(None).unwrap();
        let probe = |entries: &str| {
            std::process::Command::new("ffprobe")
                .args(["-v", "error", "-select_streams", "v", "-of", "csv=p=0", "-show_entries", entries])
                .arg(&mp4)
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        };
        let Some(rate) = probe("stream=avg_frame_rate") else { return };
        assert_eq!(rate.trim(), "30/1");
        let keyframes: Vec<f64> = probe("packet=pts_time,flags")
            .unwrap()
            .lines()
            .filter(|l| l.contains(",K"))
            .filter_map(|l| l.split(',').next()?.parse().ok())
            .collect();
        assert!(keyframes.windows(2).all(|w| w[1] - w[0] <= 2.01), "{keyframes:?}");
        assert!(keyframes.len() >= 3, "{keyframes:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_slug_safely() {
        assert_eq!(slug("Checkout flow: step 2!"), "checkout-flow-step-2");
        assert_eq!(slug("../../etc/passwd"), "etc-passwd");
        assert_eq!(slug(".hidden"), "hidden");
        assert_eq!(slug("日本"), "");
        assert!(slug(&"a ".repeat(100)).len() <= 60);
    }

    #[test]
    fn a_discarded_recording_leaves_no_file() {
        let dir = std::env::temp_dir().join(format!("dray-recording-discard-{}", std::process::id()));
        let Some(recorder) = started(&dir, "gone") else { return };
        recorder.frame(base64::engine::general_purpose::STANDARD.encode(FRAME1), Instant::now());
        recorder.discard();
        assert!(!dir.join("gone.mov").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A conversion that fails once is tried again and keeps the video; one
    /// that keeps failing takes the `.mov` and any half-written `.mp4` with it.
    #[test]
    fn a_conversion_is_retried_then_the_recording_is_deleted() {
        let dir = temp_dir("convert-retry");
        let (mov, mp4) = (dir.join("r.mov"), dir.join("r.mp4"));
        let calls = std::cell::Cell::new(0);

        std::fs::write(&mov, b"frames").unwrap();
        let flaky = |_: &Path, to: &Path| {
            calls.set(calls.get() + 1);
            if calls.get() < 2 {
                return Err("busy".to_string());
            }
            std::fs::write(to, b"video").map_err(|e| e.to_string())
        };
        convert_or_discard(&mov, &mp4, flaky).unwrap();
        assert_eq!(calls.get(), 2);
        assert!(mp4.exists() && !mov.exists());

        calls.set(0);
        std::fs::remove_file(&mp4).unwrap();
        std::fs::write(&mov, b"frames").unwrap();
        let broken = |_: &Path, to: &Path| {
            calls.set(calls.get() + 1);
            let _ = std::fs::write(to, b"half");
            Err("Cannot Decode".to_string())
        };
        let err = convert_or_discard(&mov, &mp4, broken).unwrap_err();
        assert_eq!(calls.get(), CONVERT_TRIES);
        assert!(err.contains("Cannot Decode") && err.contains("deleted"), "{err}");
        assert!(!mov.exists() && !mp4.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recording_with_no_frames_says_so() {
        let dir = std::env::temp_dir().join(format!("dray-recording-empty-{}", std::process::id()));
        let Some(recorder) = started(&dir, "empty") else { return };
        let err = recorder.finish(None).unwrap_err();
        assert!(err.contains("no frames"), "{err}");
        assert!(!dir.join("empty.mov").exists(), "an empty recording leaves nothing behind");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
