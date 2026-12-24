use rune::{Key, Mods, Runtime};
use ui_base::servers::LOCAL;
use ui_base::store::TermTab;
use ui_base::{Page, fixture, json, offscreen};

use super::*;

const ROW: &str = "working";

/// Takes Ctrl+W, as a shell does, and nothing else.
struct Deaf;

impl Engine for Deaf {
    fn feed(&mut self, _: &str, _: bool, parsed: Box<dyn FnOnce() + Send>) {
        parsed();
    }
    fn reset(&mut self) {}
    fn fit(&mut self, _: f32, _: f32) -> (u16, u16) {
        (24, 80)
    }
    fn key(&mut self, key: &KeyEvent, _: &mut Tx) -> bool {
        key.key == Key::Command('w') && key.mods.ctrl
    }
    fn draw(&self, _: &Colours, _: bool) -> El {
        el()
    }
}

/// A terminal on screen with the keyboard, and its tab.
fn open() -> (Runtime<App>, TermTab) {
    let mut app = App::with_parts(&[&Terminal]);
    use_engine(&mut app, |_| Box::new(Deaf));
    fixture::world(&mut app);
    app.nav.page = Page::Task;
    app.nav.session = Some(ROW.into());
    app.nav.view = View::Terminal;
    app.answers(&[
        ("terminal_open", json!({ "data": "", "end": 0, "exited": null })),
        ("terminal_close", Value::Null),
    ]);
    let tab = app.store.new_terminal(ROW, LOCAL, false, None);
    let opened = Action::Terminal(TermAct::Open(ROW.into(), tab.clone()));
    app.act(opened, &mut Tx::default());
    app.stage((800.0, 600.0), |app| {
        app.draw(Place::View(View::Terminal, ROW)).unwrap_or_else(el)
    });
    let mut window = offscreen(app);
    window.frame(0.0);
    window.pointer_down(400.0, 300.0);
    window.pointer_up(400.0, 300.0);
    window.frame(0.0);
    (window, tab)
}

fn press_close(window: &mut Runtime<App>, ctrl: bool) {
    let mods = Mods {
        cmd: true,
        ctrl,
        ..Mods::default()
    };
    window.key(KeyEvent {
        key: Key::Command('w'),
        mods,
    });
    window.frame(0.0);
}

/// Ctrl+W is the app's Close tab off a Mac, and the shell's delete-word.
#[test]
fn a_shell_has_its_own_keys_ahead_of_the_apps_shortcuts() {
    let (mut window, tab) = open();
    let focused = window.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert!(focused.is_some_and(|key| key.starts_with("terminal/")));
    press_close(&mut window, true);
    assert_eq!(window.state.store.terminals.lit(ROW).map(|t| &t.key), Some(&tab.key));
    // One the emulator has no use for is still the app's.
    press_close(&mut window, false);
    assert!(window.state.store.terminals.lit(ROW).is_none());
}
