//! The commands Tauri answers in the React app (`browser_*`, `chromium_*`).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use rune::AppHandle;
use serde_json::{Value, json};
use ui_base::{App, Reply, Work};

use super::{Engine, Focus, browser_dir, extend, files, find, find_mut, history, profiles};
use crate::calls::web;

/// How long a copy waits for the cookies of the profile it is made of.
const FLUSH: Duration = Duration::from_secs(2);

/// Caches, rebuilt on demand and often most of a profile's size.
const NOT_COPIED: [&str; 8] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GrShaderCache",
    "ShaderCache",
    "dray-tabs.json",
];

pub(super) fn text(args: &Value, name: &str) -> String {
    args[name].as_str().unwrap_or_default().into()
}

pub(super) fn id(args: &Value, name: &str) -> Option<i32> {
    args[name].as_i64().and_then(|id| i32::try_from(id).ok())
}

/// Answers one of the browser's own commands. `None` for any other, and for all
/// of them in a build with no engine.
pub fn answer(cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
    if !cmd.starts_with("browser_") && !cmd.starts_with("chromium_") {
        return None;
    }
    find(app)?;
    if cmd == "browser_profile_create" {
        let handle = app.handle()?;
        let (name, from) = (text(args, "name"), args["from"].as_str().map(String::from));
        return Some(Box::new(move || create(&handle, &name, from.as_deref())));
    }
    if cmd == "chromium_remove" {
        let engine = find_mut(app)?;
        let gone = engine.pages.remove();
        engine.soon();
        return Some(Box::new(move || {
            if let Some(dir) = gone? {
                std::fs::remove_dir_all(dir).map_err(|e| format!("could not remove Chromium: {e}"))?;
            }
            Ok(Value::Null)
        }));
    }
    if cmd.starts_with("browser_extension") {
        return extend::answer(cmd, args, app);
    }
    let session = text(args, "sessionId");
    let reply = match cmd {
        "browser_profile_rename" => changed(app, profiles::rename(&text(args, "id"), &text(args, "name"))),
        "browser_profile_delete" => delete(app, &text(args, "id")),
        "browser_profile_per_task" => changed(app, profiles::set_per_task(args["on"] == true)),
        "browser_profile_space" => {
            let change = profiles::set_space(&text(args, "space"), args["profile"].as_str());
            changed(app, change)
        }
        "browser_profile_space_rename" => {
            let change = profiles::rename_space(&text(args, "from"), args["to"].as_str());
            changed(app, change)
        }
        // Not told back: the app already holds it.
        "browser_session_spaces" => {
            let spaces: BTreeMap<_, _> = serde_json::from_value(args["spaces"].clone()).unwrap_or_default();
            let change = profiles::set_session_spaces(spaces);
            move_over(app, &change);
            Ok(Value::Null)
        }
        "browser_profile_pick" if web(app).recorded(&session).is_some() => Err("Stop the recording first".into()),
        "browser_profile_pick" => changed(app, profiles::pick(&session, &text(args, "profile"))),
        _ => find_mut(app)?.command(cmd, &session, args)?,
    };
    Some(Box::new(move || reply))
}

/// Closes what a session holds, for its settle or delete, and forgets the
/// strip, history and pick kept for it.
pub fn close_session(app: &mut App, session: &str) {
    if let Some(engine) = find_mut(app) {
        engine.end(session);
    }
}

/// Tells of a change to the profiles, and moves the sessions it moved.
fn changed(app: &mut App, change: Result<profiles::Change, String>) -> Reply {
    let change = change?;
    find_mut(app).into_iter().for_each(|e| e.profiles_moved = true);
    move_over(app, &change);
    Ok(Value::Null)
}

fn move_over(app: &mut App, change: &profiles::Change) {
    let filmed = web(app).recorded_tabs();
    if let Some(engine) = find_mut(app) {
        engine.reprofile(change, &filmed);
        engine.soon();
    }
}

/// Its folder goes once its tabs have closed, since Chromium writes into a
/// profile as they do.
fn delete(app: &mut App, id: &str) -> Reply {
    changed(app, profiles::delete(id))?;
    let folder = profiles::profile_dir(id);
    history::forget(&folder);
    find_mut(app).into_iter().for_each(|e| e.purge(&folder));
    Ok(Value::Null)
}

/// Makes a profile, empty or holding a copy of `from`'s sign-ins, cookies and
/// history. The copy is laid down before the profile is listed, so no tab can
/// open it half copied, and taken off again where listing then fails.
fn create(handle: &AppHandle<App>, name: &str, from: Option<&str>) -> Reply {
    let id = profiles::new_id();
    let dir = browser_dir().join(profiles::profile_dir(&id));
    let undo = |e: String| {
        let _ = std::fs::remove_dir_all(&dir);
        e
    };
    if let Some(from) = from {
        profiles::free_name(name)?;
        if !profiles::read().profiles.iter().any(|p| p.id == from) {
            return Err("No such profile".into());
        }
        let folder = profiles::profile_dir(from);
        flush(handle, &folder);
        history::flush();
        let source = browser_dir().join(folder);
        if source.is_dir() {
            copy(&source, &dir).map_err(|e| undo(format!("Could not copy the profile: {e}")))?;
        }
    }
    let (profile, change) = profiles::create(&id, name).map_err(undo)?;
    handle.update_if(move |app, _| changed(app, Ok(change)).is_err());
    Ok(json!(profile))
}

