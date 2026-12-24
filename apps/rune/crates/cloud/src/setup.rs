//! A project's base setup: what is saved, what its checkout says, a pasted `.env`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::CloudProjectConfig;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudApp {
    pub name: String,
    pub path: String,
    pub enabled: bool,
    pub build: String,
    pub test: String,
}

/// One env var on the setup page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvEdit {
    pub name: String,
    /// `None` keeps what is saved.
    pub value: Option<String>,
    /// Only ever turns on: the site keeps a saved one sensitive whatever a
    /// later save says, until the variable is removed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sensitive: bool,
}

/// A setup as the page saves it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSave {
    pub branch: String,
    pub runtime: String,
    pub install: String,
    pub workspace: Option<String>,
    pub apps: Vec<CloudApp>,
    pub env: Vec<EnvEdit>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DetectedApp {
    pub name: String,
    pub path: String,
    pub build: Option<String>,
    pub test: Option<String>,
}

/// What a project's own files say it needs to build.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DetectedSetup {
    pub runtime: Option<String>,
    pub install: Option<String>,
    pub workspace: Option<String>,
    pub apps: Vec<DetectedApp>,
    /// Names out of the repo's `.env.example` and its kin.
    pub env: Vec<String>,
}

/// `KEY=value` lines out of a pasted `.env`: comments, `export ` and one pair of
/// matching quotes dropped. Later lines win.
pub fn parse_dotenv(text: &str) -> Vec<EnvEdit> {
    let mut out: Vec<EnvEdit> = Vec::new();
    for raw in text.lines() {
        // A file saved with a byte order mark opens on one, which is no name.
        let line = raw.trim().trim_start_matches('\u{feff}').trim_start();
        let line = match line.strip_prefix("export") {
            Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
            _ => line,
        };
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let (name, value) = (name.trim(), value.trim());
        if !is_env_name(name) {
            continue;
        }
        let quoted = ['"', '\''].into_iter().find_map(|q| {
            let inner = value.strip_prefix(q)?;
            inner.strip_suffix(q)
        });
        let value = Some(quoted.unwrap_or_else(|| uncommented(value)).to_string());
        match out.iter_mut().find(|e| e.name == name) {
            Some(had) => had.value = value,
            None => out.push(EnvEdit {
                name: name.into(),
                value,
                sensitive: false,
            }),
        }
    }
    out
}

fn is_env_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `value` up to a `#` with a space before it.
fn uncommented(value: &str) -> &str {
    let hash = value
        .match_indices('#')
        .find(|(at, _)| value[..*at].ends_with(char::is_whitespace));
    hash.map_or(value, |(at, _)| value[..at].trim_end())
}

