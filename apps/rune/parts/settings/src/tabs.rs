use rune::Icon;
use ui_base::icons::dray;
use ui_settings_rows::{ALL_SETTINGS_TABS, is_settings_tab};

pub struct Tab {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static Icon,
}

/// `SettingsPage`'s name and icon for each tab.
const TABS: [Tab; ALL_SETTINGS_TABS.len()] = [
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

/// The ones this platform has, in the list's order.
pub fn tabs() -> impl Iterator<Item = &'static Tab> {
    TABS.iter().filter(|t| is_settings_tab(t.id))
}

/// The tab a route names, `spaces/new` naming `spaces`. The first for one nobody knows.
pub fn tab_of(route: Option<&str>) -> &'static Tab {
    let id = route.and_then(|r| r.split('/').next()).unwrap_or_default();
    tabs().find(|t| t.id == id).unwrap_or(&TABS[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_has_its_name_and_icon_in_the_lists_order() {
        assert_eq!(TABS.map(|t| t.id), ALL_SETTINGS_TABS);
    }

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
