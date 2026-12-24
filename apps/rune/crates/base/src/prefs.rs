use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// What the app remembers between launches, under the keys the React app keeps
/// in `localStorage` (`ade.theme`, `ade.sidebarWidth`, …). A file that will not
/// read or write costs the memory of a choice, never a launch.
#[derive(Clone, Default)]
pub struct Prefs {
    path: Option<PathBuf>,
    held: Map<String, Value>,
    fresh: bool,
}

impl Prefs {
    pub fn load(path: PathBuf) -> Prefs {
        let held: Map<String, Value> = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Prefs {
            path: Some(path),
            fresh: held.is_empty(),
            held,
        }
    }

    /// Nothing was saved when this run started, so Dray has never run here.
    /// Stays true for the run, whoever has written a choice since.
    pub fn fresh(&self) -> bool {
        self.fresh
    }

    /// Everything held, by key.
    pub fn all(&self) -> &Map<String, Value> {
        &self.held
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.held.get(key)
    }

    /// One preference as a type of its own. `None` where it is absent or was
    /// written by a build that shaped it otherwise, so a caller falls back.
    pub fn read<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        T::deserialize(self.held.get(key)?).ok()
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.held.get(key)?.as_str()
    }

    pub fn f32(&self, key: &str) -> Option<f32> {
        self.held.get(key)?.as_f64().map(|n| n as f32)
    }

    pub fn bool(&self, key: &str) -> Option<bool> {
        self.held.get(key)?.as_bool()
    }

    /// A list of words, empty until something keeps one.
    pub fn list(&self, key: &str) -> Vec<String> {
        let held = self.held.get(key).and_then(Value::as_array).into_iter().flatten();
        held.filter_map(|v| v.as_str().map(Into::into)).collect()
    }

    /// `Value::Null` forgets it.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        match value.into() {
            Value::Null => drop(self.held.remove(key)),
            value => drop(self.held.insert(key.into(), value)),
        }
        let Some(path) = &self.path else { return };
        let write = || {
            std::fs::create_dir_all(path.parent().unwrap_or(path))?;
            let next = path.with_extension("tmp");
            std::fs::write(&next, serde_json::to_vec_pretty(&self.held)?)?;
            std::fs::rename(&next, path)
        };
        if let Err(e) = write() {
            log::warn!("could not save {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn file(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("dray-prefs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        home.join(name)
    }

    #[test]
    fn reads_back_what_was_written_after_a_restart() {
        let path = file("ui.json");
        let mut prefs = Prefs::load(path.clone());
        prefs.set("read.ok", json!(["a", "b"]));
        prefs.set("gone", 1);
        prefs.set("gone", Value::Null);

        let prefs = Prefs::load(path);
        assert_eq!(prefs.read::<Vec<String>>("read.ok").unwrap(), ["a", "b"]);
        assert_eq!(prefs.get("gone"), None);
    }

    #[test]
    fn answers_nothing_for_an_absent_or_unusable_value() {
        let mut prefs = Prefs::default();
        assert_eq!(prefs.read::<Vec<String>>("absent"), None);
        prefs.set("bad", "not a list");
        assert_eq!(prefs.read::<Vec<String>>("bad"), None);
        assert_eq!(prefs.bool("bad"), None);
    }

    #[test]
    fn a_file_that_is_not_json_starts_empty() {
        let path = file("ui.json");
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Prefs::load(path).get("ade.theme"), None);
    }

    /// A refused write costs the choice its next launch, never this one.
    #[test]
    fn a_file_that_will_not_write_keeps_the_choice_for_this_run() {
        let blocker = file("not-a-folder");
        std::fs::write(&blocker, "").unwrap();
        let mut prefs = Prefs::load(blocker.join("ui.json"));
        prefs.set("ade.theme", "gruvbox");
        assert_eq!(prefs.str("ade.theme"), Some("gruvbox"));
    }
}
