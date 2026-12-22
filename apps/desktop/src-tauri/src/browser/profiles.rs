//! Which Chromium profile a session's browser uses (#1987).
//!
//! **One shared profile is the default**, so a login, a cookie or a visit made
//! in one task is there in every other and survives a settle. The reader can
//! keep one throwaway profile per task instead (`per_task`), make named
//! profiles, and put any session's tabs on any of them (`sessions`), whatever
//! the setting. A space can name the profile its sessions open in when they
//! picked none (`spaces`), over the setting.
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
    /// Space → a profile id or `OWN`: where a session filed in that space
    /// opens when it picked nothing, over `per_task`.
    #[serde(default)]
    pub spaces: BTreeMap<String, String>,
    /// Session → the space its project is filed in. Only the app knows, since
    /// a project's space can come from a sibling checkout on another machine
    /// (`inheritSpaces`), so it says so on every change and nothing is written.
    #[serde(skip)]
    pub session_spaces: BTreeMap<String, String>,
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
    /// browser root: its own pick, else its space's, else the setting's. A
    /// pick of a deleted profile reads as no pick.
    pub fn dir_of(&self, session: &str) -> String {
        let valid = |id: &&String| id.as_str() == OWN || self.profiles.iter().any(|p| &p.id == *id);
        let space = self.session_spaces.get(session).and_then(|s| self.spaces.get(s));
        match self.sessions.get(session).filter(valid).or(space.filter(valid)).map(String::as_str) {
            Some(OWN) => session.to_string(),
            Some(id) => profile_dir(id),
            None if self.per_task => session.to_string(),
            None => profile_dir(SHARED),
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

/// A new profile's id, minted before it is listed so a copy can be laid down
/// in its directory first.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// A name as it would be stored, refused where empty or already taken.
pub fn free_name(name: &str) -> Result<String, String> {
    let name = clean_name(name)?;
    if read().named(&name, None) {
        return Err(format!("There is already a profile named {name}"));
    }
    Ok(name)
}

/// Lists a profile under `id`, from [`new_id`].
pub fn create(id: &str, name: &str) -> Result<(Profile, Change), String> {
    let name = clean_name(name)?;
    let (profile, before, after) = update(|p| {
        if p.named(&name, None) {
            return Err(format!("There is already a profile named {name}"));
        }
        let profile = Profile { id: id.to_string(), name: name.clone() };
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
        p.spaces.retain(|_, pick| pick != id);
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

/// Sets the profile sessions in `space` open in when they picked none: a
/// profile's id, `OWN`, or `None` to follow the setting.
pub fn set_space(space: &str, profile: Option<&str>) -> Result<Change, String> {
    let ((), before, after) = update(|p| {
        match profile {
            Some(id) if id != OWN && !p.profiles.iter().any(|x| x.id == id) => return Err("No such profile".into()),
            Some(id) => p.spaces.insert(space.to_string(), id.to_string()),
            None => p.spaces.remove(space),
        };
        Ok(())
    })?;
    Ok((before, after))
}

/// Carries a space's profile over to its new name, or drops it with the space
/// (`to` of `None`). Nothing written where the space had none.
pub fn rename_space(from: &str, to: Option<&str>) -> Result<Change, String> {
    let now = read();
    if !now.spaces.contains_key(from) {
        return Ok((now.clone(), now));
    }
    let ((), before, after) = update(|p| {
        if let (Some(profile), Some(to)) = (p.spaces.remove(from), to) {
            p.spaces.insert(to.to_string(), profile);
        }
        Ok(())
    })?;
    Ok((before, after))
}

/// Takes the app's word for which space each session is filed in. In memory
/// alone: it is the app's to say again on every launch.
pub fn set_session_spaces(spaces: BTreeMap<String, String>) -> Change {
    let mut guard = STATE.lock().unwrap();
    let state = guard.get_or_insert_with(load);
    let before = state.clone();
    state.session_spaces = spaces;
    (before, state.clone())
}

/// Drops a settled or deleted session's pick, answering the state after it
/// for the app to be told. Nothing written where it had none.
pub fn forget(session: &str) -> Option<Profiles> {
    if !read().sessions.contains_key(session) {
        return None;
    }
    update(|p| {
        p.sessions.remove(session);
        Ok(())
    })
    .ok()
    .map(|((), _, after)| after)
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
    fn a_space_default_sits_between_a_pick_and_the_setting() {
        let mut p = Profiles { per_task: true, ..state() };
        p.profiles.push(Profile { id: "work".into(), name: "Work".into() });
        p.spaces.insert("Client".into(), "work".into());
        p.session_spaces.insert(A.into(), "Client".into());
        p.session_spaces.insert(B.into(), "Client".into());
        p.sessions.insert(B.into(), SHARED.into());
        assert_eq!(p.dir_of(A), "profile-work");
        assert_eq!(p.dir_of(B), "profile-default");
        p.spaces.insert("Client".into(), OWN.into());
        assert_eq!(p.dir_of(A), A);
    }

    #[test]
    fn a_space_default_of_a_deleted_profile_falls_back_to_the_setting() {
        let mut p = state();
        p.spaces.insert("Client".into(), "gone".into());
        p.session_spaces.insert(A.into(), "Client".into());
        assert_eq!(p.dir_of(A), "profile-default");
    }

    #[test]
    fn session_spaces_are_never_written() {
        let mut p = state();
        p.session_spaces.insert(A.into(), "Client".into());
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains(A));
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
