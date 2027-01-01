//! What plays a file that the system's video player came to nothing with.
//!
//! One that holds only sound takes a player of sounds: a Mac's and Windows' video
//! player fail such a file. Linux's plays it, but never has a picture to show. All
//! else is for Dray's own player, where this build has it.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::live::Wake;
use rune::{MediaInfo, MediaSource, PlayerState};
use ui_base::App;

use crate::clip::{Clip, clip, own};
use crate::load::background;
use crate::player::Player;

/// How long a player of sounds has to open.
const PATIENCE: Duration = Duration::from_secs(10);

/// Whether `player`, of a video, shows no picture, so that [`another`] may do better.
pub fn came_to_nothing(player: &Player) -> bool {
    if player.is_own() || player.is_audio() {
        return false;
    }
    let unseen = player.natural_size().is_none();
    match player {
        Player::System(system) => match system.state() {
            PlayerState::Loading => false,
            PlayerState::Failed(_) => ui_decoder::here() || unseen && !cfg!(target_os = "linux"),
            _ => unseen && system.has_sound() == Some(true),
        },
        Player::Own(_) => false,
    }
}

/// Hands `then` another player of the file at `path`, which `player` can't show, or
/// nothing where none here can. One with a picture never gets a player of its sound,
/// which would pass for all of it. Linux is not asked, as its video player has always
/// played the sound of one whose picture it has no decoder for.
pub fn another(
    app: &mut App,
    path: &str,
    player: &Player,
    then: impl FnOnce(&mut App, Option<Player>) + Send + 'static,
) {
    if cfg!(target_os = "linux") && !ui_decoder::here() {
        return clip(app, path, move |app, clip| then(app, clip.ok().map(Clip::sound)));
    }
    let source = player.source().clone();
    background(app, move || other(source), move |app, player, _| then(app, player));
}

fn other(source: MediaSource) -> Option<Player> {
    let sounds = only_sound(&source);
    if !ui_decoder::here() {
        return sounds.then(|| Clip::Source(source).sound());
    }
    if sounds {
        let player = Clip::Source(source.clone()).sound();
        if opens(&player) {
            return Some(player);
        }
    }
    let player = own(source, 0.0, || true);
    player.inspect_err(|e| log::info!("no player takes it: {e}")).ok()
}

/// Waits for `player` to open.
fn opens(player: &Player) -> bool {
    let (until, wake) = (Instant::now() + PATIENCE, Wake::new(Arc::new(|| {})));
    while Instant::now() < until {
        player.nudge(&wake);
        match player.state() {
            PlayerState::Loading => std::thread::sleep(Duration::from_millis(10)),
            PlayerState::Failed(_) => return false,
            _ => return true,
        }
    }
    false
}

/// Whether there is sound in `source` and no picture. It reads the file.
fn only_sound(source: &MediaSource) -> bool {
    let matroska = match source {
        MediaSource::File(path) => File::open(path)
            .ok()
            .and_then(|mut file| tracks(&mut |at, into| file.seek(SeekFrom::Start(at)).and_then(|_| file.read(into)))),
        MediaSource::Stream(stream) => tracks(&mut |at, into| stream.read_at(at, into)),
        MediaSource::Url(_) => None,
    };
    match matroska {
        Some(found) => found.sound && !found.picture,
        None => MediaInfo::probe(source.clone()).is_ok_and(|info| info.has_sound && info.natural_size.is_none()),
    }
}

/// The tracks a WebM or Matroska file says it has. A Mac opens neither, so it
/// can't tell one that is all sound.
#[derive(Debug, Default, PartialEq)]
struct Tracks {
    picture: bool,
    sound: bool,
}

const HEADER: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const CLUSTER: u32 = 0x1F43_B675;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK: u32 = 0xAE;
const TRACK_TYPE: u32 = 0x83;
/// Elements read of one parent, so that a broken file ends too.
const MOST: usize = 512;

type ReadAt<'a> = dyn FnMut(u64, &mut [u8]) -> io::Result<usize> + 'a;

struct Element {
    id: u32,
    body: u64,
    /// `u64::MAX` for one that runs on till its parent ends.
    end: u64,
}

/// None for a file that is no Matroska, or names no tracks before what is in them.
fn tracks(read: &mut ReadAt) -> Option<Tracks> {
    let header = element(read, 0).filter(|e| e.id == HEADER)?;
    let segment = element(read, header.end).filter(|e| e.id == SEGMENT)?;
    let list = children(read, &segment)
        .into_iter()
        .find(|e| e.id == TRACKS)
        .filter(|list| list.end != u64::MAX)?;
    let mut found = Tracks::default();
    for track in children(read, &list).iter().filter(|e| e.id == TRACK) {
        let kinds = children(read, track).into_iter().filter(|e| e.id == TRACK_TYPE);
        for kind in kinds {
            let mut last = [0];
            fill(read, kind.end.checked_sub(1)?, &mut last);
            found.picture |= last[0] == 1;
            found.sound |= last[0] == 2;
        }
    }
    Some(found)
}

/// What is in `parent`, up to the tracks or the first of what they hold.
fn children(read: &mut ReadAt, parent: &Element) -> Vec<Element> {
    let mut found: Vec<Element> = Vec::new();
    let mut at = parent.body;
    while at < parent.end && found.len() < MOST {
        let Some(child) = element(read, at) else { break };
        at = child.end;
        let last = matches!(child.id, TRACKS | CLUSTER);
        found.push(child);
        if last {
            break;
        }
    }
    found
}

fn element(read: &mut ReadAt, at: u64) -> Option<Element> {
    let mut head = [0; 12];
    let got = fill(read, at, &mut head);
    let head = &head[..got];
    let wide = |first: u8| first.leading_zeros() as usize + 1;
    let long = wide(*head.first()?);
    let id = head.get(..long).filter(|id| id.len() <= 4)?;
    let id = id.iter().fold(0, |id, byte| id << 8 | u32::from(*byte));
    let size = head.get(long..)?;
    let size = size.get(..wide(*size.first()?)).filter(|size| size.len() <= 8)?;
    let ones = (1 << (7 * size.len())) - 1;
    let body = at + (long + size.len()) as u64;
    let size = size.iter().fold(0, |size, byte| size << 8 | u64::from(*byte)) & ones;
    let end = if size == ones {
        u64::MAX
    } else {
        body.checked_add(size)?
    };
    Some(Element { id, body, end })
}

/// Reads as much of `into` as there is, and says how much that was.
fn fill(read: &mut ReadAt, at: u64, into: &mut [u8]) -> usize {
    let mut got = 0;
    while got < into.len() {
        match read(at + got as u64, &mut into[got..]) {
            Ok(0) | Err(_) => break,
            Ok(count) => got += count,
        }
    }
    got
}

#[cfg(test)]
#[path = "tests/sound.rs"]
mod tests;