/// The setup page's starting point: what is saved, with whatever the checkout
/// says filling what nothing saved yet. Which fields the checkout filled comes
/// beside it, to mark them Detected: `runtime`, `install`, `<path>:build`,
/// `<path>:test`.
pub fn with_detected(
    saved: Option<&CloudProjectConfig>,
    found: Option<&DetectedSetup>,
) -> (ProjectSave, BTreeSet<String>) {
    let mut detected = BTreeSet::new();
    let mut pick = |key: String, mine: Option<&str>, theirs: Option<&str>| {
        if let Some(mine) = mine.filter(|m| !m.is_empty()) {
            return mine.to_string();
        }
        if theirs.is_some_and(|t| !t.is_empty()) {
            detected.insert(key);
        }
        theirs.unwrap_or_default().to_string()
    };
    let mut apps = saved.map(|s| s.apps.clone()).unwrap_or_default();
    for app in found.iter().flat_map(|f| &f.apps) {
        let (build, test) = (format!("{}:build", app.path), format!("{}:test", app.path));
        match apps.iter_mut().find(|a| a.path == app.path) {
            Some(have) => {
                have.build = pick(build, Some(&have.build), app.build.as_deref());
                have.test = pick(test, Some(&have.test), app.test.as_deref());
            }
            None => {
                let build = pick(build, None, app.build.as_deref());
                let test = pick(test, None, app.test.as_deref());
                apps.push(CloudApp {
                    name: app.name.clone(),
                    path: app.path.clone(),
                    enabled: !build.is_empty() || !test.is_empty(),
                    build,
                    test,
                });
            }
        }
    }
    let kept = saved.iter().flat_map(|s| s.env.iter().map(move |name| (s, name)));
    let mut env: Vec<EnvEdit> = kept
        .map(|(s, name)| EnvEdit {
            name: name.clone(),
            value: None,
            sensitive: s.sensitive.contains(name),
        })
        .collect();
    // A name the repo's env example lists and nothing saved yet, its value left to fill.
    for name in found.iter().flat_map(|f| &f.env) {
        if !env.iter().any(|e| &e.name == name) {
            env.push(EnvEdit {
                name: name.clone(),
                value: Some(String::new()),
                sensitive: false,
            });
        }
    }
    let theirs = |field: fn(&DetectedSetup) -> &Option<String>| found.and_then(|f| field(f).as_deref());
    let setup = ProjectSave {
        branch: saved.map(|s| s.branch.clone()).unwrap_or_default(),
        runtime: pick(
            "runtime".into(),
            saved.map(|s| s.runtime.as_str()),
            theirs(|f| &f.runtime),
        ),
        install: pick(
            "install".into(),
            saved.map(|s| s.install.as_str()),
            theirs(|f| &f.install),
        ),
        workspace: saved
            .and_then(|s| s.workspace.clone())
            .or_else(|| theirs(|f| &f.workspace).map(str::to_string)),
        apps,
        env,
    };
    (setup, detected)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn env(name: &str, value: Option<&str>) -> EnvEdit {
        EnvEdit {
            name: name.into(),
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    #[test]
    fn a_dotenv_reads_keys_quotes_exports_and_comments() {
        let text =
            "# db\nDATABASE_URL=\"postgres://a b\"\nexport KEY='v=1'\nPLAIN=x # note\nBAD LINE\n=nothing\nKEY=later\n";
        assert_eq!(
            parse_dotenv(text),
            [
                env("DATABASE_URL", Some("postgres://a b")),
                env("KEY", Some("later")),
                env("PLAIN", Some("x")),
            ]
        );
    }

    #[test]
    fn a_dotenv_keeps_what_only_looks_like_a_comment_or_a_quote() {
        let text = "\u{feff}A=x#y\r\n#B=1\nC=\"\nD='it\"\nE=\n1F=x\nexported=1\nexport\tG=2";
        assert_eq!(
            parse_dotenv(text),
            [
                env("A", Some("x#y")),
                env("C", Some("\"")),
                env("D", Some("'it\"")),
                env("E", Some("")),
                env("exported", Some("1")),
                env("G", Some("2")),
            ]
        );
    }

    fn saved(more: serde_json::Value) -> CloudProjectConfig {
        let mut config = json!({ "slug": "x/app", "branch": "main", "status": "ready", "build": null });
        config
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        serde_json::from_value(config).unwrap()
    }

    fn detected(value: serde_json::Value) -> DetectedSetup {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn what_nothing_saved_is_filled_from_the_checkout_and_marked() {
        let saved = saved(json!({
            "status": "not_set_up", "runtime": "Node 20", "install": "", "workspace": null, "env": ["A"],
            "apps": [{ "name": "web", "path": "apps/web", "enabled": false, "build": "mine", "test": "" }],
        }));
        let found = detected(json!({
            "runtime": "Node 22.19 · pnpm 10.4",
            "install": "pnpm install --frozen-lockfile",
            "workspace": "pnpm workspace",
            "apps": [
                { "name": "web", "path": "apps/web", "build": "pnpm --filter web build", "test": "pnpm --filter web test" },
                { "name": "api", "path": "apps/api", "build": "pnpm --filter api build", "test": null },
            ],
        }));
        let (setup, marks) = with_detected(Some(&saved), Some(&found));
        assert_eq!(setup.runtime, "Node 20");
        assert_eq!(setup.install, "pnpm install --frozen-lockfile");
        assert_eq!(setup.workspace.as_deref(), Some("pnpm workspace"));
        assert_eq!(
            json!(setup.apps),
            json!([
                { "name": "web", "path": "apps/web", "enabled": false, "build": "mine", "test": "pnpm --filter web test" },
                { "name": "api", "path": "apps/api", "enabled": true, "build": "pnpm --filter api build", "test": "" },
            ])
        );
        assert_eq!(setup.env, [env("A", None)]);
        assert_eq!(
            marks.into_iter().collect::<Vec<_>>(),
            ["apps/api:build", "apps/web:test", "install"]
        );
    }

    #[test]
    fn the_env_examples_names_are_added_empty_where_nothing_is_saved() {
        let found = detected(json!({ "runtime": "Node", "apps": [], "env": ["DATABASE_URL", "API_KEY"] }));
        let (setup, _) = with_detected(None, Some(&found));
        assert_eq!(setup.env, [env("DATABASE_URL", Some("")), env("API_KEY", Some(""))]);
        let (setup, _) = with_detected(Some(&saved(json!({ "env": ["API_KEY"] }))), Some(&found));
        assert_eq!(setup.env, [env("API_KEY", None), env("DATABASE_URL", Some(""))]);
    }

    #[test]
    fn a_saved_sensitive_mark_is_carried_so_a_save_sends_it_back() {
        let saved = saved(json!({ "env": ["A", "B"], "sensitive": ["B"] }));
        let (setup, _) = with_detected(Some(&saved), None);
        assert_eq!(
            json!(setup.env),
            json!([{ "name": "A", "value": null }, { "name": "B", "value": null, "sensitive": true }])
        );
    }
}
