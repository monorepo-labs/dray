//! The card and the section driven as a reader would, with a server that remembers.

use std::sync::{Arc, Mutex};

use part_assistants::{Assistants, account, section};
use rune::{El, Key, KeyEvent, Runtime, col};
use ui_base::{Action, App, Part, Place, Value, json};
use ui_settings_rows::with_heading;

/// What reached the server, in order.
type Log = Arc<Mutex<Vec<(String, Value)>>>;

/// Takes what the card asks of the rest of the app.
struct Rest;

#[derive(Default)]
struct Asked(Vec<Action>);

impl Part for Rest {
    fn id(&self) -> &'static str {
        "rest"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut rune::Tx) -> bool {
        app.part_mut::<Asked>().0.push(action.clone());
        true
    }
}

const COMMANDS: &[&str] = &[
    "account_state",
    "org_link_state",
    "mcp_assistants",
    "mcp_set_servers",
    "mcp_sign_out",
    "account_sign_out",
];

fn user(id: &str, name: &str) -> Value {
    json!({ "user": { "id": id, "name": name, "email": "ada@example.com" } })
}

/// The tab under what it puts beside its title.
fn tab(app: &App) -> El {
    let (tab, heading) = with_heading(|| app.draw(Place::SettingsTab("mcp")));
    col().w_full().children(heading.actions).children(tab)
}

struct Window {
    rt: Runtime<App>,
    log: Log,
    clock: f64,
}

impl Window {
    fn open() -> Window {
        let mut app = App::with_parts(&[&Assistants, &Rest]);
        app.store.connected();
        let log = Log::default();
        let held: Arc<Mutex<Value>> = Arc::new(Mutex::new(
            serde_json::from_str(include_str!("../fixtures/assistants.json")).expect("the fixture is JSON"),
        ));
        let (server, writes) = (held, log.clone());
        app.answer_with(COMMANDS, move |cmd, args| {
            let mut held = server.lock().expect("held");
            let write = |held: &mut Value, change: &dyn Fn(&mut Vec<Value>)| {
                writes.lock().expect("log").push((cmd.into(), args.clone()));
                change(held["assistants"].as_array_mut().expect("a list"));
                Ok(Value::Null)
            };
            match cmd {
                "account_state" => Ok(user("u1", "Ada Lovelace")),
                "org_link_state" => Ok(json!({ "linked": null })),
                "mcp_assistants" => Ok(held.clone()),
                "mcp_set_servers" => write(&mut held, &|all| {
                    let hit = all.iter_mut().filter(|a| a["id"] == args["id"]);
                    hit.for_each(|a| a["servers"] = args["servers"].clone());
                }),
                "mcp_sign_out" => write(&mut held, &|all| all.retain(|a| a["id"] != args["id"])),
                _ => write(&mut held, &|_| {}),
            }
        });
        app.stage((800.0, 700.0), |app| {
            col()
                .w_full()
                .children(app.draw(Place::SettingsAccount))
                .child(tab(app))
        });
        let mut window = Window {
            rt: ui_base::offscreen(app),
            log,
            clock: 0.0,
        };
        window.settle();
        window
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.clock += 1.0 / 30.0;
            self.rt.frame(self.clock);
        }
    }

    fn click(&mut self, key: &str) {
        assert!(self.shows(key), "{key} is not on screen");
        self.rt.click(key);
        self.settle();
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.find(key).is_some()
    }

    fn enter(&mut self) {
        self.rt.key(KeyEvent::from(Key::Enter));
        self.settle();
    }

    fn log(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.log.lock().expect("log"))
    }
}

fn set(id: &str, servers: Value) -> (String, Value) {
    ("mcp_set_servers".into(), json!({ "id": id, "servers": servers }))
}

