//! A server's files: pictures, recordings and videos, and files sent to one.
//!
//! Each comes over its server's `/file` route, This Mac's too. A path in an
//! agent's message can name anything, and the server is what checks it, by the
//! real path behind any `..` or link.

use std::collections::VecDeque;
use std::fmt;
use std::io::SeekFrom;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dray_core::attachments::MAX_UPLOAD_BYTES;
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, HeaderName, RANGE};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::{Event, LOCAL, OnSignal, Signal};

/// Where a server answers HTTP, beside its socket.
#[derive(Clone)]
pub struct Address {
    /// `http(s)://host:port`.
    pub base: String,
    pub token: String,
    /// The machine behind it this is for, where `base` relays for one.
    pub via: Option<String>,
}

impl Address {
    /// From the `ws(s)://` address its socket opens.
    pub fn of_socket(url: &str, token: &str, via: Option<&str>) -> Address {
        let base = match url.strip_prefix("wss://") {
            Some(rest) => format!("https://{rest}"),
            None => url.replacen("ws://", "http://", 1),
        };
        Address {
            base,
            token: token.into(),
            via: via.map(str::to_string),
        }
    }

    /// The address of the file at `path`, and the header that lets one read it.
    pub(crate) fn file(&self, path: &str) -> Result<(String, String), String> {
        let asked = [("path", path)].into_iter().chain(self.via());
        let url = reqwest::Url::parse_with_params(&format!("{}/file", self.base), asked);
        let url = url.map_err(|e| e.to_string())?;
        Ok((url.into(), format!("Bearer {}", self.token)))
    }

    fn via(&self) -> Vec<(&'static str, &str)> {
        self.via.iter().map(|machine| ("via", machine.as_str())).collect()
    }
}

/// Leaves the token out, so an address in a log gives nothing away.
impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Address")
            .field("base", &self.base)
            .field("via", &self.via)
            .finish_non_exhaustive()
    }
}

/// Where a server answers, or why it does not.
type At = Result<Address, String>;

/// What a read of a file answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    /// Its media type, `application/octet-stream` where it is not one Dray draws.
    pub kind: String,
    /// The span these bytes are and the file's whole length, for a read that named one.
    pub span: Option<Span>,
    pub body: Arc<[u8]>,
}

/// The first byte, and the length of the whole file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub first: u64,
    pub len: u64,
}

/// Bytes `first` to `last` of a file, both counted. `None` for `last` is as
/// much as one answer carries; a player asks again where it ended.
pub type Ask = (u64, Option<u64>);

/// `(server, path)`.
type FileKey = (String, String);

/// Everything held of servers' files.
#[derive(Default)]
pub(crate) struct Files {
    pictures: Mutex<Pictures>,
    blocks: Mutex<Blocks>,
}

impl Files {
    /// A file whole, or one span of it. `at` is only asked for what is
    /// not held, so a picture already seen still draws with its server down.
    pub(crate) async fn read(&self, at: &At, key: FileKey, ask: Option<Ask>) -> Result<Fetched, String> {
        match ask {
            // Nothing saved by holding blocks of a file on this disk, and a
            // recording made again would play its old take.
            Some((first, last)) if key.0 == LOCAL => download(at, &key.1, Some((first, last_of(first, last)))).await,
            Some((first, last)) => self.range(at, key, first, last).await,
            None => self.whole(at, key).await,
        }
    }

    /// Attachments are kept, since a transcript drawn again asks for every
    /// picture in it again.
    async fn whole(&self, at: &At, key: FileKey) -> Result<Fetched, String> {
        let keep = is_attachment(&key.1);
        if keep && let Some(hit) = self.pictures.lock().unwrap().get(&key) {
            return Ok(hit);
        }
        let fetched = download(at, &key.1, None).await?;
        if keep {
            self.pictures.lock().unwrap().put(key, fetched.clone());
        }
        Ok(fetched)
    }

