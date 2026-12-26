//! Tells each server which of its chats the reader is looking at, so its phone
//! alerts for them hold back: the chat on screen is the alert (`presence.ts`).
//!
//! Looking = the window focused and touched in the last two minutes.
//!
//! On Linux it also says when this window was touched at all: the X idle clock
//! every server's rule goes by never hears a native Wayland window's input.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use rune::{App as Host, AppHandle, WindowPointerEvent, WindowPointerKind};
use serde_json::json;
use ui_base::dray_core::{apps::set_app_selection, presence};
use ui_base::{App, error_text, servers::LOCAL, store::time::now_millis};

use crate::State;

const IDLE_MS: i64 = 2 * 60_000;
/// Well inside the server's 60s lease, so a held chat never lapses mid-read.
const RENEW_MS: i64 = 20_000;
/// Renews the leases, and says "nothing" once the reader goes idle.
const TICK: Duration = Duration::from_secs(10);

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
    /// When the app's own server was last told the reader is here.
    here: Option<i64>,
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
    host.on_window_key(move |_| touched(&handle))
}

/// The pointer in this window. A window opening or moving under one at rest
/// hears of it too, which is nobody's hand.
pub fn pointed(event: &WindowPointerEvent, handle: &AppHandle<App>) {
    static AT: Mutex<Option<[f32; 2]>> = Mutex::new(None);
    let was = AT.lock().unwrap_or_else(|e| e.into_inner()).replace(event.pos());
    if by_hand(event.kind(), was, event.pos()) {
        touched(handle);
    }
}

fn by_hand(kind: WindowPointerKind, was: Option<[f32; 2]>, at: [f32; 2]) -> bool {
    kind != WindowPointerKind::Move || was.is_some_and(|was| was != at)
}

/// A key or the pointer in this window.
fn touched(handle: &AppHandle<App>) {
    let now = now_millis();
    let arrived = cfg!(target_os = "linux") && presence::touched();
    // Back after a while away, which is said at once rather than next tick.
    if now - TOUCHED.swap(now, Ordering::Relaxed) >= IDLE_MS || arrived {
        handle.update_if(|app, _| {
            report(app);
            false
        });
    }
}

/// Says what is on screen, where that moved: to the servers, and to the core,
/// for the island to open on.
pub fn show(app: &mut App) {
    let shown = match app.on_screen() {
        Some(_) => app.store.shown(),
        None => Vec::new(),
    };
    if app.part_mut::<State>().viewing.shown != shown {
        set_app_selection(shown.first().cloned());
        app.part_mut::<State>().viewing.shown = shown;
        report(app);
    }
}

pub fn reconnected(app: &mut App, server: &str) {
    let viewing = &mut app.part_mut::<State>().viewing;
    viewing.said.remove(server);
    if server == LOCAL {
        viewing.here = None;
    }
    report(app);
}

/// Whether the app's own server is due word of `here`: it moved, or its lease is up.
fn here_due(said: Option<i64>, here: bool, now: i64) -> bool {
    match said {
        None => here,
        Some(at) => !here || now - at >= RENEW_MS,
    }
}

/// Tells every server due.
pub fn report(app: &mut App) {
    let now = now_millis();
    // Never on a Mac or Windows, where nothing is recorded.
    let here = presence::touched_lately();
    let looking = app.window.get().focused && now - TOUCHED.load(Ordering::Relaxed) < IDLE_MS;
    let said = &mut app.part_mut::<State>().viewing.here;
    // The other servers hear it from the core's `presence`.
    if here_due(*said, here, now) {
        *said = here.then_some(now);
        // Said again within the lease, so one lost to a dropped link is made good.
        app.call_to(Some(LOCAL), "set_present", json!({ "present": here }), |_, _, _| {});
    }
    let wire = app.wire().clone();
    let held = &mut app.part_mut::<State>().viewing;
    let out = due(&held.shown, looking, |id| wire.server_of_session(id), &held.said, now);
    for (server, sessions) in out {
        let said = &mut app.part_mut::<State>().viewing.said;
        if sessions.is_empty() {
            said.remove(&server);
        } else {
            let sessions = sessions.clone();
            said.insert(server.clone(), Said { sessions, at: now });
        }
        let (to, args) = (server.clone(), json!({ "sessions": sessions }));
        app.call_to(Some(&to), "set_viewing", args, move |app, reply, _| {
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
    use ui_base::{Page, fixture};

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
    fn a_pointer_at_rest_is_no_hand() {
        let (here, there) = ([10.0, 10.0], [11.0, 10.0]);
        assert!(
            !by_hand(WindowPointerKind::Move, None, here),
            "the window opened under it"
        );
        assert!(!by_hand(WindowPointerKind::Move, Some(here), here));
        assert!(by_hand(WindowPointerKind::Move, Some(here), there));
        assert!(by_hand(WindowPointerKind::Scroll, Some(here), here));
    }

    #[test]
    fn says_the_reader_is_here_until_two_minutes_without_a_touch() {
        assert!(!here_due(None, false, 0), "nothing to let go of");
        assert!(here_due(None, true, 0));
        assert!(!here_due(Some(0), true, RENEW_MS - 1));
        assert!(here_due(Some(0), true, RENEW_MS), "the lease is due");
        assert!(here_due(Some(0), false, 1), "let go at once");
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
        assert_eq!(app.on_screen(), Some("idle"));
        app.nav.page = Page::Settings;
        assert_eq!(app.on_screen(), Some("idle"));
        app.nav.page = Page::NewTask;
        assert_eq!(app.on_screen(), None);
    }
}
