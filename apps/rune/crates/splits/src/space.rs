//! Which space is up and whether a task is in it (`lib/space.ts`). The store's
//! own `space` once `store-index` lands, which keeps the same rules.

use std::collections::HashMap;

use ui_base::App;
use ui_base::dray_core::projects::Project;
use ui_base::store::place::{attach_remote, is_scratch};

pub struct Space {
    pub name: Option<String>,
    /// Each project's key and path, and the space it is filed in.
    projects: Vec<(String, String, Option<String>)>,
}

fn key(project: &Project) -> &str {
    project.remote.as_deref().unwrap_or(&project.path)
}

fn filed(project: &Project) -> Option<&str> {
    project.space.as_deref().filter(|s| !s.is_empty())
}

fn strings<'a>(app: &'a App, key: &str) -> Vec<&'a str> {
    let held = app.prefs.get(key).and_then(|v| v.as_array());
    held.into_iter().flatten().filter_map(|v| v.as_str()).collect()
}

impl Space {
    /// The space in force. A stored name since removed is every project.
    pub fn of(app: &App) -> Space {
        let order = strings(app, "ade.projectOrder");
        let mut projects: Vec<&Project> = app.store.projects.iter().collect();
        projects.sort_by_key(|p| order.iter().position(|o| *o == p.path).unwrap_or(order.len()));
        // A copy attached after the filing takes the first tag among its siblings.
        let mut spaces: HashMap<&str, &str> = HashMap::new();
        for (key, space) in projects.iter().filter_map(|p| Some((key(p), filed(p)?))) {
            spaces.entry(key).or_insert(space);
        }
        let projects: Vec<_> = projects
            .iter()
            .map(|p| {
                let space = filed(p).or_else(|| spaces.get(key(p)).copied());
                (key(p).into(), p.path.clone(), space.map(String::from))
            })
            .collect();
        let named = |name: &str| {
            strings(app, "ade.spaces").contains(&name) || projects.iter().any(|(.., s)| s.as_deref() == Some(name))
        };
        let up = app.prefs.str("ade.space").filter(|s| !s.is_empty());
        Space {
            name: up.filter(|s| named(s)).map(Into::into),
            projects,
        }
    }

    /// Whether a task belongs to what the reader is looking at. One under a
    /// project nobody attached shows under no space; one with no project, in all.
    pub fn shows(&self, path: &str) -> bool {
        let space = self.name.as_deref();
        let its = |(key, at, _): &&(String, String, Option<String>)| at == path || attach_remote(path) == Some(key);
        let filed = |space| self.projects.iter().filter(its).any(|(.., s)| s.as_deref() == space);
        space.is_none() || is_scratch(path) || filed(space)
    }
}