    /// One span of a remote file, for a video, read through [`Blocks`]. A
    /// player walks an MP4 box by box, each read waiting on the last, so
    /// passing each through cost a round trip per box header and a
    /// recording's metadata took minutes to arrive (#823). A miss fetches
    /// whole aligned blocks, and the rest of the walk answers from memory.
    async fn range(&self, at: &At, file: FileKey, first: u64, last: Option<u64>) -> Result<Fetched, String> {
        let last = last_of(first, last);
        let (from, to) = (first / BLOCK, last / BLOCK);
        let missing = {
            let mut blocks = self.blocks.lock().unwrap();
            blocks.first_missing(&file, from, to).map(|start| {
                // Reading on from a held block is playback, which crosses a
                // block a second at a recording's bitrate; one round trip a
                // block only just kept up through a tunnel. A first read or a
                // seek stays one block, so its frame comes sooner.
                let playing = start > 0 && blocks.fresh(&file, start - 1).is_some();
                (start, if playing { to.max(start + READ_AHEAD - 1) } else { to })
            })
        };
        if let Some((start, to)) = missing {
            let ask = (start * BLOCK, to.saturating_add(1).saturating_mul(BLOCK) - 1);
            let fetched = download(at, &file.1, Some(ask)).await?;
            // A server answering the whole file: every block is in it.
            let span = fetched.span.unwrap_or(Span {
                first: 0,
                len: fetched.body.len() as u64,
            });
            self.blocks
                .lock()
                .unwrap()
                .put(&file, span, &fetched.kind, &fetched.body);
        }
        let hit = self.blocks.lock().unwrap().read(&file, first, last);
        match hit {
            Some(hit) => Ok(hit),
            // `first`'s block went while the fetch waited, aged out or pushed
            // out by another file's reads, so the span is asked for itself.
            None => download(at, &file.1, Some((first, last))).await,
        }
    }
}

/// The last byte one answer carries of an ask.
fn last_of(first: u64, last: Option<u64>) -> u64 {
    last.unwrap_or(u64::MAX)
        .min(first.saturating_add(SPAN_LIMIT - 1))
        .max(first)
}

/// Bytes per cached block. A whole MP4 header fits in the first one.
const BLOCK: u64 = 1 << 20;
/// Most bytes one answer carries: a frame's worth sooner, rather than the
/// whole file late.
const SPAN_LIMIT: u64 = 4 * BLOCK;
/// Blocks one miss fetches during playback.
const READ_AHEAD: u64 = 4;
/// Blocks held across every file, least recently used going first.
const BLOCKS_HELD: usize = 64;
/// How long a block is trusted. A recording is rewritten under the same name
/// and nothing on the wire says it changed, so a block outliving its viewing
/// would play the old take.
const BLOCK_TTL: Duration = Duration::from_secs(120);

struct Block {
    file: FileKey,
    index: u64,
    fetched: Instant,
    /// The whole file's length and type, carried on every block so any one
    /// answers for them.
    len: u64,
    kind: String,
    bytes: Arc<[u8]>,
}

#[derive(Default)]
struct Blocks {
    held: VecDeque<Block>,
}

impl Blocks {
    fn fresh(&mut self, file: &FileKey, index: u64) -> Option<&Block> {
        self.held.retain(|b| b.fetched.elapsed() < BLOCK_TTL);
        self.held.iter().find(|b| b.index == index && b.file == *file)
    }

    /// The first block in `from..=to` not held, stopping at the file's end
    /// where a held block says where that is.
    fn first_missing(&mut self, file: &FileKey, from: u64, to: u64) -> Option<u64> {
        for index in from..=to {
            match self.fresh(file, index) {
                Some(b) if index.saturating_add(1).saturating_mul(BLOCK) >= b.len => return None,
                Some(_) => {}
                None => return Some(index),
            }
        }
        None
    }

    /// Files `body`, which starts at `span.first`: block-aligned, since every
    /// ask made here is.
    fn put(&mut self, file: &FileKey, span: Span, kind: &str, body: &[u8]) {
        for (n, chunk) in body.chunks(BLOCK as usize).enumerate() {
            let index = span.first / BLOCK + n as u64;
            // A short block is only whole at the file's end.
            if chunk.len() as u64 != BLOCK && index * BLOCK + chunk.len() as u64 != span.len {
                break;
            }
            self.held.retain(|b| !(b.index == index && b.file == *file));
            self.held.push_back(Block {
                file: file.clone(),
                index,
                fetched: Instant::now(),
                len: span.len,
                kind: kind.to_string(),
                bytes: chunk.into(),
            });
        }
        while self.held.len() > BLOCKS_HELD {
            self.held.pop_front();
        }
    }