#[test]
fn several_ticks_in_one_visit_each_reach_the_server() {
    let mut w = Window::open();
    w.click("assistant/a1/servers");
    // Any already, so only the two radios are there.
    assert!(!w.shows("assistant/a1/servers/menu/3"));
    w.click("assistant/a1/servers/menu/1");
    assert_eq!(w.log(), [set("a1", json!(["s1", "s2", "s3"]))]);
    w.click("assistant/a1/servers/menu/3");
    w.click("assistant/a1/servers/menu/4");
    w.click("assistant/a1/servers/menu/3");
    assert_eq!(
        w.log(),
        [
            set("a1", json!(["s2", "s3"])),
            set("a1", json!(["s3"])),
            set("a1", json!(["s3", "s1"])),
        ]
    );
    // Picked again, it changes nothing.
    w.click("assistant/a1/servers/menu/1");
    assert_eq!(w.log(), []);
    w.click("assistant/a1/servers/menu/0");
    assert_eq!(w.log(), [set("a1", json!("any"))]);
    w.rt.key(KeyEvent::from(Key::Escape));
    w.settle();
    assert!(!w.shows("assistant/a1/servers/menu/0"));
}

#[test]
fn signing_one_out_asks_first_with_cancel_leading() {
    let mut w = Window::open();
    w.click("assistant/a2/sign-out");
    // Enter pressed again out of habit lands on Cancel.
    w.enter();
    assert!(w.shows("assistant/a2/servers"));
    w.click("assistant/a2/sign-out");
    assert!(!w.shows("assistant/a2/servers"));
    w.click("assistant/a2/ask/cancel");
    assert!(w.shows("assistant/a2/servers"));
    assert_eq!(w.log(), []);
    w.click("assistant/a2/sign-out");
    w.click("assistant/a2/ask/confirm");
    assert_eq!(w.log(), [("mcp_sign_out".into(), json!({ "id": "a2" }))]);
    assert!(!w.shows("assistant/a2"));
    assert!(w.shows("assistant/a1"));
}

#[test]
fn a_page_left_with_a_menu_open_comes_back_without_it() {
    let mut w = Window::open();
    w.click("assistant/a2/sign-out");
    w.click("assistant/a1/servers");
    w.rt.update(|app, _| app.stage((800.0, 700.0), |_| col()));
    w.settle();
    w.rt.update(|app, _| assert_eq!(app.menu, None));
    w.rt.update(|app, _| app.stage((800.0, 700.0), tab));
    w.settle();
    assert!(w.shows("assistant/a2/sign-out"));
    assert!(!w.shows("assistant/a1/servers/menu/0"));
}

#[test]
fn signing_out_is_asked_then_tells_the_gate_and_the_server() {
    let mut w = Window::open();
    w.click("account/trigger");
    w.click("account/menu/2");
    w.enter();
    assert!(!w.shows("account/keep"));
    assert_eq!(w.log(), []);
    w.click("account/trigger");
    w.click("account/menu/2");
    w.click("account/sign-out");
    assert_eq!(w.log(), [("account_sign_out".into(), json!({}))]);
    assert!(!w.shows("account/sign-out"));
    w.rt.update(|app, _| assert_eq!(app.part_mut::<Asked>().0, [Action::SignedOut]));
}

#[test]
fn a_change_of_account_reads_its_own_assistants() {
    let mut w = Window::open();
    assert!(w.shows("assistants/connect"));
    w.rt.update(|app, tx| {
        app.answer_with(COMMANDS, |_, _| Ok(json!({ "user": null })));
        Assistants.event("account_changed", &Value::Null, app, tx);
    });
    w.settle();
    assert!(!w.shows("assistants/connect") && !w.shows("account/trigger"));
    // Signed out, the page is the way in rather than nothing.
    w.click("assistants/sign-in");
    w.rt.update(|app, _| assert_eq!(app.part_mut::<Asked>().0, [Action::SignIn]));
    w.rt.update(|app, tx| {
        app.answer_with(COMMANDS, |cmd, _| match cmd {
            "mcp_assistants" => Ok(json!({ "url": "", "assistants": [], "servers": [] })),
            _ => Ok(user("u2", "Grace")),
        });
        Assistants.event("account_changed", &Value::Null, app, tx);
    });
    w.settle();
    assert!(w.shows("assistants/copy-url") && w.shows("account/trigger"));
    assert!(!w.shows("assistants/sign-in"));
}

