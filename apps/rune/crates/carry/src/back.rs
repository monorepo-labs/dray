//! Writing one word into the other app's store, for when it opens next.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::stores::{Error, Places, WINDOWS_ORIGIN, place};

/// Keeps `value` under `key` in the other app's own store. One it never made
/// needs nothing said: it opens on Stable.
pub fn say(places: &Places, key: &str, value: &str) -> Result<(), Error> {
    let Some(store) = place(places).filter(|store| store.exists()) else {
        return Ok(());
    };
    let said = if cfg!(windows) {
        chromium(&store, WINDOWS_ORIGIN, key, value)
    } else {
        webkit(&store, key, value)
    };
    said.map_err(|e| format!("{}: {e}", store.display()).into())
}

/// A row of WebKit's table, as it writes one: a value in UTF-16.
pub fn webkit(store: &Path, key: &str, value: &str) -> Result<(), Error> {
    use rusqlite::{Connection, OpenFlags, params};
    let store = Connection::open_with_flags(store, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    store.busy_timeout(Duration::from_secs(2))?;
    let value: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
    store.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
        params![key, value],
    )?;
    Ok(())
}

/// One more entry at the end of a LevelDB's log, which is where it writes too:
/// opening it reads the log over the tables, and the latest entry for a key
/// stands. Nothing already there is touched.
pub fn chromium(store: &Path, origin: &str, key: &str, value: &str) -> Result<(), Error> {
    let log = newest_log(store)?;
    let written = std::fs::read(&log)?;
    // The latest is the one numbered highest, over all that was ever written. A
    // store numbers entries from 1, one each, so today in milliseconds is past
    // any it has reached. A second such entry is numbered by a later day.
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_millis() as u64;
    let number = now.max(last_number(&written)? + 1);
    let latin = |text: &str| {
        let mut bytes = vec![1];
        bytes.extend(text.bytes());
        bytes
    };
    if !key.is_ascii() || !value.is_ascii() {
        return Err("only plain words are written there".into());
    }
    let key = [b"_", origin.as_bytes(), b"\0", &latin(key)].concat();
    let mut batch = number.to_le_bytes().to_vec();
    batch.extend(1u32.to_le_bytes());
    batch.push(PUT);
    for part in [key, latin(value)] {
        varint(&mut batch, part.len());
        batch.extend(part);
    }
    let mut file = std::fs::OpenOptions::new().append(true).open(&log)?;
    file.write_all(&framed(&batch, written.len()))?;
    file.sync_all()?;
    Ok(())
}

const PUT: u8 = 1;
/// A log is blocks of this many bytes, and no record's head crosses one.
const BLOCK: usize = 32 * 1024;
/// A checksum of 4 bytes, a length of 2 and a kind.
const HEAD: usize = 7;
const FULL: u8 = 1;
const FIRST: u8 = 2;
const MIDDLE: u8 = 3;
const LAST: u8 = 4;

/// The log in use. Each is named by a number, and a newer one by a higher.
fn newest_log(store: &Path) -> Result<PathBuf, Error> {
    let logs = std::fs::read_dir(store)?.flatten().map(|f| f.path());
    let numbered = logs.filter_map(|path| {
        let number: u64 = path.file_stem()?.to_str()?.parse().ok()?;
        (path.extension()? == "log").then_some((number, path))
    });
    let newest = numbered.max_by_key(|(number, _)| *number);
    Ok(newest.ok_or("it has no log")?.1)
}

/// The highest number in a log, or 0 for an empty one. An error where the log
/// ends part way through a record, since what follows one is not read.
fn last_number(log: &[u8]) -> Result<u64, Error> {
    let torn = "its log ends part way through an entry";
    let (mut at, mut last) = (0, 0);
    // How the entry begun starts: its number and how many it holds, which the
    // end of a block may cut in two.
    let mut start: Option<Vec<u8>> = None;
    while at < log.len() {
        let left = BLOCK - at % BLOCK;
        if left < HEAD {
            at += left;
            continue;
        }
        let head = log.get(at..at + HEAD).ok_or(torn)?;
        let (long, kind) = (u16::from_le_bytes([head[4], head[5]]) as usize, head[6]);
        let part = log.get(at + HEAD..at + HEAD + long).ok_or(torn)?;
        let mut entry = match (kind, start.take()) {
            (FULL | FIRST, None) => Vec::new(),
            (MIDDLE | LAST, Some(begun)) => begun,
            _ => return Err("its log holds something else".into()),
        };
        entry.extend(part.iter().take(12 - entry.len()));
        if matches!(kind, FIRST | MIDDLE) {
            start = Some(entry);
        } else {
            let (number, count) = entry.split_at_checked(8).ok_or("an entry with no number")?;
            let count = u32::from_le_bytes(count.try_into()?) as u64;
            last = last.max(u64::from_le_bytes(number.try_into()?) + count.max(1) - 1);
        }
        at += HEAD + long;
    }
    if start.is_some() { Err(torn.into()) } else { Ok(last) }
}