    /// Bytes `first..=last`, cut short where a block is missing or the file
    /// ends; `None` where not even `first` is held.
    fn read(&mut self, file: &FileKey, first: u64, last: u64) -> Option<Fetched> {
        let (len, kind) = {
            let b = self.fresh(file, first / BLOCK)?;
            (b.len, b.kind.clone())
        };
        let last = last.min(len.checked_sub(1)?);
        if first > last {
            return None;
        }
        let mut body = Vec::with_capacity((last - first + 1) as usize);
        for index in first / BLOCK..=last / BLOCK {
            let Some(at) = self.held.iter().position(|b| b.index == index && b.file == *file) else {
                break;
            };
            // Touched, so the block being played is the last one dropped.
            let block = self.held.remove(at)?;
            let start = (first.max(index * BLOCK) - index * BLOCK) as usize;
            let end = ((last + 1).min(index * BLOCK + block.bytes.len() as u64) - index * BLOCK) as usize;
            body.extend_from_slice(&block.bytes[start..end]);
            self.held.push_back(block);
        }
        Some(Fetched {
            kind,
            span: Some(Span { first, len }),
            body: body.into(),
        })
    }
}

/// `bytes a-b/len`.
fn content_range(header: &str) -> Option<Span> {
    let (span, len) = header.strip_prefix("bytes ")?.split_once('/')?;
    Some(Span {
        first: span.split_once('-')?.0.parse().ok()?,
        len: len.parse().ok()?,
    })
}

/// Written once under a fresh uuid (`attachments/<session>/<uuid>.<ext>`)
/// and never rewritten, so a copy can't go stale. Recordings are kept by a
/// name a re-recording overwrites, so they are always fetched. The uuid is
/// what tells Dray's own from a project's `attachments` folder, which the
/// Files view also reads through `/file` and whose files do change.
fn is_attachment(path: &str) -> bool {
    let path = Path::new(path);
    let named_by_dray = path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok());
    let folder = path.components().rev().nth(2);
    named_by_dray && folder.is_some_and(|c| c.as_os_str() == "attachments")
}

/// Most bytes [`Pictures`] holds; a screenshot is 0.1–1.5MB.
const PICTURES_BUDGET: usize = 64 << 20;

/// Least recently used goes first. In memory only, so a relaunch fetches each
/// picture once more.
#[derive(Default)]
struct Pictures {
    entries: VecDeque<(FileKey, Fetched)>,
    bytes: usize,
}

impl Pictures {
    fn get(&mut self, key: &FileKey) -> Option<Fetched> {
        let at = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(at)?;
        let hit = entry.1.clone();
        self.entries.push_back(entry);
        Some(hit)
    }

    fn put(&mut self, key: FileKey, file: Fetched) {
        if file.body.len() > PICTURES_BUDGET / 4 || self.entries.iter().any(|(k, _)| *k == key) {
            return;
        }
        self.bytes += file.body.len();
        self.entries.push_back((key, file));
        while self.bytes > PICTURES_BUDGET {
            let Some((_, old)) = self.entries.pop_front() else {
                break;
            };
            self.bytes -= old.body.len();
        }
    }
}

async fn download(at: &At, path: &str, span: Option<(u64, u64)>) -> Result<Fetched, String> {
    let at = at.as_ref().map_err(String::clone)?;
    let mut request = dray_core::http()
        .get(format!("{}/file", at.base))
        .query(&[("path", path)])
        .query(&at.via())
        .bearer_auth(&at.token);
    if let Some((first, last)) = span {
        request = request.header(RANGE, format!("bytes={first}-{last}"));
    }
    let response = request.send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(response.status().to_string());
    }
    let header = |name: HeaderName| response.headers().get(name)?.to_str().ok().map(str::to_string);
    let kind = header(CONTENT_TYPE).unwrap_or_else(|| UNKNOWN.into());
    let span = header(CONTENT_RANGE).as_deref().and_then(content_range);
    let body = response.bytes().await.map_err(|e| e.to_string())?;
    Ok(Fetched {
        kind,
        span,
        body: body[..].into(),
    })
}

const UNKNOWN: &str = "application/octet-stream";

/// The server's own table, for a snapshot.
fn kind_of(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("avi") => "video/x-msvideo",
        Some("m4a") => "audio/mp4",
        _ => UNKNOWN,
    }
}

