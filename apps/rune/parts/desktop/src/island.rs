//! Dray Island's commands. On a Mac the core has them. Elsewhere the island is
//! this app's child, as `island.rs` in the Tauri app runs it: it holds the read
//! end of a pipe on its stdin and quits when that closes, however the app goes.

use serde_json::{Value, json};
use ui_base::{App, error_text};

use crate::State;

/// What `island_running` and its neighbours come to, off the UI thread.
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(not(target_os = "macos"))]
pub use own::*;

/// Every launch hands the island its key, which is what starts it at all
/// (`applyIsland`).
///
/// The island's own settings are the shipped app's too, whatever `DRAY_HOME`
/// says. So a debug build leaves them alone, a key picked there stays until one
/// is picked here, and with the switch off nothing is stopped: this launch has
/// started no island, so one that is up is the other app's.
pub fn launch(app: &App) {
    let on = app.prefs.bool("ade.islandEnabled").unwrap_or(true);
    if cfg!(debug_assertions) || !on {
        return;
    }
    let picked = app.prefs.str("ade.islandKey").map(str::to_string);
    std::thread::spawn(move || {
        if let Err(e) = configure(launch_key(picked, saved_key)) {
            log::warn!("could not start Dray Island: {e}");
        }
    });
}

/// Settings' picks, and the key a launch would hand over with none picked here,
/// which Settings shows and sends back with its switch.
pub fn prefs_and_key() -> std::collections::HashMap<String, String> {
    let mut all = prefs();
    all.insert("island.key".into(), launch_key(None, saved_key));
    all
}

fn launch_key(picked: Option<String>, saved: impl FnOnce() -> Option<String>) -> String {
    let known = |key: &String| matches!(key.as_str(), "control" | "option" | "command");
    picked.or_else(saved).filter(known).unwrap_or_else(|| "control".into())
}