#[test]
fn the_window_coming_back_reads_the_list_again() {
    let mut w = Window::open();
    w.rt.update(|app, tx| {
        let none = json!({ "url": "https://mcp.drayhq.com", "assistants": [], "servers": [] });
        app.answers(&[("mcp_assistants", none)]);
        Assistants.focus(true, app, tx);
    });
    w.settle();
    // With none, the page is the dialog's own two ways in, and no button to it.
    assert!(w.shows("assistants/copy-url") && w.shows("assistants/copy-prompt"));
    assert!(!w.shows("assistants/connect") && !w.shows("assistant/a1"));
    // A site with no MCP service says so in the list's place.
    w.rt.update(|app, tx| {
        app.answer_with(COMMANDS, |_, _| Err(json!("not_found")));
        Assistants.focus(true, app, tx);
    });
    w.settle();
    assert!(!w.shows("assistants/connect") && !w.shows("assistants/sign-in"));
    assert!(w.shows("assistants/retry"));
}

#[test]
fn a_first_read_that_fails_says_why_and_reads_again() {
    let mut w = Window::open();
    let fail = |why: &'static str| {
        move |cmd: &str, _: &Value| match cmd {
            "mcp_assistants" => Err(json!(why)),
            _ => Ok(user("u2", "Grace")),
        }
    };
    let change = |w: &mut Window, why| {
        w.rt.update(|app, tx| {
            app.answer_with(COMMANDS, fail(why));
            Assistants.event("account_changed", &Value::Null, app, tx);
        });
        w.settle();
    };
    change(&mut w, "Couldn't reach drayhq.com");
    assert!(w.shows("assistants/retry") && !w.shows("assistants/connect"));
    w.rt.update(|app, _| {
        let none = json!({ "url": "", "assistants": [], "servers": [] });
        app.answers(&[("mcp_assistants", none)]);
    });
    w.click("assistants/retry");
    assert!(w.shows("assistants/copy-url") && !w.shows("assistants/retry"));
    // Turned away by the site, Sign in would do nothing until the account's own
    // read hears of it, so it is Retry until then.
    w.rt.update(|app, tx| {
        app.answer_with(COMMANDS, fail("signed_out"));
        Assistants.focus(true, app, tx);
    });
    w.settle();
    assert!(w.shows("assistants/retry") && !w.shows("assistants/sign-in"));
    w.rt.update(|app, _| app.answer_with(COMMANDS, |_, _| Ok(json!({ "user": null }))));
    w.click("assistants/retry");
    assert!(w.shows("assistants/sign-in") && !w.shows("assistants/retry"));
}

#[test]
fn an_account_that_cannot_be_read_says_why_and_reads_again() {
    let mut w = Window::open();
    w.rt.update(|app, tx| {
        app.answer_with(COMMANDS, |_, _| Err(json!("unknown command")));
        Assistants.event("account_changed", &Value::Null, app, tx);
    });
    w.settle();
    assert!(w.shows("assistants/retry") && !w.shows("assistants/sign-in"));
    w.rt.update(|app, _| {
        app.answer_with(COMMANDS, |cmd, _| match cmd {
            "mcp_assistants" => Ok(json!({ "url": "", "assistants": [], "servers": [] })),
            _ => Ok(user("u1", "Ada Lovelace")),
        });
    });
    w.click("assistants/retry");
    assert!(w.shows("assistants/copy-url") && !w.shows("assistants/retry"));
}

#[test]
fn connect_opens_and_closes() {
    let mut w = Window::open();
    w.click("assistants/connect");
    assert!(w.shows("assistants/copy-url") && w.shows("assistants/copy-prompt"));
    // It opens on no control, so Enter pressed out of habit does nothing.
    w.enter();
    assert!(w.shows("assistants/copy-url"));
    w.rt.update(|app, _| assert_eq!(app.part_mut::<section::State>().copied, None));
    w.rt.key(KeyEvent::from(Key::Escape));
    w.settle();
    assert!(!w.shows("assistants/copy-url"));
    w.rt.update(|app, _| {
        assert!(!app.part_mut::<section::State>().connecting);
        assert!(!app.part_mut::<account::State>().asking);
    });
}

