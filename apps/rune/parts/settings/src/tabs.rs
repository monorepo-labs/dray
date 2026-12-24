use rune::Icon;
use ui_base::icons::dray;

pub struct Tab {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static Icon,
}

/// Every tab in the list's order: `settingsTabs.ts`'s ids with `SettingsPage`'s
/// names and icons. All of them, since the island and dictation run on every
/// desktop and Labs is left out only of a browser.
pub const TABS: &[Tab] = &[
    tab("servers", "Servers", &dray::SERVERS),
    tab("sandboxes", "Sandboxes", &dray::BOAT),
    tab("projects", "Projects", &dray::FOLDER),
    tab("import", "Import", &dray::DOWNLOAD),
    tab("accounts", "Agents", &dray::AGENTS),
    tab("cloud", "Cloud", &dray::CLOUD),
    tab("secrets", "Vault", &dray::VAULT),
    tab("transcription", "Transcription", &dray::MICROPHONE),
    tab("appearance", "Appearance", &dray::PALETTE),
    tab("spaces", "Spaces", &dray::SPACES),
    tab("integrations", "Integrations", &dray::INTEGRATIONS),
    tab("browser", "Browser", &dray::GLOBE),
    tab("shortcuts", "Shortcuts", &dray::BOLT),
    tab("island", "Island", &dray::TOGGLE),
    tab("labs", "Labs", &dray::FLASK),
    tab("composer", "Composer", &dray::CHAT),
    tab("breaks", "Breaks", &dray::CLOCK),
    tab("changelog", "Changelog", &dray::CHANGELOG),
    tab("about", "About", &dray::INFO),
];

const fn tab(id: &'static str, label: &'static str, icon: &'static Icon) -> Tab {
    Tab { id, label, icon }
}

/// The tab a route names, `spaces/new` naming `spaces`. The first for one nobody knows.
pub fn tab_of(route: Option<&str>) -> &'static Tab {
    let id = route.and_then(|r| r.split('/').next()).unwrap_or_default();
    TABS.iter().find(|t| t.id == id).unwrap_or(&TABS[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_names_its_tab() {
        assert_eq!(tab_of(Some("about")).label, "About");
        assert_eq!(tab_of(Some("spaces/new")).id, "spaces");
    }

    #[test]
    fn anything_else_opens_on_servers() {
        for route in [None, Some(""), Some("nope")] {
            assert_eq!(tab_of(route).id, "servers");
        }
    }
}