/// Writes an open profile's cookies to disk, so a sign-in made a moment ago is
/// in the copy.
fn flush(handle: &AppHandle<App>, folder: &str) {
    let (send, done) = mpsc::channel();
    let folder = folder.to_string();
    handle.update_if(move |app, _| {
        if let Some(engine) = find_mut(app)
            && let Some(call) = engine.pages.flush(&folder)
        {
            let done = move |_| {
                let _ = send.send(());
            };
            engine.waiting.insert(call, Box::new(done));
            engine.soon();
        }
        false
    });
    let _ = done.recv_timeout(FLUSH);
}

/// Copies a profile, bar its caches and links: Chromium's `Singleton*` locks
/// are links, and belong to the profile they name.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if NOT_COPIED.iter().any(|n| name == *n) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy(&entry.path(), &to.join(&name))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

impl Engine {
    fn command(&mut self, cmd: &str, session: &str, args: &Value) -> Option<Reply> {
        let tab = self.tabs.reader(session, id(args, "tab"));
        let named = id(args, "id").filter(|id| self.tabs.reader(session, Some(*id)).is_some());
        let done = Ok(Value::Null);
        Some(match cmd {
            "browser_open" => {
                let tab = tab.filter(|_| args["newTab"] != true);
                let opened = self.load(session, &text(args, "url"), tab);
                opened
                    .map(|id| {
                        self.tabs.change(id, |t| t.readers = true);
                        self.focus = Some(Focus::Page(id));
                        Value::Null
                    })
                    .map_err(Value::from)
            }
            "browser_tabs" => Ok(json!(self.tabs.info(session))),
            "browser_history" => Ok(json!(history::list(&profiles::dir_of(session)))),
            "browser_activate" => {
                if let Some(id) = named {
                    self.tabs.activate(id);
                    self.focus = Some(Focus::Page(id));
                    self.soon();
                }
                done
            }
            "browser_close" => {
                named.into_iter().for_each(|id| self.ask_to_close(id));
                done
            }
            "browser_move" => {
                if let Some(id) = named {
                    let to = args["to"].as_u64().unwrap_or_default() as usize;
                    self.tabs.move_to(session, id, to);
                    self.soon();
                }
                Ok(json!(self.tabs.info(session)))
            }
            "browser_nav" => {
                tab.into_iter().for_each(|id| self.go(id, &text(args, "action")));
                done
            }
            "browser_devtools" => {
                let page = tab.and_then(|id| self.page_of(id));
                page.into_iter().for_each(|page| self.pages.dev_tools(page));
                done
            }
            "browser_profiles" => Ok(json!(profiles::read())),
            "chromium_status" => Ok(json!(self.status())),
            "chromium_download" => {
                self.pages.download();
                self.soon();
                done
            }
            _ => return None,
        })
    }

    /// Closes a session's tabs, and its own profile once they have.
    pub(super) fn end(&mut self, session: &str) {
        self.drop_session(session);
        if uuid::Uuid::parse_str(session).is_ok() && browser_dir().join(session).exists() {
            self.purge(session);
        }
    }

    /// Closes a session's tabs and forgets what is kept for it, bar its folder.
    pub(super) fn drop_session(&mut self, session: &str) {
        let mine = self.tabs.all.iter().filter(|t| t.session == session);
        for id in mine.map(|t| t.id).collect::<Vec<_>>() {
            self.close(id);
        }
        history::forget(session);
        self.forget_pick(session);
        self.soon();
    }

    fn forget_pick(&self, session: &str) {
        let (handle, session) = (self.handle.clone(), session.to_string());
        files::aside(move || {
            if profiles::forget(&session).is_none() {
                return;
            }
            // Told, or an unsettled task's picker still shows the pick it lost.
            handle.update_if(|app, _| {
                if let Some(engine) = find_mut(app) {
                    engine.profiles_moved = true;
                    engine.soon();
                }
                false
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_leaves_out_caches_links_and_the_strip() {
        let root = std::env::temp_dir().join(format!("part-browser-copy-{}", std::process::id()));
        let (from, to) = (root.join("from"), root.join("to"));
        std::fs::create_dir_all(from.join("Network")).unwrap();
        std::fs::create_dir_all(from.join("Code Cache/js")).unwrap();
        for file in [
            "Network/Cookies",
            "Code Cache/js/x",
            "dray-tabs.json",
            "dray-history.json",
        ] {
            std::fs::write(from.join(file), file).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("host-1", from.join("SingletonLock")).unwrap();
        copy(&from, &to).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&to)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["Network", "dray-history.json"]);
        assert_eq!(std::fs::read(to.join("Network/Cookies")).unwrap(), b"Network/Cookies");
        std::fs::remove_dir_all(root).unwrap();
    }
}
