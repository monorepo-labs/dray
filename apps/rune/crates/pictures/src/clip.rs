//! A recording or a video as a player takes it, wherever the file is.
//!
//! One on another machine is read a piece at a time over that server's `/file`,
//! as the player asks. Windows' player can't send the token that address wants,
//! and a Mac's refuses a plain `http` one. Linux's takes both, and has to: Rune
//! gives GStreamer more than it asks of such pieces, which spoils every frame.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use rune::{ByteStream, MediaSource, MediaStream};
use ui_base::App;
use ui_base::store::place::{LOCAL, server_of};
use ui_wire::Wire;

use crate::load::background;
use crate::player::Player;
use crate::source::is_path;

/// What a player is made from.
pub enum Clip {
    Source(MediaSource),
    /// An address, and the `Authorization` it wants.
    Request(String, String),
    /// Dray's player, open already.
    Open(Player),
}

impl Clip {
    /// A player of it, muted.
    pub fn player(self) -> Player {
        match self {
            Clip::Source(source) => Player::System(rune::Player::new(source)),
            Clip::Request(url, token) => Player::System(asking(url, token).video()),
            Clip::Open(player) => player,
        }
    }

    /// A player of its sound, for one with no picture.
    pub fn sound(self) -> Player {
        match self {
            Clip::Source(source) => Player::System(rune::Player::audio(source)),
            Clip::Request(url, token) => Player::System(asking(url, token).audio()),
            Clip::Open(player) => player,
        }
    }

    /// A player of its picture alone.
    pub(crate) fn silent(self) -> Player {
        match self {
            Clip::Source(source) => Player::System(rune::Player::video_only(source)),
            Clip::Request(url, token) => Player::System(asking(url, token).video_only()),
            Clip::Open(player) => player,
        }
    }
}

fn asking(url: String, token: String) -> rune::MediaRequest {
    rune::Player::request(url).header("Authorization", token)
}

/// Hands `then` what plays the clip at `path`, at once for a file here or on the
/// web. The error is why its server gave nothing.
pub fn clip(app: &mut App, path: &str, then: impl FnOnce(&mut App, Result<Clip, String>) + Send + 'static) {
    let (wire, path) = (app.wire().clone(), path.to_string());
    let waits = is_far(&path) && !cfg!(target_os = "linux") || ui_decoder::alone();
    if !waits {
        return then(app, clip_now(&wire, &path, || true));
    }
    background(
        app,
        move || clip_now(&wire, &path, || true),
        move |app, clip, _| then(app, clip),
    );
}

/// [`clip`], of a file that Dray's player had before, `at` seconds in.
pub fn clip_of_own(
    app: &mut App,
    path: &str,
    at: f64,
    then: impl FnOnce(&mut App, Result<Clip, String>) + Send + 'static,
) {
    let (wire, path) = (app.wire().clone(), path.to_string());
    background(
        app,
        move || own(source_now(&wire, &path, || true)?, at, || true).map(Clip::Open),
        move |app, clip, _| then(app, clip),
    );
}

/// Dray's player of `source`, waited for. Never on the UI's thread.
pub(crate) fn own(source: MediaSource, at: f64, wanted: impl Fn() -> bool) -> Result<Player, String> {
    ui_decoder::open(source, at, false, wanted).map(Player::Own)
}

/// [`clip`], waited for. Never on the UI's thread for another machine's.
pub(crate) fn clip_now(
    wire: &Wire,
    path: &str,
    wanted: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<Clip, String> {
    if ui_decoder::alone() {
        let source = source_now(wire, path, wanted)?;
        // One it can't play goes the way a Mac's does: by the system's player, which refuses it too.
        return Ok(own(source.clone(), 0.0, || true).map_or(Clip::Source(source), Clip::Open));
    }
    if is_far(path) && cfg!(target_os = "linux") {
        let (url, token) = wire.file_at(path)?;
        return Ok(Clip::Request(url, token));
    }
    source_now(wire, path, wanted).map(Clip::Source)
}

/// The clip at `path` for what reads stills off one, waited for. Never on the UI's thread.
pub(crate) fn source_now(
    wire: &Wire,
    path: &str,
    wanted: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<MediaSource, String> {
    if !is_far(path) {
        return Ok(here(path));
    }
    // One byte brings its whole first block, which is where a player starts.
    let first = wire.file_now(path, Some((0, Some(0))), wanted)?;
    let far = Far {
        wire: wire.clone(),
        path: path.into(),
        len: first.span.map_or(first.body.len() as u64, |span| span.len),
        kind: first.kind,
        ext: path.rsplit_once('.').map_or("mp4", |(_, ext)| ext).to_lowercase(),
    };
    Ok(MediaStream::new(Arc::new(far)).into())
}

/// Whether the file at `path` is on another machine.
pub(crate) fn is_far(path: &str) -> bool {
    is_path(path) && server_of(path) != LOCAL
}

fn here(path: &str) -> MediaSource {
    if is_path(path) {
        MediaSource::File(PathBuf::from(path))
    } else {
        path.into()
    }
}

struct Far {
    wire: Wire,
    path: String,
    len: u64,
    kind: String,
    ext: String,
}

impl ByteStream for Far {
    fn len(&self) -> u64 {
        self.len
    }

    fn mime(&self) -> &str {
        &self.kind
    }

    fn ext(&self) -> &str {
        &self.ext
    }

    fn read_at(&self, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
        let end = offset.saturating_add(dst.len() as u64).min(self.len);
        if offset >= end {
            return Ok(0);
        }
        let read = self.wire.file_now(&self.path, Some((offset, Some(end - 1))), || true);
        let read = read.map_err(io::Error::other)?;
        // A server that takes no spans sends the whole file.
        let skip = offset - read.span.map_or(0, |span| span.first);
        let body = read.body.get(skip as usize..).unwrap_or_default();
        let count = body.len().min(dst.len());
        dst[..count].copy_from_slice(&body[..count]);
        Ok(count)
    }
}

#[cfg(test)]
#[path = "tests/clip.rs"]
mod tests;
