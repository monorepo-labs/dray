//! The menus drawn and pressed on, in a window with no screen.

use rune::{Key, KeyEvent, Mods, Runtime, Tx};
use ui_base::{App, Page, Part, Place, Start, Value, composer_field, fixture as world, json};

use super::{BOT, at, rows, seen};
use crate::{Mentions, menu};

#[path = "../../fixtures/composer.rs"]
mod composer;

struct Window {
    rt: Runtime<App>,
    t: f64,
}

/// A shortcut's owner listed ahead of the menus, which wants every ⌘⏎.
struct Queue;

#[derive(Default)]
struct Took(usize);

impl Part for Queue {
    fn id(&self) -> &'static str {
        "queue"
    }

    fn key(&self, key: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
        let took = key.key == Key::Enter && key.mods.cmd;
        app.part_mut::<Took>().0 += usize::from(took);
        took
    }
}

/// `prompt` typed into a composer near the foot of a window, and focused.
fn window(session: &str, cwd: &str, prompt: &str, more: &[(&str, Value)]) -> Window {
    let mut app = App::with_parts(&[&Queue, &Mentions, &composer::Composer]);
    super::answer(&mut app, more);
    world::world(&mut app);
    Mentions.connected(&mut app);
    composer::type_in(&mut app, Some(session), cwd, prompt);
    app.stage((800.0, 600.0), |app| {
        let composer = app.draw(Place::Composer(app.nav.session.as_deref()));
        rune::col().w_full().h_full().justify_end().children(composer)
    });
    let mut window = Window {
        rt: ui_base::offscreen(app),
        t: 0.0,
    };
    window.draw();
    window.click(&composer_field(Some(session)));
    // The click moved the caret into the text; put it back at the end.
    window.key(Key::End, Mods::NONE);
    window
}

impl Window {
    /// Frames enough for a scroll or a slide to come to rest.
    fn draw(&mut self) {
        for _ in 0..60 {
            self.rt.frame(self.t);
            self.t += 1.0 / 60.0;
        }
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        let all = self.rt.elements();
        all.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect)
    }

    fn middle(&self, key: &str) -> (f32, f32) {
        let [x, y, w, h] = self.rect(key).unwrap_or_else(|| panic!("no {key} on screen"));
        (x + w / 2.0, y + h / 2.0)
    }

    fn hover(&mut self, key: &str) {
        let (x, y) = self.middle(key);
        self.rt.pointer_move(x, y);
        self.draw();
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.middle(key);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    fn focused(&self) -> Option<String> {
        self.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
    }

    fn prompt(&self, session: &str) -> String {
        super::text(&self.rt.state, &at(session)).0
    }

    fn lit(&self, session: &str) -> usize {
        seen(&self.rt.state, &at(session)).expect("a menu").1
    }
}

fn files() -> Value {
    let file = |i: usize| json!({ "path": format!("f{i}.rs"), "name": format!("f{i}.rs"), "dir": "" });
    (0..12).map(file).collect()
}

#[test]
fn only_a_pointer_that_moved_lights_a_row() {
    let mut w = window("idle", world::DRAY, "/", &[]);
    let row = |i| menu::row_key(&at("idle"), i);
    w.hover(&row(1));
    assert_eq!(w.lit("idle"), 1);
    w.key(Key::Down, Mods::NONE);
    assert_eq!(w.lit("idle"), 2);
    // What a list sliding under a still pointer is told as.
    w.hover(&row(1));
    assert_eq!(w.lit("idle"), 2);
    w.hover(&row(0));
    assert_eq!(w.lit("idle"), 0);
}

#[test]
fn a_click_picks_and_the_prompt_keeps_the_focus() {
    let mut w = window("idle", world::DRAY, "/", &[]);
    assert_eq!(w.focused().as_deref(), Some("composer-idle"));
    let second = rows(&w.rt.state, &at("idle"))[1].clone();
    w.click(&menu::row_key(&at("idle"), 1));
    assert_eq!(w.prompt("idle"), format!("/{second} "));
    assert_eq!(w.focused().as_deref(), Some("composer-idle"));
    assert!(seen(&w.rt.state, &at("idle")).is_none());
}

#[test]
fn the_keys_reach_the_menu_before_the_prompt() {
    let mut w = window("idle", world::DRAY, "/", &[]);
    w.key(Key::Down, Mods::NONE);
    assert_eq!(w.lit("idle"), 1);
    let second = rows(&w.rt.state, &at("idle"))[1].clone();
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.prompt("idle"), format!("/{second} "));
}

#[test]
fn escape_shuts_the_menu_until_another_one_starts() {
    let mut w = window("idle", world::DRAY, "/", &[]);
    w.key(Key::Escape, Mods::NONE);
    assert!(w.rect(&menu::list_key(&at("idle"))).is_none());
    assert_eq!(w.prompt("idle"), "/");
}