/// A file off the disk, for a snapshot. Only a real file, since a device has no end.
pub(crate) async fn read_disk(path: &Path, ask: Option<Ask>) -> Result<Fetched, String> {
    let failed = |e: std::io::Error| e.to_string();
    let kind = kind_of(path).to_string();
    let len = match tokio::fs::metadata(path).await.map_err(failed)? {
        meta if meta.is_file() => meta.len(),
        _ => return Err("not a file".into()),
    };
    let Some((first, last)) = ask else {
        let body = tokio::fs::read(path).await.map_err(failed)?.into();
        return Ok(Fetched { kind, span: None, body });
    };
    let mut file = tokio::fs::File::open(path).await.map_err(failed)?;
    if first >= len {
        return Err("416 Range Not Satisfiable".into());
    }
    let last = last_of(first, last);
    file.seek(SeekFrom::Start(first)).await.map_err(failed)?;
    let mut body = Vec::new();
    let take = last.min(len - 1) - first + 1;
    file.take(take).read_to_end(&mut body).await.map_err(failed)?;
    Ok(Fetched {
        kind,
        span: Some(Span { first, len }),
        body: body.into(),
    })
}

/// Copies a file on this Mac to the server at `at` and answers where it landed
/// there, which is what a send names in its place. Streamed, with
/// `upload_progress` `{id, sent, total}` per chunk read, so the composer's
/// tile can say how far it has got.
pub(crate) async fn upload(at: At, path: String, id: String, on_signal: OnSignal) -> Result<String, String> {
    let name = Path::new(&path)
        .file_name()
        .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    let unreadable = |e: std::io::Error| format!("Could not read {name}: {e}");
    let file = tokio::fs::File::open(&path).await.map_err(unreadable)?;
    let total = file.metadata().await.map_err(unreadable)?.len();
    if total > MAX_UPLOAD_BYTES {
        return Err(format!("{name} is over 100MB, the most a remote server takes."));
    }
    let at = at?;
    let chunks = futures::stream::unfold((file, 0u64), move |(mut file, sent)| {
        let (id, on_signal) = (id.clone(), on_signal.clone());
        async move {
            let mut buf = vec![0; 256 * 1024];
            let n = match file.read(&mut buf).await {
                Ok(0) => return None,
                Ok(n) => n,
                Err(e) => return Some((Err(e), (file, sent))),
            };
            buf.truncate(n);
            let sent = sent + n as u64;
            on_signal(Signal::Event(Event {
                server: LOCAL.into(),
                name: "upload_progress".into(),
                payload: json!({ "id": id, "sent": sent, "total": total }),
            }));
            Some((Ok(buf), (file, sent)))
        }
    });
    let failed = |e: reqwest::Error| format!("Could not upload {name}: {e}");
    let response = dray_core::http()
        .post(format!("{}/upload", at.base))
        .query(&[("name", name.as_str())])
        .query(&at.via())
        .bearer_auth(&at.token)
        // The route reads exactly this many bytes and refuses a chunked body.
        .header(CONTENT_LENGTH, total)
        .body(reqwest::Body::wrap_stream(chunks))
        .send()
        .await
        .map_err(failed)?;
    // A server older than this route reads the request as a socket handshake
    // and refuses it, which is the one cure worth naming.
    if !response.status().is_success() {
        return Err(format!(
            "Could not upload {name} ({}). Update Dray on the server if it is older than this app.",
            response.status()
        ));
    }
    response.text().await.map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(n: u64) -> Vec<u8> {
        (0..n).map(|i| (i % 251) as u8).collect()
    }

    fn at(first: u64, len: u64) -> Span {
        Span { first, len }
    }

    /// A player's box walk: after one block lands, every small ask is answered
    /// from it, and an answer never runs past the file's end.
    #[test]
    fn a_video_is_read_in_blocks() {
        let file = ("s".to_string(), "/v.mp4".to_string());
        let len = BLOCK * 2 + 10;
        let body = body(len);
        let mut blocks = Blocks::default();
        assert_eq!(blocks.first_missing(&file, 0, 0), Some(0));

        blocks.put(&file, at(0, len), "video/mp4", &body[..(BLOCK * 2) as usize]);
        assert_eq!(blocks.first_missing(&file, 0, 1), None);
        let box_header = blocks.read(&file, 28, 35).unwrap();
        assert_eq!(box_header.body[..], body[28..36]);
        assert_eq!(box_header.span, Some(at(28, len)));

        // Across a block edge, and cut short where the next block is missing.
        let across = blocks.read(&file, BLOCK - 4, BLOCK * 3).unwrap();
        assert_eq!(across.body[..], body[(BLOCK - 4) as usize..(BLOCK * 2) as usize]);
        assert_eq!(blocks.first_missing(&file, 2, 3), Some(2));

        // The short last block is whole, and nothing is asked past it.
        blocks.put(&file, at(BLOCK * 2, len), "video/mp4", &body[(BLOCK * 2) as usize..]);
        assert_eq!(blocks.first_missing(&file, 2, 5), None);
        let tail = blocks.read(&file, BLOCK * 2, u64::MAX).unwrap();
        assert_eq!(tail.body[..], body[(BLOCK * 2) as usize..]);
        assert!(blocks.read(&file, len, len + 5).is_none());
    }

    /// A body cut off mid-block files the whole blocks before it alone, or a
    /// short block would answer as though the file ended there.
    #[test]
    fn a_short_block_mid_file_is_not_kept() {
        let file = ("s".to_string(), "/v.mp4".to_string());
        let mut blocks = Blocks::default();
        blocks.put(&file, at(0, BLOCK * 4), "video/mp4", &vec![0; (BLOCK + 5) as usize]);
        assert_eq!(blocks.first_missing(&file, 0, 1), Some(1));
    }

    #[test]
    fn reads_what_a_range_answered() {
        assert_eq!(
            content_range("bytes 1048576-2097151/29806920"),
            Some(at(1048576, 29806920))
        );
        assert_eq!(content_range("bytes */10"), None);
    }

    #[test]
    fn keeps_attachments_alone_within_budget() {
        assert!(is_attachment(
            "/home/u/.dray/attachments/s1/019a2b3c-4d5e-7f60-8a9b-0c1d2e3f4a5b.png"
        ));
        assert!(!is_attachment("/repo/attachments/demo/clip.mp4"));
        assert!(!is_attachment("/home/u/.dray/browser/recordings/s1/flow.mp4"));
        assert!(!is_attachment("/home/u/attachments/flow.mp4"));

        let key = |n: usize| ("srv".to_string(), format!("/a/{n}"));
        let picture = |bytes: usize| Fetched {
            kind: "image/png".into(),
            span: None,
            body: vec![0; bytes].into(),
        };
        let mut cache = Pictures::default();
        for n in 0..8 {
            cache.put(key(n), picture(PICTURES_BUDGET / 8));
        }
        assert!(cache.get(&key(0)).is_some(), "touched, so newest");
        cache.put(key(8), picture(PICTURES_BUDGET / 8));
        assert!(cache.get(&key(1)).is_none(), "oldest untouched goes");
        assert!(cache.get(&key(0)).is_some());
        assert!(cache.bytes <= PICTURES_BUDGET);

        cache.put(key(9), picture(PICTURES_BUDGET));
        assert!(cache.get(&key(9)).is_none(), "one file can't empty it");
    }

    #[test]
    fn an_address_is_its_sockets_and_never_prints_its_token() {
        let on = Address::of_socket("wss://box.example/", "t", Some("m"));
        assert_eq!(on.base, "https://box.example/");
        assert_eq!(on.via(), [("via", "m")]);
        let secret = Address::of_socket("wss://box.example", "s3cret", Some("m"));
        let (url, header) = secret.file("/a b/c&d.mp4").unwrap();
        assert_eq!(url, "https://box.example/file?path=%2Fa+b%2Fc%26d.mp4&via=m");
        assert_eq!(header, "Bearer s3cret");
        let printed = format!("{secret:?}");
        assert!(
            printed.contains("box.example") && !printed.contains("s3cret"),
            "{printed}"
        );
        assert_eq!(
            Address::of_socket("ws://127.0.0.1:7", "t", None).base,
            "http://127.0.0.1:7"
        );
    }

    #[tokio::test]
    async fn a_snapshot_reads_a_real_file_off_the_disk() {
        let path = std::env::temp_dir().join(format!("wire-{}.png", uuid::Uuid::new_v4()));
        let bytes = body(100);
        std::fs::write(&path, &bytes).unwrap();
        let whole = read_disk(&path, None).await.unwrap();
        assert_eq!((whole.kind.as_str(), &whole.body[..]), ("image/png", &bytes[..]));
        let part = read_disk(&path, Some((90, Some(500)))).await.unwrap();
        assert_eq!((part.span, &part.body[..]), (Some(at(90, 100)), &bytes[90..]));
        assert_eq!(
            read_disk(&path, Some((5, Some(5)))).await.unwrap().body[..],
            bytes[5..6]
        );
        assert!(read_disk(&path, Some((100, None))).await.is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(read_disk(&path, None).await.is_err());
        for (endless, ask) in [("/dev/zero", None), ("/dev/zero", Some((0, None))), ("/tmp", None)] {
            assert!(read_disk(Path::new(endless), ask).await.is_err());
        }
    }
}
