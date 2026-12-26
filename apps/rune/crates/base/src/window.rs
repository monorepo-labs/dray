use std::path::PathBuf;
use std::sync::{LazyLock, OnceLock};

use dray_core::store::home_override;
use rune::{
    App as Host, AppSpec, Cx, El, Env, FontSmoothing, Runtime, Spring, SystemMaterial, Titlebar, Tx, WindowPointerKind,
    col, el,
};
use ui_store::Store;
use ui_theme::{fade, shell};

use crate::listener::{Heard, hearing};
use crate::{App, Cover, Part, Place, Prefs, WindowFacts, crash, field_menu};

pub(crate) const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/Geist-Variable.ttf"),
    include_bytes!("../assets/GeistMono-Variable.ttf"),
];

/// The size the window opens at.
pub(crate) const OPENING: (f32, f32) = (1200.0, 800.0);

pub(crate) fn spec(init: fn() -> App) -> AppSpec<App> {
    AppSpec {
        min_size: Some((720.0, 480.0)),
        fonts: FONTS,
        families: ("Geist", "Geist Mono"),
        on_key: Some(|app, key, tx| app.key(key, tx)),
        poll: Some(poll),
        ..AppSpec::new("Dray", OPENING, init, view)
    }
}

/// An app whose text is drawn as the page's is: `-webkit-font-smoothing: antialiased`,
/// which means something on a Mac alone. Elsewhere Rune already draws as Chromium does.
/// It hears keys ahead of whatever has focus.
pub(crate) fn host(spec: AppSpec<App>) -> Host<App> {
    let host = hearing(Host::new(spec))
        .on_key_capture(|app, key, tx| app.capture(key, tx))
        .on_field_menu(field_menu::open)
        .on_modifiers(|app, held, tx| {
            app.hover_mods(crate::hover::is_mod(held));
            app.heard(Heard::Mods(held), tx);
            app.modifiers(held, tx);
        })
        .capture_panic_location(true)
        .recover_panics_with(|app, _, cx| {
            if app.crashed {
                crash::screen(app, cx)
            } else {
                view(app, cx)
            }
        })
        .on_panic(crash::caught);
    if cfg!(target_os = "macos") {
        host.font_smoothing(FontSmoothing::Off)
    } else {
        host
    }
}

/// The store's timers and news first, so the parts compare what they changed.
pub(crate) fn poll(app: &mut App, clock: f64, tx: &mut Tx) -> bool {
    // What faces and orbs move on. It changes no state, so no view is rebuilt.
    ui_faces::tick(clock, tx);
    app.frame_pieces(clock, tx) | app.tick_chats(clock, tx) | app.settle(clock, tx)
}

/// The whole window with nothing on screen, for tests: `click`, `key`, `frame` and
/// `window_focus` reach the app as they would in a real one.
pub fn offscreen(app: App) -> Runtime<App> {
    headless(app, OPENING, Env::default())
}

pub(crate) fn headless(app: App, size: (f32, f32), env: Env) -> Runtime<App> {
    let mut window = host(spec(App::bare)).headless_runtime(size, env);
    window.state = app;
    window
}

/// Where this app keeps files of its own.
pub fn home() -> PathBuf {
    home_override().unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".dray"))
}

/// Opens the window on `parts` and runs until it closes.
pub fn run(parts: &'static [&'static dyn Part]) {
    run_with(parts, |_| {});
}

