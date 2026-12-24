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
    });
    // A focused field that goes takes its focus with it, as in a browser. Rune
    // would pass it to the next control, and the rest of a passphrase with it.
    cx.no_focus_rescue();
    let look = app.look();
    cx.help_look(ui_kit::help_look(look));
    // Tab stops at every button and a click focuses it, as in the React app.
    cx.web_focus();
    cx.press_on_space_release();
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

    #[derive(Default)]
    struct Marks(ui_kit::Copied<u8>);

    fn copying(app: &App) -> El {
        let slow = el().key("slow").size(80.0, 30.0).role("button");
        let tip = ui_kit::Tip::new("After a while").side(rune::Side::Bottom).delay(0.5);
        col()
            .child(app.tip("slow", slow, tip))
            .child(
                el().key("copy")
                    .size(80.0, 30.0)
                    .on_press(|_: &mut App, tx: &mut rune::Tx| {
                        App::copy("the text", 7, tx, |app| &mut app.part_mut::<Marks>().0)
                    }),
            )
    }

    fn running() -> Runtime<App> {
        let mut app = App::bare();
        app.stage = Some(((400.0, 300.0), copying));
        let mut rt = Runtime::new(app, view, (400.0, 300.0), Env::new(true, 1.0));
        rt.poll = Some(|app, clock, tx| app.poll(clock, tx));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn a_copy_is_marked_once_written_and_for_a_while() {
        let mut rt = running();
        let marked = |rt: &mut Runtime<App>| rt.state.part_mut::<Marks>().0.is(&7);
        let mut write = |rt: &mut Runtime<App>, answer| {
            rt.click("copy");
            rt.frame(0.0);
            let write = rt.take_copy_request().unwrap();
            assert_eq!(write.content().text(), "the text");
            assert!(!marked(rt), "not before it is written");
            rt.complete_copy(write.id().unwrap(), answer);
            rt.frame(0.0);
            marked(rt)
        };
        assert!(!write(&mut rt, Err(rune::CopyError::Failed("no".into()))));
        assert!(write(&mut rt, Ok(())));
        rt.frame(1.5);
        assert!(rt.state.part_mut::<Marks>().0.is(&7));
        rt.frame(0.2);
        assert!(!rt.state.part_mut::<Marks>().0.is(&7));
    }

    #[test]
    fn a_tooltip_with_a_delay_waits_for_it() {
        let mut rt = running();
        let (x, y) = rt.find("slow").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.4);
        assert!(rt.find("slow/tip").is_none());
        rt.frame(0.2);
        rt.frame(0.0);
        assert!(rt.find("slow/tip").is_some());
    }
}