#[test]
fn a_row_below_the_edge_is_brought_into_the_list() {
    let mut w = window("idle", world::DRAY, "see @", &[("search_files", files())]);
    let list = w.rect(&menu::list_key(&at("idle"))).unwrap();
    let inside = |w: &Window, i: usize| {
        let row = w.rect(&menu::row_key(&at("idle"), i)).unwrap();
        row[1] >= list[1] + 3.5 && row[1] + row[3] <= list[1] + list[3] - 3.5
    };
    assert!(!inside(&w, 11));
    w.key(Key::Up, Mods::NONE);
    assert_eq!(w.lit("idle"), 11);
    assert!(inside(&w, 11), "with the list's own inset still showing");
    w.key(Key::Down, Mods::NONE);
    assert!(inside(&w, 0));
}

#[test]
fn the_switch_and_its_chord_change_the_list_and_keep_the_focus() {
    let mut w = window("idle", world::DRAY, "fix #", &[]);
    assert_eq!(rows(&w.rt.state, &at("idle")), ["DRA-1", "DRA-2"]);
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    w.key(Key::Tab, shift);
    assert_eq!(rows(&w.rt.state, &at("idle")), ["monorepo-labs/dray#12"]);
    assert_eq!(w.focused().as_deref(), Some("composer-idle"));
    w.click(&format!("{}/kind/0", menu::list_key(&at("idle"))));
    assert_eq!(rows(&w.rt.state, &at("idle")), ["DRA-1", "DRA-2"]);
    assert_eq!(w.focused().as_deref(), Some("composer-idle"));
}

#[test]
fn an_issue_menu_has_its_keys_ahead_of_a_shortcut_only_from_the_prompt() {
    let command = Mods {
        cmd: true,
        ..Mods::NONE
    };
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    let took = |w: &Window| w.rt.state.part::<Took>().map_or(0, |t| t.0);
    let mut w = window("idle", world::DRAY, "fix #", &[]);
    w.key(Key::Enter, command);
    assert_eq!((w.prompt("idle").as_str(), took(&w)), ("fix #DRA-1 One #", 0));

    // From anywhere else ⇧Tab goes back a control, here to the prompt.
    let leave = |w: &mut Window| {
        w.rt.update(|_, tx| tx.blur());
        w.draw();
        assert_eq!(w.focused(), None);
    };
    leave(&mut w);
    w.key(Key::Tab, shift);
    assert_eq!(rows(&w.rt.state, &at("idle")), ["DRA-1", "DRA-2"]);
    assert_eq!(w.focused().as_deref(), Some("composer-idle"));
    leave(&mut w);
    w.key(Key::Enter, command);
    assert_eq!((w.prompt("idle").as_str(), took(&w)), ("fix #DRA-1 One #", 1));
}

#[test]
fn an_open_drafts_issue_menu_has_the_same_keys() {
    let mut w = window("draft:d", world::DRAY, "fix #", &[]);
    w.rt.update(|app, _| {
        app.nav.page = Page::NewTask;
        app.part_mut::<Start>().draft = Some("d".into());
    });
    w.draw();
    w.key(
        Key::Enter,
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    assert_eq!(w.prompt("draft:d"), "fix #DRA-1 One #");
}

#[test]
fn a_new_tasks_page_grows_with_its_list_and_a_bots_first_chat_opens_it_above() {
    let mut w = window("draft:d", world::DRAY, "fix #", &[]);
    w.rt.update(|app, _| {
        app.nav.page = Page::NewTask;
        app.part_mut::<Start>().draft = Some("d".into());
        app.stage((800.0, 600.0), |app| {
            let composer = app.draw(Place::Composer(app.nav.session.as_deref()));
            rune::col()
                .w_full()
                .h_full()
                .justify_center()
                .child(rune::col().key("page").children(composer))
        });
    });
    w.draw();
    let list = menu::list_key(&at("draft:d"));
    let foot = |w: &Window, key: &str| w.rect(key).map(|[_, y, _, h]| y + h).expect("drawn");
    assert!(foot(&w, "page") >= foot(&w, &list), "the list is part of the page");

    w.rt.update(|app, _| {
        let mut bot = app.store.bots[0].clone();
        bot.greeting = vec!["Hi".into()];
        app.nav.new_bot = Some(bot.id.clone());
        app.store.bots[0] = bot;
    });
    w.draw();
    let field = w.rect(&composer_field(Some("draft:d"))).expect("drawn");
    assert!(foot(&w, &list) < field[1], "over the composer");
}

#[test]
fn a_bots_repository_menu_opens_picks_and_shuts_before_the_list() {
    let mut w = window("bot-chat", BOT, "merge #", &[]);
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    w.key(Key::Tab, shift);
    let open = |w: &Window| w.rect("mentions/repo-menu").is_some();
    w.click("mentions/repo");
    assert!(open(&w));
    assert_eq!(w.focused().as_deref(), Some("composer-bot-chat"));
    w.key(Key::Escape, Mods::NONE);
    assert!(!open(&w));
    assert!(
        w.rect(&menu::list_key(&at("bot-chat"))).is_some(),
        "the list is still up"
    );
    w.click("mentions/repo");
    w.click("mentions/repo/1");
    assert!(!open(&w));
    assert_eq!(
        w.rt.state.prefs.get("ade.botMentionRepo"),
        Some(&json!({ BOT: "ada/site" }))
    );
}
