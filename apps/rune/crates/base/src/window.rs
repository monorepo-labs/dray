use dray_core::store::home_override;
use rune::{App as Host, AppSpec, Cx, El, Titlebar, col, el};
use ui_theme::shell;

use crate::{App, Part, Place, Prefs, WindowFacts};

pub(crate) const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/Geist-Variable.ttf"),
    include_bytes!("../assets/GeistMono-Variable.ttf"),
];

pub(crate) fn spec(init: fn() -> App) -> AppSpec<App> {
    AppSpec {
        min_size: Some((720.0, 480.0)),
        fonts: FONTS,
        families: ("Geist", "Geist Mono"),
        on_key: Some(|app, key, tx| app.key(key, tx)),
        ..AppSpec::new("Dray", (1200.0, 800.0), init, view)
    }
}

/// Opens the window on `parts` and runs until it closes.
pub fn run(parts: &'static [&'static dyn Part]) {
    let host = Host::new(spec(App::bare)).app_id("dray-rune").titlebar(
        // Dray draws its own three buttons off a Mac, as the React app does.
        Titlebar::new(shell::TITLEBAR)
            .traffic_lights(9.0, 12.0)
            .controls(cfg!(target_os = "macos"))
            .own_frame(true),
    );
    let prefs = Prefs::load(
        home_override()
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".dray"))
            .join("rune-ui.json"),
    );
    let app = App::live(parts, prefs, &host);
    let clock = host.handle();
    std::thread::spawn(move || {
        loop {
            // Rows read "5m", so nothing on screen is staler than half of its own unit.
            std::thread::sleep(std::time::Duration::from_secs(30));
            clock.update(|app, _| {
                app.now = ui_store::time::now_millis();
                app.store.list_version += 1;
            });
        }
    });
    host.with_state(app).run();
}

fn view(app: &App, cx: &mut Cx<App>) -> El {
    app.window.set(WindowFacts {
        size: cx.window_size(),
        maximized: cx.is_maximized(),
        full_screen: cx.is_full_screen(),
        system_dark: cx.system_dark(),
        focused: cx.window_focused(),
    });
    // A focused field that goes takes its focus with it, as in a browser. Rune
    // would pass it to the next control, and the rest of a passphrase with it.
    cx.no_focus_rescue();
    // Tab reaches every control and arrows move a focused radio, as a page has it.
    cx.web_focus();
    let look = app.look();
    cx.help_look(ui_kit::help_look(look));
    let over = app.draw_all(Place::Overlay);
    let (body, over) = match app.stage {
        Some(((w, h), draw)) => (el().key("stage").size(w, h).child(draw(app)).children(over), Vec::new()),
        None => (app.draw(Place::Frame).unwrap_or_else(el), over),
    };
    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(look.frame())
        .color(look.c.foreground)
        .child(body)
        .children(over)
        .children(app.take_layer())
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;
    use crate::Page;

    fn stage(app: &App) -> El {
        let button = |key: &'static str| el().key(key).size(80.0, 30.0).role("button").focusable(true);
        let gone = app.nav.page != Page::NewTask;
        col()
            .children((!gone).then(|| button("going")))
            .child(button("staying"))
    }

    #[test]
    fn focus_goes_with_the_control_that_held_it() {
        let mut app = App::bare();
        app.stage = Some(((200.0, 100.0), stage));
        let mut rt = Runtime::new(app, view, (200.0, 100.0), Env::new(true, 1.0));
        let focused = |rt: &Runtime<App>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        rt.frame(0.0);
        rt.update(|_, tx| tx.focus("going", true));
        rt.frame(0.0);
        assert_eq!(focused(&rt).as_deref(), Some("going"));
        rt.update(|app, _| app.nav.page = Page::Settings);
        rt.frame(0.0);
        assert_eq!(focused(&rt), None);
    }

    #[test]
    fn a_menu_opened_by_a_press_takes_the_arrows() {
        let mut app = App::bare();
        app.stage = Some(((200.0, 200.0), |app| {
            let open = |app: &mut App, _: &mut rune::Tx| {
                app.open_menu("menu", ui_kit::At::Key("pick".into(), rune::Side::Bottom));
            };
            if let Some(menu) = app.menu("menu") {
                let entries = ["One", "Two", "Three"].map(|t| ui_kit::Item::new(t).into());
                app.float(|layer| {
                    ui_kit::Menu::new("rows", menu.at.clone(), entries.into()).build(
                        app.look(),
                        layer,
                        |app: &mut App, _| app.menu = None,
                    );
                });
            }
            el().key("pick")
                .size(80.0, 30.0)
                .role("button")
                .label("Pick")
                .on_press(open)
        }));
        let key = |key| rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        };
        let mut rt = Runtime::new(app, view, (200.0, 200.0), Env::new(true, 1.0));
        let focused = |rt: &Runtime<App>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        rt.frame(0.0);
        rt.click("pick");
        rt.frame(0.1);
        rt.frame(0.5);
        assert_eq!(focused(&rt).as_deref(), Some("rows"));
        for row in ["rows/0", "rows/1"] {
            rt.key(key(rune::Key::Down));
            rt.frame(0.6);
            assert_eq!(focused(&rt).as_deref(), Some(row));
        }
        rt.key(key(rune::Key::Escape));
        rt.frame(0.7);
        rt.frame(1.5);
        assert_eq!(focused(&rt).as_deref(), Some("pick"));
    }
}
