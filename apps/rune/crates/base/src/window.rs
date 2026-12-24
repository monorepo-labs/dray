use dray_core::store::home_override;
use rune::{App as Host, AppSpec, Cx, El, Titlebar, WindowEvent, col, el};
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

/// The app over `spec`, hearing keys ahead of whatever has focus.
pub(crate) fn host(spec: AppSpec<App>) -> Host<App> {
    Host::new(spec)
        // A Mac goes by its Keyboard navigation setting, as its web views do.
        .tab_visits_controls(!cfg!(target_os = "macos"))
        .on_key_capture(|app, key, tx| app.key_first(key, tx))
        .on_modifiers(|app, held, _| app.modifiers(held))
        .on_window_event(|app, event, _| {
            // As an update of its own: it then runs after the click has landed, and redraws.
            if matches!(event, WindowEvent::PointerButton { pressed: false, .. })
                && let Some(handle) = app.handle()
            {
                handle.update(|app: &mut App, _| app.released());
            }
            false
        })
}

/// Opens the window on `parts` and runs until it closes.
pub fn run(parts: &'static [&'static dyn Part]) {
    let host = host(spec(App::bare))
        .app_id("dray-rune")
        .titlebar(
            // Dray draws its own three buttons off a Mac, as the React app does.
            Titlebar::new(shell::TITLEBAR)
                .traffic_lights(9.0, 12.0)
                .controls(cfg!(target_os = "macos"))
                .own_frame(true),
        )
        .on_focus(|app, on, tx| app.focus(on, tx));
    let prefs = Prefs::load(
        home_override()
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".dray"))
            .join("rune-ui.json"),
    );
    let app = App::live(parts, prefs, &host);
    let clock = host.handle();
    std::thread::spawn(move || {
        loop {
            // `useClock.ts`'s own beat.
            std::thread::sleep(std::time::Duration::from_secs(10));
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
    // Every control is a Tab stop, as each is an HTML button or a `tabindex` in React.
    cx.web_focus();
    // A focused field that goes takes its focus with it, as in a browser. Rune
    // would pass it to the next control, and the rest of a passphrase with it.
    cx.no_focus_rescue();
    let look = app.look();
    cx.help_look(ui_kit::help_look(look));
    // Tab stops at every button, as in the React app. A click focuses one too,
    // but for WebKit on a Mac, where Return must still reach a waiting card.
    cx.web_focus();
    if cfg!(target_os = "macos") {
        cx.keyboard_focus_only();
    }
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
}