/// `batch` as a log's records, after the `at` bytes there already.
fn framed(batch: &[u8], mut at: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = batch;
    let mut begun = false;
    loop {
        let left = BLOCK - at % BLOCK;
        if left < HEAD {
            out.extend(std::iter::repeat_n(0, left));
            at += left;
            continue;
        }
        let (now, later) = rest.split_at(rest.len().min(left - HEAD));
        let kind = match (begun, later.is_empty()) {
            (false, true) => FULL,
            (false, false) => FIRST,
            (true, false) => MIDDLE,
            (true, true) => LAST,
        };
        out.extend(checksum(kind, now).to_le_bytes());
        out.extend((now.len() as u16).to_le_bytes());
        out.push(kind);
        out.extend(now);
        at += HEAD + now.len();
        (rest, begun) = (later, true);
        if rest.is_empty() {
            return out;
        }
    }
}

/// CRC-32C over a record's kind and bytes, turned and moved as LevelDB keeps it.
fn checksum(kind: u8, bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in std::iter::once(&kind).chain(bytes) {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0x82f6_3b78 & (crc & 1).wrapping_neg());
        }
    }
    (!crc).rotate_right(15).wrapping_add(0xa282_ead8)
}

fn varint(out: &mut Vec<u8>, mut n: usize) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::{chromium as read_chromium, webkit as read_webkit};

    const KEY: &str = "ade.updateChannel";

    /// A copy of a real store, the test's own.
    fn copy(name: &str) -> PathBuf {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name);
        let to = std::env::temp_dir().join(format!("{}-{name}", ui_base::new_id()));
        if from.is_dir() {
            std::fs::create_dir(&to).unwrap();
            for file in std::fs::read_dir(from).unwrap().flatten() {
                std::fs::copy(file.path(), to.join(file.file_name())).unwrap();
            }
        } else {
            std::fs::copy(from, &to).unwrap();
        }
        to
    }

    #[test]
    fn webkits_store_takes_the_word_and_keeps_the_rest() {
        let store = copy("webkit.localstorage");
        let mut before = read_webkit(&store).unwrap();
        for word in ["\"beta\"", "\"stable\""] {
            webkit(&store, KEY, word).unwrap();
            before.insert(KEY.into(), word.into());
            assert_eq!(read_webkit(&store).unwrap(), before);
        }
        std::fs::remove_file(store).unwrap();
    }

    #[test]
    fn chromiums_store_takes_the_word_and_keeps_the_rest() {
        let store = copy("chromium-leveldb");
        let mut before = read_chromium(&store, WINDOWS_ORIGIN).unwrap();
        for word in ["\"beta\"", "\"stable\""] {
            chromium(&store, WINDOWS_ORIGIN, KEY, word).unwrap();
            before.insert(KEY.into(), word.into());
            assert_eq!(read_chromium(&store, WINDOWS_ORIGIN).unwrap(), before);
        }
        std::fs::remove_dir_all(store).unwrap();
    }

    #[test]
    fn a_torn_log_is_left_alone() {
        let store = copy("chromium-leveldb");
        let log = newest_log(&store).unwrap();
        chromium(&store, WINDOWS_ORIGIN, KEY, "\"beta\"").unwrap();
        let mut torn = std::fs::read(&log).unwrap();
        torn.pop();
        std::fs::write(&log, &torn).unwrap();
        assert!(chromium(&store, WINDOWS_ORIGIN, KEY, "\"stable\"").is_err());
        assert_eq!(std::fs::read(&log).unwrap(), torn);
        std::fs::remove_dir_all(store).unwrap();
    }

    #[test]
    fn an_entry_goes_round_the_end_of_a_block() {
        let batch: Vec<u8> = [&7u64.to_le_bytes()[..], &1u32.to_le_bytes(), &[9; 40]].concat();
        for short in 1..70 {
            let at = BLOCK - short;
            let out = framed(&batch, at);
            let mut log = framed(&vec![0; at - HEAD], 0);
            assert_eq!(log.len(), at);
            log.extend(&out);
            assert_eq!(last_number(&log).unwrap(), 7, "{short} bytes from the end");
            let whole: usize = out.len() - batch.len();
            assert!(whole == HEAD || whole == 2 * HEAD || whole == short + HEAD, "{short}");
        }
    }
}
