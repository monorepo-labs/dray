//! Which Chromium profile a session's browser uses (#1987).
//!
//! **One shared profile is the default**, so a login, a cookie or a visit made
//! in one task is there in every other and survives a settle. The reader can
//! keep one throwaway profile per task instead (`per_task`), make named
//! profiles, and put any session's tabs on any of them (`sessions`), whatever
//! the setting.
//!
//! A profile is a directory directly under the browser root, since CEF refuses
//! a deeper `cache_path`. A session's own is named by its id, as it always was,
//! which is what settle and the launch sweep remove; a named one is
//! `profile-<id>`, which neither ever touches, since both judge uuid-named
//! directories alone. Read by the app's CEF only: headless Chromium keeps a
//! profile per session, its user-data-dir laid out unlike CEF's profile.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// The built-in shared profile's id. It can be renamed and never deleted, so
/// there is always somewhere for a session to fall back to.
pub const SHARED: &str = "default";
/// A session's pick of a profile of its own, removed with it on settle.
pub const OWN: &str = "task";

const FILE: &str = "profiles.json";
const DIR_PREFIX: &str = "profile-";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profiles {
    /// One profile per task for every session that picked nothing.
    #[serde(default)]
    pub per_task: bool,
    /// The shared profile first, always.
    #[serde(default)]
    pub profiles: Vec<Profile>,
    /// Session → a profile id or `OWN`, where the reader picked one.
    #[serde(default)]
    pub sessions: BTreeMap<String, String>,
}

impl Profiles {
    /// Puts the shared profile back at the head of the list, so a file written
    /// by hand or by nothing yet still resolves.
    fn normalized(mut self) -> Self {
        let shared = match self.profiles.iter().position(|p| p.id == SHARED) {
            Some(i) => self.profiles.remove(i),
            None => Profile { id: SHARED.into(), name: "Default".into() },
        };
        self.profiles.insert(0, shared);
        self
    }

    /// The profile directory `session`'s tabs open in, as a name under the
    /// browser root. A pick of a deleted profile reads as no pick.
    pub fn dir_of(&self, session: &str) -> String {
        match self.sessions.get(session).map(String::as_str) {
            Some(OWN) => session.to_string(),
            Some(id) if self.profiles.iter().any(|p| p.id == id) => profile_dir(id),
            _ if self.per_task => session.to_string(),
            _ => profile_dir(SHARED),
        }
    }

    fn named(&self, name: &str, except: Option<&str>) -> bool {
        self.profiles.iter().any(|p| Some(p.id.as_str()) != except && p.name.eq_ignore_ascii_case(name))
    }
}

/// A named profile's directory under the browser root.
pub fn profile_dir(id: &str) -> String {
    format!("{DIR_PREFIX}{id}")
}

static STATE: Mutex<Option<Profiles>> = Mutex::new(None);

fn path() -> PathBuf {
    crate::headless::browser_dir().join(FILE)
}

fn load() -> Profiles {
    std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice::<Profiles>(&b).ok())
        .unwrap_or_default()
        .normalized()
}

/// The profiles as they stand. Cached after the first read: the app is the
/// only writer.
pub fn read() -> Profiles {
    STATE.lock().unwrap().get_or_insert_with(load).clone()
}

/// The profile directory `session`'s tabs open in.
pub fn dir_of(session: &str) -> String {
    STATE.lock().unwrap().get_or_insert_with(load).dir_of(session)
}

/// Changes the profiles and writes them, temp file then rename. Answers the
/// state before and after, so a caller can see whose profile moved.
fn update<R>(f: impl FnOnce(&mut Profiles) -> Result<R, String>) -> Result<(R, Profiles, Profiles), String> {
    let mut guard = STATE.lock().unwrap();
    let before = guard.get_or_insert_with(load).clone();
    let mut next = before.clone();
    let out = f(&mut next)?;
    let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
    let file = path();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &file)).map_err(|e| e.to_string())?;
    *guard = Some(next.clone());
    Ok((out, before, next))
}

fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A profile needs a name".into());
    }
    Ok(name.chars().take(60).collect())
}

pub type Change = (Profiles, Profiles);

pub fn create(name: &str) -> Result<(Profile, Change), String> {
    let name = clean_name(name)?;
    let (profile, before, after) = update(|p| {
        if p.named(&name, None) {
            return Err(format!("There is already a profile named {name}"));
        }
        let profile = Profile { id: uuid::Uuid::new_v4().simple().to_string(), name: name.clone() };
        p.profiles.push(profile.clone());
        Ok(profile)
    })?;
    Ok((profile, (before, after)))
}

