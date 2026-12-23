//! The island's own preferences, the Linux stand-in for the Mac's `defaults`
//! domain: `island.json` under the XDG config dir. Dray writes `key`; the
//! island writes `placement`, `transcript`, the session last used and a new task's picks.
//! Each write rewrites one field, keeping the rest as read, so neither side
//! undoes the other.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Placement {
    #[default]
    Top,
    Bottom,
}

/// The modifier tapped alone to open the panel. The Mac's names, since Dray's
/// Settings hands the same value to both: Option is Alt here, Command is Super.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Key {
    #[default]
    Control,
    Option,
    Command,
}

impl Key {
    /// The key's name as a Linux or Windows keyboard prints it.
    pub fn label(self) -> &'static str {
        match self {
            Key::Control => "Ctrl",
            Key::Option => "Alt",
            Key::Command if cfg!(windows) => "Win",
            Key::Command => "Super",
        }
    }
}

/// Unknown or unreadable fields fall back one at a time, so a value written by
/// a newer Dray costs that field and never the file.
pub struct Prefs {
    pub key: Key,
    pub placement: Placement,
    pub mode: Mode,
    /// The transcript over the draft, shown unless turned off.
    pub transcript: bool,
}

/// The panel's layout, the reader's pick and never switched for them, as on
/// the Mac: expanded, the orb alone in the middle with the box beneath it, or
/// compact, one row with the orb beside the box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Expanded,
    Compact,
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|h| h.join(".config")))?;
    Some(base.join("dray/island.json"))
}

fn raw() -> serde_json::Map<String, serde_json::Value> {
    path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Read fresh each time, so Dray's Settings lands without a restart.
pub fn read() -> Prefs {
    let raw = raw();
    fn field<T: serde::de::DeserializeOwned + Default>(raw: &serde_json::Map<String, serde_json::Value>, name: &str) -> T {
        raw.get(name).cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }
    Prefs { key: field(&raw, "key"), placement: field(&raw, "placement"), mode: field(&raw, "mode"), transcript: raw.get("transcript").is_none_or(|v| v != "hidden") }
}

/// One of the island's own fields, as last written; `None` where absent or
/// unreadable.
pub fn get<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    raw().get(name).cloned().and_then(|v| serde_json::from_value(v).ok())
}

/// Writes one field alone, through a temp file and a rename. Dray rewrites
/// the same file, so both take `island.json.lock` from the read to the
/// rename (`island.rs` in the app), or one could save over the other's field.
pub fn set(name: &str, value: impl serde::Serialize) {
    let Some(path) = path() else { return };
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().expect("a file under a dir"))?;
        let lock = std::fs::File::create(path.with_extension("json.lock"))?;
        lock.lock()?;
        let mut raw = raw();
        raw.insert(name.into(), serde_json::to_value(value)?);
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec_pretty(&raw)?)?;
        std::fs::rename(tmp, &path)
    };
    if let Err(err) = write() {
        eprintln!("island: could not save {name}: {err}");
    }
}

/// Labs, off until turned on in Dray's Settings, which writes `on` or `off`
/// under the Mac's names: `hold`, `voice`, `bubbles`.
pub fn lab(name: &str) -> bool {
    get::<String>(name).as_deref() == Some("on")
}

/// The Phonon voice Settings picked, as its download names the file.
pub fn phonon_voice() -> String {
    get::<String>("phononVoice").filter(|v| !v.is_empty()).unwrap_or_else(|| "zoey".into())
}

pub fn set_placement(placement: Placement) {
    set("placement", placement);
}
