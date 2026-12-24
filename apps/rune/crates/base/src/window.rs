use std::sync::OnceLock;

use dray_core::store::home_override;
use rune::{App as Host, AppSpec, Cx, El, Titlebar, col, el};
use ui_theme::shell;

use crate::{Action, App, Part, Place, Prefs, WindowFacts, holiday};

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
    let mut app = App::live(parts, prefs, &host);
    holiday::check(&mut app);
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
    host.on_focus(|app, focused, _| {
        if focused {
            holiday::check(app);
        }
    })
    .on_visibility(|app, shown, tx| {
        holiday::check(app);
        app.act(Action::WindowShown(shown), tx);
    })
    .with_state(app)
    .run();
}

/// Whether no GPU draws this window, answered once a run and `None` until then:
/// Rune paints the first frames on the CPU while the GPU gets ready. A Linux
/// machine without one still has a software driver that calls itself a GPU, so
/// there the machine itself is asked.
fn draws_in_software(cx: &Cx<App>) -> Option<bool> {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    let no_device = || {
        cfg!(target_os = "linux")
            && !std::fs::read_dir("/dev/dri").is_ok_and(|nodes| {
                nodes
                    .flatten()
                    .any(|node| node.file_name().to_string_lossy().starts_with("renderD"))
            })
    };
    if ANSWER.get().is_none() {
        let answer = if no_device() {
            Some(true)
        } else {
            cx.render_tier().map(|tier| tier.is_software())
        };
        answer.map(|is| ANSWER.set(is));
    }
    ANSWER.get().copied()
}

fn view(app: &App, cx: &mut Cx<App>) -> El {
    app.window.set(WindowFacts {
        size: cx.window_size(),
        maximized: cx.is_maximized(),
        full_screen: cx.is_full_screen(),
        system_dark: cx.system_dark(),
        reduced_motion: cx.system_reduced_motion(),
        software: draws_in_software(cx),
        scale: cx.env().scale,
    });
    // A focused field that goes takes its focus with it, as in a browser. Rune
    // would pass it to the next control, and the rest of a passphrase with it.
    cx.no_focus_rescue();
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
}