pub fn rename(id: &str, name: &str) -> Result<Change, String> {
    let name = clean_name(name)?;
    let ((), before, after) = update(|p| {
        if p.named(&name, Some(id)) {
            return Err(format!("There is already a profile named {name}"));
        }
        let profile = p.profiles.iter_mut().find(|x| x.id == id).ok_or("No such profile")?;
        profile.name = name.clone();
        Ok(())
    })?;
    Ok((before, after))
}

/// Takes a named profile off the list, and every session's pick of it with
/// it, so those sessions fall back to the setting. The caller removes the
/// directory once its tabs have closed.
pub fn delete(id: &str) -> Result<Change, String> {
    if id == SHARED {
        return Err("The default profile cannot be deleted".into());
    }
    let ((), before, after) = update(|p| {
        let before = p.profiles.len();
        p.profiles.retain(|x| x.id != id);
        if p.profiles.len() == before {
            return Err("No such profile".into());
        }
        p.sessions.retain(|_, pick| pick != id);
        Ok(())
    })?;
    Ok((before, after))
}

pub fn set_per_task(on: bool) -> Result<Change, String> {
    let ((), before, after) = update(|p| {
        p.per_task = on;
        Ok(())
    })?;
    Ok((before, after))
}

/// Puts `session`'s tabs on profile `pick`: a profile's id, or `OWN`.
pub fn pick(session: &str, pick: &str) -> Result<Change, String> {
    if session.is_empty() || !session.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(format!("{session:?} is not a session id"));
    }
    let ((), before, after) = update(|p| {
        if pick != OWN && !p.profiles.iter().any(|x| x.id == pick) {
            return Err("No such profile".into());
        }
        p.sessions.insert(session.to_string(), pick.to_string());
        Ok(())
    })?;
    Ok((before, after))
}

/// Drops a settled or deleted session's pick. Nothing written where it had none.
pub fn forget(session: &str) {
    if read().sessions.contains_key(session) {
        let _ = update(|p| {
            p.sessions.remove(session);
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0b7c3f2e-1111-4222-8333-944455556666";
    const B: &str = "1b7c3f2e-1111-4222-8333-944455556666";

    fn state() -> Profiles {
        Profiles::default().normalized()
    }

    #[test]
    fn every_session_shares_one_profile_by_default() {
        let p = state();
        assert_eq!(p.dir_of(A), "profile-default");
        assert_eq!(p.dir_of(B), "profile-default");
    }

    #[test]
    fn per_task_gives_each_session_its_own_directory() {
        let p = Profiles { per_task: true, ..state() };
        assert_eq!(p.dir_of(A), A);
    }

    #[test]
    fn a_pick_wins_over_the_setting_either_way() {
        let mut p = state();
        p.profiles.push(Profile { id: "work".into(), name: "Work".into() });
        p.sessions.insert(A.into(), "work".into());
        p.sessions.insert(B.into(), OWN.into());
        assert_eq!(p.dir_of(A), "profile-work");
        assert_eq!(p.dir_of(B), B);
        p.per_task = true;
        assert_eq!(p.dir_of(A), "profile-work");
    }

    #[test]
    fn a_pick_of_a_deleted_profile_falls_back() {
        let mut p = state();
        p.sessions.insert(A.into(), "gone".into());
        assert_eq!(p.dir_of(A), "profile-default");
    }

    #[test]
    fn the_shared_profile_is_always_first() {
        let p = Profiles {
            profiles: vec![Profile { id: "work".into(), name: "Work".into() }],
            ..Default::default()
        }
        .normalized();
        assert_eq!(p.profiles[0].id, SHARED);
        assert_eq!(p.profiles.len(), 2);
    }

    #[test]
    fn named_directories_never_look_like_a_session() {
        // Settle and the launch sweep remove uuid-named directories alone.
        let id = uuid::Uuid::new_v4().simple().to_string();
        assert!(uuid::Uuid::parse_str(&profile_dir(&id)).is_err());
        assert!(uuid::Uuid::parse_str(&profile_dir(SHARED)).is_err());
    }

    #[test]
    fn names_are_unique_ignoring_case() {
        let mut p = state();
        p.profiles.push(Profile { id: "work".into(), name: "Work".into() });
        assert!(p.named("work", None));
        assert!(!p.named("work", Some("work")));
    }
}
