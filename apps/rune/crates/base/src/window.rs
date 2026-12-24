use dray_core::store::home_override;
use rune::{App as Host, AppSpec, Cx, El, FontSmoothing, SystemMaterial, Titlebar, col, el};
use ui_theme::{fade, shell};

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

/// An app whose text is drawn as the page's is: `-webkit-font-smoothing: antialiased`,
/// which means something on a Mac alone. Elsewhere Rune already draws as Chromium does.
pub(crate) fn host(spec: AppSpec<App>) -> Host<App> {
    let host = Host::new(spec);
    if cfg!(target_os = "macos") {
        host.font_smoothing(FontSmoothing::Off)
    } else {
        host
    }
}

/// Opens the window on `parts` and runs until it closes.
pub fn run(parts: &'static [&'static dyn Part]) {
    let host = host(spec(App::bare))
        .app_id("dray-rune")
        .transparent(cfg!(target_os = "macos"))
        .tab_visits_controls(true)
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
            // Rows read "5m", so nothing on screen is staler than half of its own unit.
            std::thread::sleep(std::time::Duration::from_secs(30));
            clock.update(|app, _| {
                app.now = ui_store::time::now_millis();
                app.store.list_version += 1;
            });
        }
    });
    let chrome = app.chrome();
    host.color_scheme(chrome).with_state(app).run();
}

/// The frame, or Settings over it. The frame is hidden there rather than gone,
/// so every transcript and draft is where it was left.
fn page(app: &App) -> El {
    let frame = app.draw(Place::Frame).unwrap_or_else(el);
    let settings = app.nav.settings_open().then(|| app.draw(Place::Settings)).flatten();
    let layer = |key: &str, e: El| col().key(key).w_full().h_full().child(e);
    let hidden = settings.is_some();
    col()
        .w_full()
        .h_full()
        .child(layer("app", frame).hidden(hidden))
        .children(settings.map(|e| layer("settings", e)))
}

pub(crate) fn view(app: &App, cx: &mut Cx<App>) -> El {
    let zoom = app.zoom() as f32;
    cx.zoom(zoom);
    cx.titlebar_height(shell::TITLEBAR * zoom);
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
    // Buttons, tabs and radios take Tab and the arrows, as they do in the React app.
    cx.web_focus();
    // `* { outline-ring/50 }`, for whatever sets no ring of its own.
    cx.focus_ring(3.0, 0.0, fade(look.c.ring, 0.5));
    let over = app.draw_all(Place::Overlay);
    let (body, over) = match app.stage {
        Some(((w, h), draw)) => (el().key("stage").size(w, h).child(draw(app)).children(over), Vec::new()),
        None => (page(app), over),
    };
    let chrome = app.chrome();
    // Mounting under a new name is what runs it again when the choice changes.
    let dress = el()
        .key(format!("chrome/{chrome:?}"))
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .on_mount(move |_: &mut App, tx| tx.set_color_scheme(chrome));
    // Behind the page and not round it, so losing it in full screen moves nothing
    // else in the tree. A material also stands in for its own element's fill.
    let material = look.glass.then(|| {
        el().key("material")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .system_material(SystemMaterial::Sidebar)
    });
    let page = col()
        .key("page")
        .w_full()
        .h_full()
        .fill(look.window())
        .color(look.c.foreground)
        .child(body)
        .children(over)
        .children(app.take_layer());
    el().key("window")
        .w_full()
        .h_full()
        .children(material)
        .child(dress)
        .child(page)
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
