//! Every Settings tab, in sidebar order.

/// Dictation and Dray Island run on a Mac, Linux and Windows. Elsewhere their
/// tabs would be a page of controls for nothing.
const HAS_DICTATION: bool = cfg!(any(target_os = "macos", target_os = "linux", target_os = "windows"));
const HAS_ISLAND: bool = HAS_DICTATION;

/// Remote MCP's UI. `dray_proto::REMOTE_MCP` is the server's half; flip both together.
const REMOTE_MCP: bool = true;

/// Every tab there is, by id.
pub const ALL_SETTINGS_TABS: [&str; 20] = [
    "servers",
    "sandboxes",
    "projects",
    "mcp",
    "import",
    "accounts",
    "cloud",
    "secrets",
    "transcription",
    "appearance",
    "spaces",
    "integrations",
    "browser",
    "shortcuts",
    "island",
    "labs",
    "composer",
    "breaks",
    "changelog",
    "about",
];

/// The ones this platform has. Labs is the island's experiments, and this is
/// always the app itself, never the browser client React also asks about.
pub static SETTINGS_TABS: std::sync::LazyLock<Vec<&'static str>> = std::sync::LazyLock::new(|| {
    let here = |id: &&str| match *id {
        "island" | "labs" => HAS_ISLAND,
        "transcription" => HAS_DICTATION,
        "mcp" => REMOTE_MCP,
        _ => true,
    };
    ALL_SETTINGS_TABS.into_iter().filter(here).collect()
});

/// A tab this platform's Settings shows, read off a string from outside.
pub fn is_settings_tab(id: &str) -> bool {
    SETTINGS_TABS.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_shows_every_tab_in_order() {
        assert_eq!(*SETTINGS_TABS, ALL_SETTINGS_TABS);
    }

    #[test]
    fn only_a_tabs_own_id_names_it() {
        assert!(is_settings_tab("changelog"));
        assert!(!is_settings_tab("Changelog") && !is_settings_tab("") && !is_settings_tab("general"));
    }
}