/// Tells the island which bots the space that is up hides, by id: it hears
/// every chat for itself, and draws no bubble of these nor reads one aloud.
pub fn hush(app: &mut App) {
    // No list yet, and what the last launch wrote still holds.
    if app.store.bots.is_empty() {
        return;
    }
    let quiet = app.store.bots.iter().filter(|b| !app.shows_bot(b));
    let quiet = quiet.map(|b| b.id.as_str()).collect::<Vec<_>>().join(" ");
    if app.part_mut::<State>().hushed.as_ref() == Some(&quiet) {
        return;
    }
    // As at launch, the shipped app's island is none of a debug build's.
    if cfg!(debug_assertions) && (cfg!(target_os = "macos") || !running()) {
        return;
    }
    app.part_mut::<State>().hushed = Some(quiet.clone());
    let args = json!({ "name": "island.quietBots", "value": quiet });
    app.call("set_island_pref", args, |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("could not hush Dray Island: {}", error_text(&e));
        }
    });
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Value;
    use crate::rt;
    use ui_base::dray_core::apps;

    pub fn configure(key: String) -> Result<(), String> {
        rt().block_on(apps::configure_island(key))
    }

    /// The key the island has now, whichever app picked it.
    pub fn saved_key() -> Option<String> {
        let out = std::process::Command::new("defaults")
            .args(["read", "com.yogesh.dray.island", "island.key"])
            .output()
            .ok()
            .filter(|out| out.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    pub fn running() -> bool {
        rt().block_on(apps::island_running())
    }

    pub fn prefs() -> std::collections::HashMap<String, String> {
        rt().block_on(apps::island_prefs())
    }

    pub fn set_pref(name: String, value: String) -> Result<(), String> {
        rt().block_on(apps::set_island_pref(name, value))
    }

    pub fn done(session_id: String, note: Option<String>, rows: Option<Value>) -> Result<(), String> {
        rt().block_on(apps::island_done(session_id, note, rows))
    }

    pub fn delete_voice() -> Result<(), String> {
        rt().block_on(apps::delete_island_voice_model())
    }
}

#[cfg(not(target_os = "macos"))]
mod own {
    use std::collections::HashMap;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Mutex, MutexGuard};

    use super::Value;
    #[cfg(target_os = "linux")]
    use crate::appimage;
    use crate::rt;
    use serde_json::{Map, json};
    use ui_base::dray_core::{apps, store};

    /// The running island. Holding the `Child` holds its stdin open.
    static ISLAND: Mutex<Option<Child>> = Mutex::new(None);

    fn island() -> MutexGuard<'static, Option<Child>> {
        ISLAND.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes the key and starts the island, or stops it for `off`. A build with
    /// no island beside it only writes the key.
    pub fn configure(key: String) -> Result<(), String> {
        if !matches!(key.as_str(), "control" | "option" | "command" | "off") {
            return Err(format!("unknown island key {key}"));
        }
        if key != "off" {
            write_field("key", &key).map_err(|e| format!("could not save the island key: {e}"))?;
        }
        let home = rt().block_on(store::get_home_app_dir()).map_err(|e| e.to_string())?;
        let mut island = island();
        if key == "off" {
            if let Some(mut child) = island.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Ok(());
        }
        if let Some(child) = island.as_mut()
            && matches!(child.try_wait(), Ok(None))
        {
            return Ok(());
        }
        let Some(exe) = binary() else { return Ok(()) };
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("island.log"))
            .map_err(|e| format!("could not open the island's log: {e}"))?;
        let mut command = Command::new(exe);
        command
            .arg("--child")
            // The island finds its server through the home.
            .env("DRAY_HOME", &home)
            .stdin(Stdio::piped())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log);
        // Off the AppImage's mount and its library paths, which go when the app does.
        #[cfg(target_os = "linux")]
        {
            if let Some(dir) = appimage::safe_cwd() {
                command.current_dir(dir);
            }
            for (key, value) in appimage::env_undo() {
                match value {
                    Some(value) => command.env(key, value),
                    None => command.env_remove(key),
                };
            }
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            ui_base::dray_core::platform::CREATE_NO_WINDOW,
        );
        *island = Some(
            command
                .spawn()
                .map_err(|e| format!("could not start Dray Island: {e}"))?,
        );
        Ok(())
    }

    /// Whether the island this app started is still up, so a waiting card goes to
    /// it rather than to a banner. Reaps one that exited, so the next launch
    /// starts a fresh one.
    pub fn running() -> bool {
        let mut island = island();
        let up = matches!(island.as_mut().map(Child::try_wait), Some(Ok(None)));
        if !up {
            *island = None;
        }
        up
    }

    /// Beside the app's own binary, or in a debug build the island crate's target.
    fn binary() -> Option<PathBuf> {
        let name = format!("dray-island{}", std::env::consts::EXE_SUFFIX);
        let beside = std::env::current_exe().ok()?.parent()?.join(&name);
        if beside.exists() {
            return Some(beside);
        }
        if !cfg!(debug_assertions) {
            return None;
        }
        let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../island-linux/target");
        ["release", "debug"]
            .into_iter()
            .map(|profile| built.join(profile).join(&name))
            .find(|p| p.exists())
    }

    fn prefs_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|h| h.join(".config")))?;
        Some(base.join("dray/island.json"))
    }

    /// Rewrites one field, keeping the rest the island wrote. The island rewrites
    /// the same file, so both hold `island.json.lock` from the read to the rename.
    fn write_field(name: &str, value: &str) -> std::io::Result<()> {
        let path = prefs_path().ok_or_else(|| std::io::Error::other("no home directory"))?;
        std::fs::create_dir_all(path.parent().expect("a file under a dir"))?;
        let lock = std::fs::File::create(path.with_extension("json.lock"))?;
        lock.lock()?;
        let mut prefs = read_prefs(&path);
        if prefs.get(name).and_then(Value::as_str) == Some(value) {
            return Ok(());
        }
        prefs.insert(name.into(), value.into());
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec_pretty(&prefs)?)?;
        std::fs::rename(tmp, path)
    }

    /// The key the island has now, whichever app picked it.
    pub fn saved_key() -> Option<String> {
        read_prefs(&prefs_path()?).get("key")?.as_str().map(str::to_string)
    }

    fn read_prefs(path: &Path) -> Map<String, Value> {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Settings' island picks that apply here, in the Mac's names, which is what
    /// Settings reads: the Mac's `notch` is the top of the screen. An absent one
    /// is the island's default.
    pub fn prefs() -> HashMap<String, String> {
        prefs_path()
            .map(|path| settings_view(&read_prefs(&path)))
            .unwrap_or_default()
    }

    pub(super) fn settings_view(file: &Map<String, Value>) -> HashMap<String, String> {
        let field = |name: &str| file.get(name).and_then(Value::as_str).map(str::to_string);
        let mut out = HashMap::new();
        if let Some(p) = field("placement") {
            let at = if p == "bottom" { "bottom" } else { "notch" };
            out.insert("island.placement".into(), at.into());
        }
        let same = [("mode", "island.mode"), ("transcript", "island.transcript")];
        for (name, setting) in same.into_iter().chain(LABS) {
            if let Some(v) = field(name) {
                out.insert(setting.into(), v);
            }
        }
        out
    }

    /// Labs' picks, as `island.json` names them and as Settings does.
    const LABS: [(&str, &str); 5] = [
        ("hold", "island.hold"),
        ("voice", "island.voice"),
        ("bubbles", "island.bubbles"),
        ("phononVoice", "island.phononVoice"),
        // No pick, but one more the island takes without showing itself.
        ("quietBots", "island.quietBots"),
    ];

    /// Writes a Settings pick the island reads, and has a running one show it.
    pub fn set_pref(name: String, value: String) -> Result<(), String> {
        if !valid(&name, &value) {
            return Err(format!("not an island setting: {name} = {value}"));
        }
        let Some((field, value)) = file_field(&name, &value) else {
            return Err(format!("not an island setting here: {name} = {value}"));
        };
        write_field(field, value).map_err(|e| format!("could not save the island setting: {e}"))?;
        // Placement and layout are only judged on screen, so those show the panel.
        let labs = LABS.iter().any(|(f, _)| *f == field);
        send(if labs { "labs" } else { "prefs" });
        Ok(())
    }

    pub(super) fn valid(name: &str, value: &str) -> bool {
        match name {
            "island.placement" => matches!(value, "notch" | "bottom"),
            "island.mode" => matches!(value, "compact" | "expanded"),
            "island.transcript" => matches!(value, "shown" | "hidden"),
            "island.tap" => matches!(value, "single" | "double"),
            "island.hold" | "island.voice" | "island.bubbles" => matches!(value, "on" | "off"),
            // A voice file's name, as the download writes them.
            "island.phononVoice" => !value.is_empty() && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
            // Bot ids, a space between.
            "island.quietBots" => value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b' '),
            // A Carbon key code and modifier mask, or none.
            "island.captureKey" => {
                let number = |s: &str| s.parse::<u32>().is_ok();
                value == "none" || value.split_once(' ').is_some_and(|(k, m)| number(k) && number(m))
            }
            _ => false,
        }
    }

    /// A Settings pick as the field `island.json` holds; `None` for the Mac's alone.
    pub(super) fn file_field<'a>(name: &str, value: &'a str) -> Option<(&'static str, &'a str)> {
        match (name, value) {
            ("island.placement", "notch") => Some(("placement", "top")),
            ("island.placement", "bottom") => Some(("placement", "bottom")),
            ("island.mode", "expanded" | "compact") => Some(("mode", value)),
            ("island.transcript", "shown" | "hidden") => Some(("transcript", value)),
            _ => LABS
                .iter()
                .find(|(_, setting)| *setting == name)
                .map(|(field, _)| (*field, value)),
        }
    }

    /// A finished session for the island's done pill, or with `note` a bot's
    /// waiting notice and `rows` its card's rows.
    pub fn done(session_id: String, note: Option<String>, rows: Option<Value>) -> Result<(), String> {
        if session_id.is_empty() || !session_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("not a session id".into());
        }
        if send(&done_line(&session_id, note, rows)) {
            Ok(())
        } else {
            Err("Dray Island isn't running".into())
        }
    }

    /// A notice has a verb of its own, since its text has spaces: an island that
    /// does not know the verb skips the line rather than reading it as an id.
    pub(super) fn done_line(session_id: &str, note: Option<String>, rows: Option<Value>) -> String {
        match note {
            None => format!("done {session_id}"),
            Some(note) => {
                let rows = rows.unwrap_or_else(|| json!([]));
                format!("waiting {}", json!({ "id": session_id, "note": note, "rows": rows }))
            }
        }
    }

    /// One line down the pipe the island holds as its stdin.
    fn send(line: &str) -> bool {
        let mut island = island();
        let Some(stdin) = island.as_mut().and_then(|child| child.stdin.as_mut()) else {
            return false;
        };
        writeln!(stdin, "{line}").and_then(|()| stdin.flush()).is_ok()
    }

    /// Deletes the voice and turns Voice replies off, which has the island let go of it.
    pub fn delete_voice() -> Result<(), String> {
        let model = rt().block_on(apps::island_voice_model());
        if serde_json::to_value(model).is_ok_and(|m| m["state"] == "downloading") {
            return Err("the voice is still downloading".into());
        }
        let dir = voice_dir().ok_or("no home directory")?;
        set_pref("island.voice".into(), "off".into())?;
        match std::fs::remove_dir_all(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("could not delete the voice: {e}")),
            _ => Ok(()),
        }
    }

    /// Where the core's download puts it: the island's own cache.
    fn voice_dir() -> Option<PathBuf> {
        #[cfg(windows)]
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        #[cfg(not(windows))]
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|h| h.join(".cache")));
        Some(base?.join("dray-island").join("phonon"))
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::own::{done_line, file_field, settings_view, valid};
    use serde_json::{Value, json};

    #[test]
    fn a_waiting_notice_is_one_json_line() {
        assert_eq!(done_line("abc", None, None), "done abc");
        let rows = json!([{ "id": "t1", "title": "Two\nlines" }]);
        let line = done_line("abc", Some("2 tasks waiting on you".into()), Some(rows.clone()));
        assert!(!line.contains('\n'));
        let (verb, rest) = line.split_once(' ').unwrap();
        assert_eq!(verb, "waiting");
        let back: Value = serde_json::from_str(rest).unwrap();
        assert_eq!(
            back,
            json!({ "id": "abc", "note": "2 tasks waiting on you", "rows": rows })
        );
    }

    #[test]
    fn settings_names_map_onto_the_islands_file_and_back() {
        assert_eq!(file_field("island.placement", "notch"), Some(("placement", "top")));
        assert_eq!(file_field("island.mode", "compact"), Some(("mode", "compact")));
        assert_eq!(file_field("island.voice", "on"), Some(("voice", "on")));
        assert_eq!(
            file_field("island.phononVoice", "elodie-rose"),
            Some(("phononVoice", "elodie-rose"))
        );
        // The Mac's alone: the Linux island has no such pick.
        assert_eq!(file_field("island.tap", "double"), None);
        assert_eq!(
            file_field("island.transcript", "hidden"),
            Some(("transcript", "hidden"))
        );
        assert_eq!(file_field("island.transcript", "sideways"), None);
        let file = json!({ "placement": "top", "mode": "compact", "key": "option", "bubbles": "on" });
        let view = settings_view(file.as_object().unwrap());
        assert_eq!(view.get("island.placement").map(String::as_str), Some("notch"));
        assert_eq!(view.get("island.mode").map(String::as_str), Some("compact"));
        assert_eq!(view.get("island.bubbles").map(String::as_str), Some("on"));
        assert_eq!(view.len(), 3);
    }

    #[test]
    fn takes_only_what_the_island_can_read() {
        assert!(valid("island.placement", "bottom"));
        assert!(valid("island.captureKey", "19 768"));
        assert!(valid("island.captureKey", "none"));
        assert!(!valid("island.captureKey", "19"));
        assert!(!valid("island.mode", "voice"));
        assert!(!valid("island.tap", "triple"));
        assert!(!valid("island.key", "control"));
        assert!(valid("island.voice", "on"));
        assert!(!valid("island.bubbles", "true"));
        assert!(valid("island.phononVoice", "elodie-rose"));
        assert!(!valid("island.phononVoice", "../zoey"));
        assert!(valid("island.quietBots", "") && valid("island.quietBots", "0197f3c2-51aa 0197f3c2-7c30"));
        assert!(!valid("island.quietBots", "a;b"));
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    #[test]
    fn a_key_picked_in_the_other_app_stays_until_one_is_picked_here() {
        let key = |picked: Option<&str>, saved: Option<&str>| {
            launch_key(picked.map(str::to_string), || saved.map(str::to_string))
        };
        assert_eq!(key(None, None), "control");
        assert_eq!(key(None, Some("option")), "option");
        assert_eq!(key(Some("command"), Some("option")), "command");
        assert_eq!(key(None, Some("fn")), "control", "no key the island knows");
    }
}