#[test]
fn a_menu_opened_by_keys_lights_its_first_row_and_by_the_pointer_none() {
    let mut w = Window::open();
    w.rt.update(|_, tx| tx.focus("assistant/a2/servers", true));
    w.settle();
    w.enter();
    assert!(w.shows("assistant/a2/servers/menu/0"));
    w.enter();
    assert_eq!(w.log(), [set("a2", json!("any"))]);
    w.rt.key(KeyEvent::from(Key::Escape));
    w.settle();
    w.click("assistant/a1/servers");
    w.enter();
    assert_eq!(w.log(), []);
}

#[test]
fn a_row_that_went_away_comes_back_without_its_question_or_menu() {
    let mut w = Window::open();
    let read = |w: &mut Window, reply: Result<Value, Value>| {
        w.rt.update(|app, tx| {
            app.answer_with(&["mcp_assistants"], move |_, _| reply.clone());
            Assistants.focus(true, app, tx);
        });
        w.settle();
    };
    let held: Value = serde_json::from_str(include_str!("../fixtures/assistants.json")).expect("the fixture is JSON");
    w.click("assistant/a2/sign-out");
    w.click("assistant/a1/servers");
    read(&mut w, Err(json!("not_found")));
    assert!(!w.shows("assistant/a1"));
    read(&mut w, Ok(held));
    assert!(w.shows("assistant/a2/sign-out") && !w.shows("assistant/a1/servers/menu/0"));
}

#[test]
fn a_long_list_of_servers_scrolls_inside_the_window() {
    let mut w = Window::open();
    let servers: Vec<_> = (0..60)
        .map(|i| json!({ "id": format!("s{i}"), "name": format!("Box {i}"), "org": "Home" }))
        .collect();
    let one =
        json!({ "id": "a1", "name": "Claude", "access": "full", "servers": [], "usedAt": "2026-01-01T09:00:00Z" });
    w.rt.update(|app, tx| {
        app.answers(&[(
            "mcp_assistants",
            json!({ "url": "", "assistants": [one], "servers": servers }),
        )]);
        Assistants.focus(true, app, tx);
    });
    w.settle();
    w.click("assistant/a1/servers");
    // "Don't see a server?", under all of them.
    let last = |w: &Window| w.rt.find("assistant/a1/servers/menu/64").map(|(_, y)| y);
    assert!(last(&w).is_none_or(|y| y > 800.0));
    w.rt.key(KeyEvent::from(Key::End));
    w.settle();
    assert!(last(&w).is_some_and(|y| y < 800.0));
}

#[test]
fn one_press_moves_from_one_servers_menu_to_another_and_a_second_closes_it() {
    let mut w = Window::open();
    // Upwards: an open menu hangs over the buttons of the rows below it.
    w.click("assistant/a3/servers");
    w.click("assistant/a1/servers");
    assert!(!w.shows("assistant/a3/servers/menu/0"));
    assert!(w.shows("assistant/a1/servers/menu/0"));
    w.click("assistant/a1/servers");
    assert!(!w.shows("assistant/a1/servers/menu/0"));
    // A press anywhere else closes it and still does what it is for.
    w.click("assistant/a2/servers");
    w.click("assistant/a1/sign-out");
    assert!(!w.shows("assistant/a2/servers/menu/0"));
    assert!(w.shows("assistant/a1/ask/confirm"));
}

#[test]
fn an_account_that_went_away_comes_back_without_its_menu() {
    let mut w = Window::open();
    let read = |w: &mut Window, reply: Value| {
        w.rt.update(|app, tx| {
            app.answers(&[("account_state", reply)]);
            Assistants.event("account_changed", &Value::Null, app, tx);
        });
        w.settle();
    };
    w.click("account/trigger");
    assert!(w.shows("account/menu/2"));
    read(&mut w, json!({ "user": null }));
    assert!(!w.shows("account/trigger"));
    read(&mut w, user("u1", "Ada Lovelace"));
    assert!(w.shows("account/trigger") && !w.shows("account/menu/2"));
}
