use dray_core::store::home_override;
use rune::{App as Host, AppSpec, Cx, El, Titlebar, col, el};
use ui_theme::shell;

use crate::{App, Mods, Part, Place, Prefs, WindowFacts, crash};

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
        poll: Some(|app, clock, tx| app.settle(clock, tx)),
        ..AppSpec::new("Dray", (1200.0, 800.0), init, view)
    }
}

/// The window's hooks, a snapshot's and a test's as well as the app's.
pub(crate) fn host(spec: AppSpec<App>) -> Host<App> {
    Host::new(spec)
        .on_key_capture(|app, key, tx| app.capture(key, tx))
        .on_modifiers(|app, held, tx| app.modifiers(Mods::of(held), tx))
        .on_focus(|app, focused, tx| app.focus(focused, tx))
        .capture_panic_location(true)
        .recover_panics_with(|app, _, cx| {
            if !app.crashed {
                return view(app, cx);
            }
            cx.help_look(ui_kit::help_look(app.look()));
            crash::screen(app)
        })
        .on_panic(crash::caught)
}

/// Opens the window on `parts` and runs until it closes.
pub fn run(parts: &'static [&'static dyn Part]) {
    let host = host(spec(App::bare)).app_id("dray-rune").titlebar(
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
    let app = App::live(parts, prefs, host.handle(), 0);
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
    });
    // A focused field that goes takes its focus with it, as in a browser. Rune
    // would pass it to the next control, and the rest of a passphrase with it.
    cx.no_focus_rescue();
    let look = app.look();
    cx.help_look(ui_kit::help_look(look));
    let (body, over) = match (app.stage, app.draw(Place::Gate)) {
        (Some(((w, h), draw)), _) => {
            let over = app.draw_all(Place::Overlay);
            (el().key("stage").size(w, h).child(draw(app)).children(over), Vec::new())
        }
        (None, Some(gate)) => (gate, Vec::new()),
        (None, None) => {
            let over = app.draw_all(Place::Overlay);
            (app.draw(Place::Frame).unwrap_or_else(el), over)
        }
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
        .children(app.draw_all(Place::Front))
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
}
