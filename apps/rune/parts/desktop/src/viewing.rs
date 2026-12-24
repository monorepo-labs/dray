//! Tells each server which of its chats the reader is looking at, so its phone
//! alerts for them hold back: the chat on screen is the alert (`presence.ts`).
//!
//! Looking = the window focused and touched in the last two minutes.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use rune::App as Host;
use serde_json::json;
use ui_base::dray_core::apps::set_app_selection;
use ui_base::{App, Page, error_text, store::time::now_millis};

use crate::State;

const IDLE_MS: i64 = 2 * 60_000;
/// Well inside the server's 60s lease, so a held chat never lapses mid-read.
const RENEW_MS: i64 = 20_000;
/// Renews the leases, and says "nothing" once the reader goes idle.
const TICK: Duration = Duration::from_secs(10);

/// The one server there is until the wire holds more.
const LOCAL: &str = "local";

/// What was last said to a server, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    sessions: Vec<String>,
    at: i64,
}

#[derive(Default)]
pub struct Viewing {
    shown: Vec<String>,
    said: HashMap<String, Said>,
}

/// The last key or pointer event in this window.
static TOUCHED: AtomicI64 = AtomicI64::new(0);

/// The sessions to say to each server now, given what is on screen and what
/// each was last told. A server is told again when its list changed or its
/// lease is due, and nothing at all while nothing is held.
fn due(
    shown: &[String],
    looking: bool,
    server_of: impl Fn(&str) -> String,
    said: &HashMap<String, Said>,
    now: i64,
) -> HashMap<String, Vec<String>> {
    let mut want: HashMap<String, Vec<String>> = HashMap::new();
    if looking {
        for id in shown {
            want.entry(server_of(id)).or_default().push(id.clone());
        }
    }
    let servers: HashSet<String> = said.keys().chain(want.keys()).cloned().collect();
    servers
        .into_iter()
        .filter_map(|server| {
            let sessions = want.remove(&server).unwrap_or_default();
            let told = match said.get(&server) {
                None => sessions.is_empty(),
                Some(last) => last.sessions == sessions && now - last.at < RENEW_MS,
            };
            (!told).then_some((server, sessions))
        })
        .collect()
}

/// Listens for touches, and starts the clock that renews.
pub fn watch(host: Host<App>, app: &mut App) -> Host<App> {
    TOUCHED.store(now_millis(), Ordering::Relaxed);
    let Some(handle) = app.handle() else { return host };
    let clock = handle.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TICK);
            clock.update_if(|app, _| {
                report(app);
                false
            });
        }
    });
    let hear = |handle: rune::AppHandle<App>| {
        move || {
            let now = now_millis();
            // Back after a while away, which is said at once rather than next tick.
            if now - TOUCHED.swap(now, Ordering::Relaxed) >= IDLE_MS {
                handle.update_if(|app, _| {
                    report(app);
                    false
                });
            }
        }
    };
    let (key, pointer) = (hear(handle.clone()), hear(handle));
    host.on_window_key(move |_| key()).on_window_pointer(move |_| pointer())
}

/// The chat selected, which stays so under Settings and the issues and pulls pages.
pub fn selected(app: &App) -> Option<&str> {
    let none = matches!(app.nav.page, Page::NewTask | Page::NewBot);
    app.nav.session.as_deref().filter(|_| !none)
}

/// Says what is on screen, where that moved: to the servers, and to the core,
/// for the island to open on.
pub fn show(app: &mut App) {
    let shown: Vec<String> = selected(app).map(str::to_string).into_iter().collect();
    if app.part_mut::<State>().viewing.shown != shown {
        set_app_selection(shown.first().cloned());
        app.part_mut::<State>().viewing.shown = shown;
        report(app);
    }
}

/// A server's new connection holds nothing the old one said.
pub fn reconnected(app: &mut App) {
    app.part_mut::<State>().viewing.said.remove(LOCAL);
    report(app);
}

/// Tells every server due.
pub fn report(app: &mut App) {
    let now = now_millis();
    let looking = app.window.get().focused && now - TOUCHED.load(Ordering::Relaxed) < IDLE_MS;
    let held = &mut app.part_mut::<State>().viewing;
    let out = due(&held.shown, looking, |_| LOCAL.into(), &held.said, now);
    for (server, sessions) in out {
        let said = &mut app.part_mut::<State>().viewing.said;
        if sessions.is_empty() {
            said.remove(&server);
        } else {
            let sessions = sessions.clone();
            said.insert(server.clone(), Said { sessions, at: now });
        }
        app.call("set_viewing", json!({ "sessions": sessions }), move |app, reply, _| {
            // An older server holds nothing. Anything else, a link down most
            // likely, is said again next tick rather than at the renewal.
            let Err(e) = reply else { return };
            let said = &mut app.part_mut::<State>().viewing.said;
            if !error_text(&e).contains("unknown command") && said.get(&server).is_some_and(|s| s.at == now) {
                said.remove(&server);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Desktop;
    use ui_base::fixture;

    fn server_of(id: &str) -> String {
        if id.starts_with("vps-") { "vps" } else { "local" }.into()
    }

    fn list(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn told() -> HashMap<String, Said> {
        let said = Said {
            sessions: list(&["vps-a"]),
            at: 0,
        };
        HashMap::from([("vps".to_string(), said)])
    }

    #[test]
    fn tells_each_server_only_its_own_chats() {
        let out = due(&list(&["vps-a", "b", "vps-c"]), true, server_of, &HashMap::new(), 0);
        let want = [("vps", list(&["vps-a", "vps-c"])), ("local", list(&["b"]))];
        assert_eq!(out, want.map(|(k, v)| (k.to_string(), v)).into());
    }

    #[test]
    fn says_nothing_new_until_the_lease_is_due() {
        assert!(due(&list(&["vps-a"]), true, server_of, &told(), RENEW_MS - 1).is_empty());
        assert_eq!(
            due(&list(&["vps-a"]), true, server_of, &told(), RENEW_MS)["vps"],
            ["vps-a"]
        );
    }

    #[test]
    fn lets_go_at_once_when_the_reader_looks_away() {
        assert!(due(&list(&["vps-a"]), false, server_of, &told(), 1)["vps"].is_empty());
        assert!(due(&list(&["b"]), true, server_of, &told(), 1)["vps"].is_empty());
    }

    #[test]
    fn tells_a_server_holding_nothing_nothing() {
        assert!(due(&list(&["vps-a"]), false, server_of, &HashMap::new(), 0).is_empty());
    }

    #[test]
    fn the_selected_chat_is_shown_under_a_page_and_not_on_a_new_task() {
        let mut app = App::with_parts(&[&Desktop]);
        fixture::world(&mut app);
        app.open("idle");
        assert_eq!(selected(&app), Some("idle"));
        app.nav.page = Page::Settings;
        assert_eq!(selected(&app), Some("idle"));
        app.nav.page = Page::NewTask;
        assert_eq!(selected(&app), None);
    }
}