/// [`run`], with `ready` over the preferences before anything has read one.
pub fn run_with(parts: &'static [&'static dyn Part], ready: impl FnOnce(&mut Prefs)) {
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
        .on_quit(|app, _| app.quit());
    let mut prefs = Prefs::load(home().join("rune-ui.json"));
    ready(&mut prefs);
    let mut app = App::live(parts, prefs, host.handle(), 0);
    let mut host = app.window_hooks(host);
    // Rune keeps one of these, and a part may have hooked it already.
    let mut ready = host.on_ready.take();
    let opened = host.handle();
    let host = host.on_ready(move |window| {
        ready.iter_mut().for_each(|f| f(window));
        opened.update(|app, _| app.opened());
    });
    let pointer = host.handle();
    let host = host.on_window_pointer(move |e| {
        parts.iter().for_each(|p| p.pointer(e, &pointer));
        if e.kind() == WindowPointerKind::Up {
            pointer.update(|app, tx| app.released(tx));
        }
    });
    let clock = host.handle();
    std::thread::spawn(move || {
        let mut beat = 0;
        loop {
            // `useClock`: well inside a minute, the finest thing a row's time says.
            std::thread::sleep(std::time::Duration::from_secs(10));
            beat = (beat + 1) % 6;
            clock.update(move |app, _| {
                app.move_clock(ui_store::time::now_millis());
                if beat == 0 {
                    app.chats(Store::sweep);
                }
            });
        }
    });
    // Long code is coloured off this thread, and nothing else would draw it once done.
    let wake = host.handle();
    ui_code::on_ready(move || wake.update(|_, _| {}));
    let chrome = app.chrome();
    host.color_scheme(chrome)
        .on_visibility(|app, shown, tx| {
            app.shown(shown, tx);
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
    static NO_DEVICE: LazyLock<bool> = LazyLock::new(|| {
        cfg!(target_os = "linux")
            && !std::fs::read_dir("/dev/dri").is_ok_and(|nodes| {
                nodes
                    .flatten()
                    .any(|node| node.file_name().to_string_lossy().starts_with("renderD"))
            })
    });
    if ANSWER.get().is_none() {
        let answer = if *NO_DEVICE {
            Some(true)
        } else {
            cx.render_tier().map(|tier| tier.is_software())
        };
        answer.map(|is| ANSWER.set(is));
    }
    ANSWER.get().copied()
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

/// How wide the element `key` is laid out, for what is drawn by it. Unlike a width
/// kept from `on_layout`, one that moves draws the view again before it is shown,
/// so nothing lands a frame late. `None` before that, and while it is hidden.
pub fn laid_width(key: &str) -> Option<f32> {
    rune::memo::layout_with(key, |r| r[2]).filter(|w| *w > 0.0)
}

/// Draws at the reader's zoom.
pub(crate) fn size(app: &App, cx: &mut Cx<App>) {
    let zoom = app.zoom() as f32;
    cx.zoom(zoom);
    cx.titlebar_height(shell::TITLEBAR * zoom);
}

pub(crate) fn view(app: &App, cx: &mut Cx<App>) -> El {
    size(app, cx);
    app.window.set(WindowFacts {
        size: app.stage.map_or_else(|| cx.window_size(), |(size, _)| size),
        maximized: cx.is_maximized(),
        full_screen: cx.is_full_screen(),
        system_dark: cx.system_dark(),
        reduced_motion: cx.system_reduced_motion(),
        software: draws_in_software(cx),
        tier: cx.render_tier(),
        cpu_frame: cx.renderer_kind().is_cpu(),
        scale: cx.env().scale,
        // As `App::window_focus` was last told: Rune's own says no until the first focus.
        focused: app.window.get().focused,
    });
    ui_faces::reduce_motion(cx.is_reduced_motion());
    // A focused field that goes takes its focus with it, as in a browser. Rune
    // would pass it to the next control, and the rest of a passphrase with it.
    cx.no_focus_rescue();
    let look = app.look();
    cx.help_look(ui_kit::help_look(look));
    // `* { outline-ring/50 }`, for whatever sets no ring of its own.
    cx.focus_ring(3.0, 0.0, fade(look.c.ring, 0.5));
    // Enter presses a focused control, as it does any `<button>`.
    cx.press_on_return();
    // Tab stops at every button, as in the React app. A click focuses one too,
    // but for WebKit on a Mac, where Return must still reach a waiting card.
    cx.web_focus();
    if cfg!(target_os = "macos") {
        cx.keyboard_focus_only();
    }
    cx.press_on_space_release();
    let cover = app.cover();
    let body = match app.stage {
        Some(((w, h), draw)) => Some(el().key("stage").size(w, h).child(draw(app))),
        None if cover == Some(Cover::Instead) => None,
        None => {
            let frame = page(app);
            // The same shape covered or not: a new parent would mount the app
            // afresh, and every list in it would lose its place.
            let frame = el().key("app").w_full().h_full().child(frame);
            Some(if cover.is_some() { frame.inert() } else { frame })
        }
    };
    // After the body, so what a part floats from here lands over what the screen
    // floats. Under a page none of it can be seen or pressed, so it is not drawn.
    // Under a veil it stays, or a dialog left open would start over once it lifts.
    let floats = cover <= Some(Cover::Veil);
    let mut over = if floats {
        app.draw_all(Place::Overlay)
    } else {
        Vec::new()
    };
    if cover.is_none() {
        over.extend(app.draw_all(Place::Top));
    }
    let (body, over) = match app.stage {
        Some(_) => (body.map(|stage| stage.children(over)), Vec::new()),
        None => (body, over),
    };
    // A menu, a dialog or a tooltip comes and goes on its own motion.
    let floated = |layer: Vec<El>| layer.into_iter().map(El::animated_changes);
    let layer = app.take_layer();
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
        // Before Rune would have it only take the focus out of a field. On a page a
        // field keeps its focus, and the window hears the key.
        .on_escape(|app: &mut App, tx: &mut Tx| {
            app.key(&rune::Key::Escape.into(), tx);
        });
    let confetti = ui_kit::confetti_layer(cx.is_reduced_motion());
    let page = if cover.is_none() || app.stage.is_some() {
        page.children(body)
            .children(over)
            .children(floated(layer))
            .child(confetti)
    } else {
        // Taken again: what the page floats was put up while it was being drawn.
        let covers = app.draw_covers();
        let under = floated(if floats { layer } else { Vec::new() });
        let top = if floats { app.draw_all(Place::Top) } else { Vec::new() };
        page.children(body)
            .children(over)
            .children(under)
            .children(covers)
            .children(top)
            .children(floated(app.take_layer()))
    };
    let page = page.children(field_menu::draw(app));
    let window = el()
        .key("window")
        .w_full()
        .h_full()
        // Rune fades and springs whatever a press changes. A page's own changes
        // land at once, and what does move says so (`ui_kit::moves`), on a curve of
        // its own: the spring is what a colour would fall back to.
        .instant_changes()
        .motion(Spring::NONE)
        .children(material)
        .child(dress)
        .child(page);
    let window = ui_kit::menus_close_on_blur(window, App::window_focus);
    if cover == Some(Cover::Instead) {
        return window;
    }
    app.parts.iter().fold(window, |window, part| part.hears(window, app))
}

#[cfg(test)]
mod tests {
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
    fn tab_reaches_a_button_and_return_presses_it() {
        let mut app = App::bare();
        app.stage = Some(((200.0, 100.0), |_| {
            let button = el().key("go").size(80.0, 30.0).role("button");
            button.on_press(|app: &mut App| app.nav.page = Page::Settings)
        }));
        let mut rt = Runtime::new(app, view, (200.0, 100.0), Env::new(true, 1.0));
        let press = |rt: &mut Runtime<App>, key| {
            let mods = Default::default();
            rt.key(rune::KeyEvent { key, mods });
            rt.frame(0.0);
        };
        rt.frame(0.0);
        press(&mut rt, rune::Key::Tab);
        assert!(
            rt.elements()
                .into_iter()
                .any(|e| e.focused && e.key.as_deref() == Some("go"))
        );
        press(&mut rt, rune::Key::Enter);
        assert!(rt.state.nav.page == Page::Settings);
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
        let write = |rt: &mut Runtime<App>, answer| {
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

    fn floating(app: &App) -> El {
        app.float(|layer| {
            let button = |key: &'static str| el().key(key).size(80.0, 30.0).role("button");
            let inner = app.tip("inner", button("inner"), ui_kit::Tip::new("Inside"));
            ui_kit::Dialog::new("ask", "Which?").child(inner).build(
                app.look(),
                layer,
                |_: &mut App, _: &mut rune::Tx| {},
            );
        });
        el()
    }

    #[test]
    fn a_tooltip_inside_a_dialog_lies_over_it() {
        let mut app = App::bare();
        app.stage = Some(((400.0, 300.0), floating));
        let mut rt = Runtime::new(app, view, (400.0, 300.0), Env::new(true, 1.0));
        (0..20).for_each(|_| {
            rt.frame(0.02);
        });
        let (x, y) = rt.find("inner").unwrap();
        rt.pointer_move(x, y);
        (0..20).for_each(|_| {
            rt.frame(0.02);
        });
        let keys: Vec<_> = rt.elements().into_iter().filter_map(|e| e.key).collect();
        let at = |key: &str| keys.iter().position(|k| k == key);
        assert!(at("inner/tip") > at("inner"), "{keys:?}");
    }

    struct Lists;
    impl Part for Lists {
        fn id(&self) -> &'static str {
            "lists"
        }
        fn draw(&self, place: Place, _: &App) -> Option<El> {
            let rows = |n| (0..n).map(|i| el().key(format!("row/{i}")).h(40.0));
            matches!(place, Place::Frame).then(|| {
                let list = col().key("list").w_full().h_full().scroll(rune::ScrollSpec::default());
                list.children(rows(100))
            })
        }
        fn cover(&self, app: &App) -> Option<Cover> {
            (app.nav.page == Page::Settings).then_some(Cover::Over)
        }
    }

    static HEARD: std::sync::Mutex<Vec<&str>> = std::sync::Mutex::new(Vec::new());

    struct Hears(&'static str, bool);
    impl Part for Hears {
        fn id(&self) -> &'static str {
            self.0
        }
        fn cover(&self, app: &App) -> Option<Cover> {
            (self.1 && app.nav.page == Page::Settings).then_some(Cover::Over)
        }
        fn key_first(&self, _: &rune::KeyEvent, _: &mut App, _: &mut rune::Tx) -> bool {
            HEARD.lock().unwrap().push(self.0);
            false
        }
    }

    #[test]
    fn only_a_cover_hears_keys_first() {
        static PARTS: &[&dyn Part] = &[&Hears("app", false), &Hears("page", true)];
        let mut rt = offscreen(App::with_parts(PARTS));
        for page in [Page::NewTask, Page::Settings] {
            rt.update(move |app, _| app.nav.page = page);
            rt.key(rune::KeyEvent {
                key: rune::Key::Escape,
                mods: Default::default(),
            });
            rt.frame(0.0);
        }
        assert_eq!(*HEARD.lock().unwrap(), ["app", "page", "page"]);
    }

    struct Floats(&'static str);
    impl Part for Floats {
        fn id(&self) -> &'static str {
            self.0
        }
        fn cover(&self, _: &App) -> Option<Cover> {
            Some(Cover::Over)
        }
        fn draw(&self, place: Place, app: &App) -> Option<El> {
            matches!(place, Place::Cover).then(|| {
                app.float(|layer| layer.push(el().key(format!("{}/dialog", self.0)).size(10.0, 10.0)));
                el().key(self.0).w_full().h_full()
            })
        }
    }

    #[test]
    fn only_the_top_page_floats_a_dialog() {
        static PARTS: &[&dyn Part] = &[&Floats("below"), &Floats("top")];
        let mut rt = offscreen(App::with_parts(PARTS));
        rt.frame(0.0);
        assert!(rt.find("below").is_some() && rt.find("top").is_some());
        assert!(rt.find("top/dialog").is_some());
        assert!(rt.find("below/dialog").is_none());
    }

    #[test]
    fn the_app_keeps_its_place_under_a_cover() {
        static PARTS: &[&dyn Part] = &[&Lists];
        let mut rt = offscreen(App::with_parts(PARTS));
        rt.frame(0.0);
        rt.wheel(100.0, 100.0, -200.0);
        rt.frame(1.0);
        let at = rt.scroll_offset_f64("list");
        assert_ne!(at, Some((0.0, 0.0)), "it scrolled");
        for page in [Page::Settings, Page::NewTask] {
            rt.update(|app, _| app.nav.page = page);
            rt.frame(1.0);
            assert_eq!(rt.scroll_offset_f64("list"), at);
        }
    }
}
