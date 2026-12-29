//! Which app this process is, and its version: what an event, a crash report,
//! a request and a server's welcome all say. The core is built into more than
//! one app, so its own version is only the default.

use std::sync::OnceLock;

struct App {
    name: &'static str,
    version: &'static str,
}

static APP: OnceLock<App> = OnceLock::new();

/// Says which app this is. First thing in an app's `main`, ahead of its
/// server's half too: a request or an event before it goes out as the default,
/// and what those are built from is kept for the process's life.
pub fn set(name: &'static str, version: &'static str) {
    let _ = APP.set(App { name, version });
}

/// `tauri` unless [`set`]: the app on analytics' every event.
pub fn app() -> &'static str {
    APP.get().map_or("tauri", |a| a.name)
}

/// The app's version, never the core's where the two differ.
pub fn version() -> &'static str {
    APP.get().map_or(env!("CARGO_PKG_VERSION"), |a| a.version)
}

/// The channel `version` went out on, by the feed's names. The build's own,
/// not the reader's pick, which only says what they are offered next.
pub fn channel(version: &str) -> &'static str {
    if version.contains('-') { "beta" } else { "stable" }
}

/// `Dray/<version>`, on every request.
pub fn user_agent() -> String {
    format!("Dray/{}", version())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prerelease_is_beta() {
        assert_eq!(channel("1.0.0-beta.1"), "beta");
        assert_eq!(channel("0.52.3"), "stable");
    }

    /// Anything else naming the core's version would say it for every app.
    #[test]
    fn nothing_else_names_the_cores_version() {
        fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && std::fs::read_to_string(&path).unwrap().contains("CARGO_PKG_VERSION")
                {
                    found.push(path.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        let mut found = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        assert_eq!(found, ["about.rs"]);
    }
}
