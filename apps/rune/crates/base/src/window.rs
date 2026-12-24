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
        poll: Some(|app, clock, tx| app.poll(clock, tx)),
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
            // `useClock`: well inside a minute, the finest thing a row's time says.
            std::thread::sleep(std::time::Duration::from_secs(10));
            clock.update(|app, _| app.tick(ui_store::time::now_millis()));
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
    let look = app.look();
    cx.help_look(ui_kit::help_look(look));
    // As an HTML button takes them.
    cx.press_on_return();
    cx.press_on_space_release();
    let over = app.draw_all(Place::Overlay);
    let (body, over) = match app.stage {
        Some(((w, h), draw)) => (el().key("stage").size(w, h).child(draw(app)).children(over), Vec::new()),
        None => (app.draw(Place::Frame).unwrap_or_else(el), over),
    };
    col()
        .key("window")
        .on_window_focus(|app: &mut App, focused, tx| app.window_focus(focused, tx))
        .w_full()
        .h_full()
        .fill(look.frame())
        .color(look.c.foreground)
        .child(body)
        .children(over)
        .children(app.take_layer())
}
