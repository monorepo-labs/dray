use rune::Icon;
use ui_base::icons::dray;
use ui_base::{App, Engine};
use ui_settings_rows::{ALL_SETTINGS_TABS, is_settings_tab};

pub struct Tab {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static Icon,
}

/// `SettingsPage`'s name and icon for each tab.
const TABS: [Tab; ALL_SETTINGS_TABS.len()] = [
    tab("servers", "Servers", &dray::SERVERS),
    tab("mcp", "MCP", &dray::PLUGIN),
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

/// The ones this platform has, in the list's order. Browser waits for an engine:
/// until then its page has nothing on it.
pub fn tabs(app: &App) -> impl Iterator<Item = &'static Tab> {
    let browser = Engine::here(app);
    TABS.iter()
        .filter(move |t| is_settings_tab(t.id) && (browser || t.id != "browser"))
}

/// The tab on screen, `spaces/new` naming `spaces`. The first for one nobody knows.
pub fn tab_of(app: &App) -> &'static Tab {
    let route = app.nav.settings;
    let id = route.and_then(|r| r.split('/').next()).unwrap_or_default();
    tabs(app).find(|t| t.id == id).unwrap_or(&TABS[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_has_its_name_and_icon_in_the_lists_order() {
        assert_eq!(TABS.map(|t| t.id), ALL_SETTINGS_TABS);
    }

    fn at(route: Option<&'static str>) -> App {
        let mut app = App::bare();
        app.nav.settings = route;
        app
    }

    #[test]
    fn a_route_names_its_tab() {
        assert_eq!(tab_of(&at(Some("about"))).label, "About");
        assert_eq!(tab_of(&at(Some("mcp"))).label, "MCP");
        assert_eq!(tab_of(&at(Some("spaces/new"))).id, "spaces");
    }

    #[test]
    fn anything_else_opens_on_servers() {
        for route in [None, Some(""), Some("nope")] {
            assert_eq!(tab_of(&at(route)).id, "servers");
        }
    }

    #[test]
    fn browser_is_there_once_an_engine_is() {
        let mut app = at(Some("browser"));
        assert_eq!(tab_of(&app).id, "servers");
        assert!(tabs(&app).all(|t| t.id != "browser"));
        app.part_mut::<Engine>().chromium = Some(ui_base::Chromium::Absent);
        assert_eq!(tab_of(&app).id, "browser");
        assert_eq!(tabs(&app).count(), ALL_SETTINGS_TABS.len());
    }
}
