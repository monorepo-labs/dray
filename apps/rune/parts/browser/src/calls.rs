//! What the browser asks for: of the engine (`browser_*`, `chromium_*`), of the
//! session's server (dev servers, sharing), and of the rest of the app.
//!
//! The engine answers the same commands, and raises the same events, as the
//! Tauri app's does. Until it lands they fail as an unknown command, and a link
//! goes to the system's browser.

use std::cmp::Reverse;
use std::rc::Rc;
use std::time::Duration;

use rune::{El, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::dray_core::projects::Project;
use ui_base::store::Store;
use ui_base::store::crew::{self, Heard};
use ui_base::store::place::attach_remote;
use ui_base::store::time::{millis, now_millis};
use ui_base::{Action, App, NewTaskBrowser, Page, Start, View, error_text};

use crate::address::{self, Visit};
use crate::web::{Ask, Device, Machine, Pane, ParkedPage, Servers, Stopped, Tab, Viewport, Web, tabs_from};

/// Where the reader's own sizes are kept.
const DEVICES: &str = "ade.browserDevices";
/// A bot's browser reads at most this many tasks' servers, newest first: each
/// read is a `ps` and two `lsof`s on the task's machine.
const TASK_READS: usize = 12;
const POLL: Duration = Duration::from_secs(5);

pub fn web(app: &mut App) -> &mut Web {
    app.part_mut::<Web>()
}

/// Now, to the millisecond. A snapshot's is fixed.
pub fn now(app: &App) -> i64 {
    if app.handle().is_some() { now_millis() } else { app.now }
}

/// The session whose browser `session` uses. A bot's chat is several sessions
/// once its agent is switched, and its pages live on the oldest.
pub fn browser_of(app: &App, session: &str) -> String {
    let store = &app.store;
    let bot = store.session(session).and_then(|s| store.bot_at(&s.cwd));
    let chat = bot.and_then(|bot| {
        store
            .sessions
            .iter()
            .filter(|i| !i.archived && i.routine_run.is_none())
            .filter(|i| store.bot_at(&i.cwd).is_some_and(|b| b.id == bot.id))
            .min_by_key(|i| millis(&i.created))
    });
    chat.map_or_else(|| session.into(), |i| i.session_id.clone())
}

/// The New task page is up, and not a bot's welcome in its place.
pub fn on_new_task(app: &App) -> bool {
    app.nav.page == Page::NewTask && app.welcome_bot().is_none()
}

/// The browser on screen, with whether it is the New task page's.
pub fn on_screen(app: &App) -> Option<Pane> {
    let session = match app.nav.page {
        Page::Task if app.nav.view == View::Browser => browser_of(app, app.nav.session.as_deref()?),
        Page::NewTask if on_new_task(app) => {
            let own = app.part::<NewTaskBrowser>().filter(|b| b.lit)?;
            own.id().to_string()
        }
        _ => return None,
    };
    Some(Pane { session, tab: None })
}

/// The browser the titlebar's row lists, on screen or not.
pub fn row_browser(app: &App) -> Option<String> {
    match app.nav.page {
        Page::Task => Some(browser_of(app, app.nav.session.as_deref()?)),
        Page::NewTask if on_new_task(app) => app.part::<NewTaskBrowser>().map(|b| b.id().to_string()),
        _ => None,
    }
}

/// Puts the browser on screen in place of whatever the row shows.
pub fn show(app: &mut App, tx: &mut Tx) {
    if on_new_task(app) {
        app.part_mut::<NewTaskBrowser>().lit = true;
    } else {
        app.act(Action::Show(View::Browser), tx);
    }
}

/// Reads a session's tabs, once. The events keep them after that.
pub fn fetch_tabs(app: &mut App, session: &str) {
    if !web(app).fetched.insert(session.into()) {
        return;
    }
    let id = session.to_string();
    app.call("browser_tabs", json!({ "sessionId": session }), move |app, reply, _| {
        let now = now(app);
        match reply {
            Ok(tabs) => web(app).know(&id, tabs_from(&tabs), now),
            Err(_) => drop(web(app).fetched.remove(&id)),
        }
    });
}

/// Loads `url`, in a tab of its own or in the pane's. `blank` is the blank tab
/// it was typed into, which the page replaces when it arrives.
pub fn open(
    app: &mut App,
    pane: &Pane,
    url: &str,
    new_tab: bool,
    blank: Option<u32>,
    then: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    let mut args = json!({ "sessionId": pane.session, "url": url, "newTab": new_tab && pane.tab.is_none() });
    if let Some(tab) = pane.tab {
        args["tab"] = tab.into();
        web(app).errors.remove(&pane.session);
    } else {
        web(app).opens(&pane.session, url, new_tab, blank);
    }
    let (session, url) = (pane.session.clone(), url.to_string());
    app.call("browser_open", args, move |app, reply, tx| {
        let done = reply.map(drop).map_err(|e| error_text(&e));
        if let Err(e) = &done {
            web(app).open_failed(&session, &url, blank, e.clone());
        }
        then(app, done, tx);
    });
}

/// [`open`], counted as a page the reader opened.
pub fn visit(app: &mut App, pane: &Pane, url: &str, new_tab: bool, blank: Option<u32>) {
    let opened = url.to_string();
    open(app, pane, url, new_tab, blank, move |app, done, _| {
        if done.is_ok() {
            count(app, &opened);
        }
    });
}

/// Counts a page the reader opened by its kind alone, never its address.
pub fn count(app: &mut App, url: &str) {
    if let Some(target) = address::target(url) {
        let args = json!({ "feature": "browser_open", "target": target });
        app.call("track_feature", args, |_, _, _| {});
    }
}

/// `back`, `forward`, `reload`, `hard_reload` or `stop`.
pub fn navigate(app: &mut App, pane: &Pane, action: &str) {
    let mut args = json!({ "sessionId": pane.session, "action": action });
    if let Some(tab) = pane.tab {
        args["tab"] = tab.into();
    }
    app.call("browser_nav", args, quiet);
}

pub fn dev_tools(app: &mut App, pane: &Pane) {
    let mut args = json!({ "sessionId": pane.session });
    if let Some(tab) = pane.tab {
        args["tab"] = tab.into();
    }
    app.call("browser_devtools", args, quiet);
}

fn quiet(_: &mut App, reply: ui_base::Reply, _: &mut Tx) {
    if let Err(e) = reply {
        log::debug!("browser: {}", error_text(&e));
    }
}

/// Opens the system's own browser.
pub fn outside(tx: &mut Tx, url: &str) {
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open a link: {e:?}");
    }
}

pub fn activate(app: &mut App, session: &str, id: i64) {
    web(app).leave_blanks(session);
    if web(app).page(session, id).is_some_and(|t| !t.active) {
        web(app).activate(session, id);
        app.call("browser_activate", json!({ "sessionId": session, "id": id }), quiet);
    }
}

/// Moves a tab to place `to` among its session's pages.
pub fn move_tab(app: &mut App, session: &str, id: i64, to: usize) {
    let of = session.to_string();
    let args = json!({ "sessionId": session, "id": id, "to": to });
    app.call("browser_move", args, move |app, reply, _| {
        if let Ok(order) = reply {
            web(app).reorder(&of, &tabs_from(&order));
        }
    });
}

/// Closes a page, telling the row so it can be brought back. Never one being recorded.
pub fn close_page(app: &mut App, session: &str, id: i64, tx: &mut Tx) {
    if web(app).recorded(session).is_some_and(|(tab, _)| tab == id) {
        return;
    }
    let page = web(app).page(session, id).filter(|t| !t.url.is_empty()).map(parked);
    let key = format!("page:{id}");
    closed(app, session, key, page, tx);
    app.call("browser_close", json!({ "sessionId": session, "id": id }), quiet);
}

fn closed(app: &mut App, session: &str, key: String, page: Option<ParkedPage>, tx: &mut Tx) {
    web(app).keep_closed(session, &key, page);
    let session = session.to_string();
    app.act(Action::TabClosed { session, key }, tx);
}

/// Puts a tab the reader closed back in the row, without showing it.
pub fn reopen(app: &mut App, session: &str, key: &str) {
    web(app).reopen(session, key);
}

fn parked(tab: &Tab) -> ParkedPage {
    ParkedPage {
        url: tab.url.clone(),
        title: tab.title.clone(),
        favicon: tab.favicon.clone(),
    }
}

/// `remember` is off for a blank turned into another view: it was never closed.
pub fn close_blank(app: &mut App, session: &str, id: u32, remember: bool, tx: &mut Tx) {
    let page = web(app).close_blank(session, id);
    if remember {
        closed(app, session, format!("blank:{id}"), page, tx);
    }
    leave_if_empty(app, session, tx);
}

/// Shows a blank tab. Picking a parked page is what loads it, into the blank it sits in.
pub fn pick_blank(app: &mut App, session: &str, id: u32, tx: &mut Tx) {
    let typing = web(app).blanks(session).active.is_some();
    if let Some(page) = web(app).pick_blank(session, id) {
        let pane = Pane {
            session: session.into(),
            tab: None,
        };
        open(app, &pane, &page.url, true, Some(id), |_, _, _| {});
    }
    // From one new tab to another the field is the same, and takes nothing.
    if !typing {
        focus_address(app, session, tx);
    }
}

pub fn new_tab(app: &mut App, session: &str, tx: &mut Tx) {
    web(app).new_blank(session);
    show(app, tx);
    focus_address(app, session, tx);
}

/// A new tab is for typing into.
pub fn focus_address(app: &App, session: &str, tx: &mut Tx) {
    let pane = Pane {
        session: session.into(),
        tab: None,
    };
    let waiting = app.part::<Web>().is_some_and(|w| w.blanks(session).active.is_some());
    if waiting {
        tx.focus_when_shown(crate::chrome::address_key(&pane), false);
    }
}

/// Gives the address the keyboard as a new tab comes on screen, by whatever
/// route. From one new tab to another it stays where it is.
pub fn typing(w: &Web, session: &str) -> El {
    let (on, of) = (w.blanks(session).active.is_some(), session.to_string());
    crate::start::unseen(format!("typing/{on}")).on_mount(move |app: &mut App, tx: &mut Tx| {
        if std::mem::replace(&mut web(app).typing, on) != on {
            focus_address(app, &of, tx);
        }
    })
}

/// ⌘W: a blank on screen is dropped, a page is closed.
pub fn close_shown(app: &mut App, session: &str, tx: &mut Tx) {
    if let Some(id) = web(app).blanks(session).active {
        // The New task page's row keeps nothing to bring back.
        let remember = app.nav.page == Page::Task;
        return close_blank(app, session, id, remember, tx);
    }
    if let Some(id) = web(app).active(session).map(|t| t.id) {
        close_page(app, session, id, tx);
    }
}

/// The last page gone takes the browser off screen, to a new tab still in the
/// row, else back to the chat or the new task. Which tab sat beside the page is
/// the row's to know.
pub fn leave_if_empty(app: &mut App, session: &str, tx: &mut Tx) {
    if on_screen(app).is_none_or(|p| p.session != session) {
        return;
    }
    let w = web(app);
    let reading = w.fetched.contains(session);
    if w.blanks(session).active.is_some() || w.tabs.get(session).map_or(reading, |t| !t.is_empty()) {
        return;
    }
    if on_new_task(app) {
        app.part_mut::<NewTaskBrowser>().lit = false;
    } else if let Some(&last) = web(app).blanks(session).ids.last() {
        pick_blank(app, session, last, tx);
    } else {
        app.act(Action::Show(View::Chat), tx);
    }
}

/// `url` as this machine can reach it. The browser is here, so a remote
/// session's loopback address names a port on its machine, reached through one
/// forwarded; anything else stays as it is.
pub fn reach(
    app: &mut App,
    session: Option<&str>,
    url: &str,
    then: impl FnOnce(&mut App, Result<String, String>, &mut Tx) + Send + 'static,
    tx: &mut Tx,
) {
    let Some((mut at, port)) = address::loopback(url) else {
        return then(app, Ok(url.into()), tx);
    };
    let owner = session.map(String::from);
    let machine = owner.as_ref().and_then(|s| web(app).machines.get(s).cloned());
    let Some(Machine { id, .. }) = machine else {
        if let Some(owner) = owner {
            web(app).serves(port, &owner, port, false);
        }
        return then(app, Ok(url.into()), tx);
    };
    let args = json!({ "server": id, "port": port });
    app.call("forward_port", args, move |app, reply, tx| {
        let local = reply
            .map_err(|e| error_text(&e))
            .and_then(|p| u16::deserialize(&p).map_err(|e| e.to_string()));
        let reached = local.map(|local| {
            if let Some(owner) = &owner {
                web(app).serves(local, owner, port, true);
            }
            let _ = at.set_host(Some("localhost"));
            let _ = at.set_port(Some(local));
            at.to_string()
        });
        then(app, reached, tx);
    });
}

/// A link in the app: a new tab in the task's browser, which is shown once the
/// page is there. With no session to hold it, or none that will take it, the
/// system's browser.
pub fn open_link(app: &mut App, url: &str, tx: &mut Tx) {
    let session = app.nav.session.clone().filter(|_| app.nav.page == Page::Task);
    let Some(session) = session else {
        return reach(
            app,
            None,
            url,
            |_, reached, tx| {
                if let Ok(url) = reached {
                    outside(tx, &url);
                }
            },
            tx,
        );
    };
    let pane = Pane {
        session: browser_of(app, &session),
        tab: None,
    };
    let owner = session.clone();
    let land = move |app: &mut App, reached: Result<String, String>, tx: &mut Tx| {
        let url = match reached {
            Ok(url) => url,
            // A failed forward has no tab to report in, and the address as
            // written would open this machine's own port.
            Err(e) if on_task(app, &session) => return app.act(Action::Notice(e), tx),
            Err(e) => return log::warn!("could not reach a link: {e}"),
        };
        let shown = url.clone();
        let browser = pane.session.clone();
        open(app, &pane, &url, true, None, move |app, done, tx| {
            if done.is_err() {
                web(app).errors.remove(&browser);
                return outside(tx, &shown);
            }
            count(app, &shown);
            web(app).wanted = Some(session);
            show_wanted(app, tx);
        });
    };
    reach(app, Some(&owner), url, land, tx);
}

fn on_task(app: &App, session: &str) -> bool {
    app.nav.page == Page::Task && app.nav.session.as_deref() == Some(session)
}

/// Shows the Browser view a link asked for, once its page is there to light. A
/// reader who has moved on to another task is left where they are.
pub fn show_wanted(app: &mut App, tx: &mut Tx) {
    let Some(session) = web(app).wanted.clone() else {
        return;
    };
    if !on_task(app, &session) {
        web(app).wanted = None;
        return;
    }
    let browser = browser_of(app, &session);
    if web(app).active(&browser).is_some() {
        web(app).wanted = None;
        app.act(Action::Show(View::Browser), tx);
    }
}

/// The pages a session's browser visited, newest first.
pub fn read_history(app: &mut App, session: &str, land: impl FnOnce(&mut App, Vec<Visit>) + Send + 'static) {
    app.call(
        "browser_history",
        json!({ "sessionId": session }),
        move |app, reply, _| {
            let list = reply.ok().and_then(|v| Vec::deserialize(&v).ok());
            land(app, list.unwrap_or_default());
        },
    );
}

/// Whose servers a list holds: the browser's own session, or one of a bot's
/// tasks, whose servers open here though they run in its tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Owner {
    pub session: String,
    pub task: bool,
}

/// The browser's own session first, then a bot's newest tasks.
pub fn owners(app: &App, browser: &str) -> Vec<Owner> {
    let own = Owner {
        session: browser.into(),
        task: false,
    };
    let tasks = tasks_of(app, browser);
    let tasks = tasks.iter().take(TASK_READS).map(|id| Owner {
        session: id.clone(),
        task: true,
    });
    [own].into_iter().chain(tasks).collect()
}

/// A bot's tasks, theirs included, newest first (`crewRows`): settled ones and
/// routines' runs left out. Empty for a task's own browser.
pub fn tasks_of(app: &App, browser: &str) -> Rc<[String]> {
    let version = app.store.list_version;
    let held = app.part::<Web>().map(|w| &w.tasks);
    if let Some((at, ids)) = held.and_then(|h| h.borrow().get(browser).cloned())
        && at == version
    {
        return ids;
    }
    let ids: Rc<[String]> = under(&app.store, browser).into();
    if let Some(held) = held {
        let mut held = held.borrow_mut();
        held.retain(|_, (at, _)| *at == version);
        held.insert(browser.into(), (version, ids.clone()));
    }
    ids
}

fn under(store: &Store, browser: &str) -> Vec<String> {
    let Some(bot) = store.session(browser).and_then(|s| store.bot_at(&s.cwd)) else {
        return Vec::new();
    };
    let items: Vec<_> = store.sessions.iter().collect();
    // Its chat is several sessions once its agent is switched.
    let chat = items.iter().filter(|i| !i.archived && i.routine_run.is_none());
    let chat = chat.filter(|i| store.bot_at(&i.cwd).is_some_and(|b| b.id == bot.id));
    let chat: Vec<_> = chat.map(|i| i.session_id.as_str()).collect();
    // Who they are is all that is asked, not what they are doing.
    let heard = Heard {
        status: &|i| i.status,
        asking: &|_| false,
        tasked: &|_| false,
        serving: &|_| Vec::new(),
    };
    let mut tasks = crew::rows(&items, browser, &chat, heard);
    tasks.sort_by_key(|r| Reverse(millis(&r.item.modified)));
    tasks.into_iter().map(|r| r.item.session_id.clone()).collect()
}

/// Reads a page's servers now, then every five seconds until [`stop_polling`].
/// `watch` names the element on it that wants them.
pub fn poll(app: &mut App, page: &str, watch: &str, pane: &Pane) {
    let w = web(app);
    w.last_run += 1;
    let run = w.last_run;
    let held = w.servers.entry(page.into()).or_insert_with(|| Servers::new(pane));
    held.watch = watch.into();
    held.run = Some(run);
    held.asking.clear();
    again(app, page.into(), run);
}

/// Keeps the lists. A `watch` another has taken over from stops nothing.
pub fn stop_polling(app: &mut App, page: &str, watch: &str) {
    let held = web(app).servers.get_mut(page);
    if let Some(held) = held.filter(|s| s.watch == watch) {
        held.run = None;
    }
}

/// The page went, and its lists with it.
pub fn leave(app: &mut App, page: &str) {
    web(app).servers.remove(page);
}

/// Reads a page's servers again at once, where they are being read.
pub fn reread(app: &mut App, page: &str) {
    let held = web(app).servers.get(page).filter(|s| s.run.is_some());
    if let Some((watch, pane)) = held.map(|s| (s.watch.clone(), s.pane.clone())) {
        poll(app, page, &watch, &pane);
    }
}

/// [`reread`] for whatever page of `browser`'s is up.
fn reread_all(app: &mut App, browser: &str) {
    let held = web(app).servers.iter();
    let pages: Vec<_> = held
        .filter(|(_, s)| s.pane.session == browser)
        .map(|(page, _)| page.clone())
        .collect();
    pages.iter().for_each(|page| reread(app, page));
}

fn again(app: &mut App, page: String, run: u64) {
    if web(app).servers.get(&page).is_none_or(|s| s.run != Some(run)) {
        return;
    }
    read_servers(app, &page, run);
    app.after(POLL, move |app, _| again(app, page, run));
}

/// The dead dev server under a pane's page.
pub fn stopped(app: &App, pane: &Pane) -> Option<Stopped> {
    let w = app.part::<Web>()?;
    w.stopped(w.current(pane)?, &pane.session, now(app))
}

/// One read of each owner's servers. An owner still to answer is not asked
/// again, and a failed read keeps its last list.
fn read_servers(app: &mut App, page: &str, run: u64) {
    let Some(pane) = web(app).servers.get(page).map(|s| s.pane.clone()) else {
        return;
    };
    let mut ids: Vec<_> = owners(app, &pane.session).into_iter().map(|o| o.session).collect();
    // Read too, though it may run nothing else: its list is how a restart is seen.
    let gone = stopped(app, &pane).and_then(|s| s.session);
    ids.extend(gone.filter(|s| !ids.contains(s)));
    for id in ids {
        let held = web(app).servers.get_mut(page);
        if !held.is_some_and(|s| s.asking.insert(id.clone())) {
            continue;
        }
        let (args, page) = (json!({ "sessionId": id }), page.to_string());
        app.call("list_local_servers", args, move |app, reply, _| {
            // One the page has read again since, or that has gone, wants no answer.
            let held = web(app).servers.get_mut(&page);
            let Some(held) = held.filter(|s| s.run == Some(run)) else {
                return;
            };
            held.asking.remove(&id);
            if let Ok(list) = reply {
                held.lists.insert(id, Vec::deserialize(&list).unwrap_or_default());
                reload_returned(app, &page);
            }
        });
    }
}

/// A stopped page reloads by itself on the read that first lists its server
/// again, once: one listening but still refusing would reload every read.
fn reload_returned(app: &mut App, page: &str) {
    let Some(pane) = web(app).servers.get(page).map(|s| s.pane.clone()) else {
        return;
    };
    let Some(gone) = stopped(app, &pane) else { return };
    let Some(held) = web(app).servers.get_mut(page) else {
        return;
    };
    let list = gone.session.and_then(|s| held.lists.get(&s));
    let back = list.is_some_and(|l| l.iter().any(|s| s.port == gone.port));
    if !std::mem::replace(&mut held.back, back) && back {
        navigate(app, &pane, "reload");
    }
}

/// Opens one of the session's dev servers as a tab of `browser`'s.
pub fn open_server(app: &mut App, session: &str, port: u16, browser: &str, tx: &mut Tx) {
    web(app).errors.remove(browser);
    let pane = Pane {
        session: browser.into(),
        tab: None,
    };
    let url = format!("http://localhost:{port}");
    let land = move |app: &mut App, reached: Result<String, String>, _: &mut Tx| match reached {
        Ok(url) => visit(app, &pane, &url, true, None),
        Err(e) => drop(web(app).errors.insert(pane.session, e)),
    };
    reach(app, Some(session), &url, land, tx);
}

/// Makes a public link to a dev server, where it runs. A refusal reports where
/// a failed open does, in `browser`.
pub fn share(app: &mut App, session: &str, port: u16, browser: &str) {
    let w = web(app);
    if w.sharing.contains_key(browser) {
        return;
    }
    let key = format!("{session}:{port}");
    w.errors.remove(browser);
    w.sharing.insert(browser.into(), (key.clone(), false));
    let args = json!({ "sessionId": session, "port": port });
    let of = browser.to_string();
    app.call("share_ready", args.clone(), move |app, reply, _| {
        // A new link waits on its own certificate, a wait of its own.
        if let Some((at, waits)) = web(app).sharing.get_mut(&of)
            && *at == key
        {
            *waits = reply == Ok(Value::Bool(false));
        }
    });
    let browser = browser.to_string();
    app.call("share_port", args, move |app, reply, _| {
        web(app).sharing.remove(&browser);
        if let Err(e) = reply {
            web(app).errors.insert(browser.clone(), error_text(&e));
        }
        reread_all(app, &browser);
    });
}

pub fn unshare(app: &mut App, session: &str, port: u16, browser: &str) {
    let browser = browser.to_string();
    let args = json!({ "sessionId": session, "port": port });
    app.call("stop_share", args, move |app, _, _| reread_all(app, &browser));
}

/// Files every session under its project's space, whose browser profile it then
/// uses, and tells the engine where any moved. The New task page's browser
/// counts as the task it will become.
pub fn file_spaces(app: &mut App) {
    let of = |path: &str| {
        // A machine without the project yet is picked by a stand-in path, which
        // names it by its remote.
        let remote = attach_remote(path);
        let same = |p: &&Project| p.path == path || remote.is_some_and(|r| r == p.remote.as_ref().unwrap_or(&p.path));
        let project = app.store.projects.iter().filter(|p| p.space.is_some()).find(same);
        project.and_then(|p| p.space.clone())
    };
    let sessions = app
        .store
        .sessions
        .iter()
        .map(|i| (i.session_id.clone(), of(&i.project_path)));
    let mut filed: Vec<_> = sessions.collect();
    if let Some(b) = app.part::<NewTaskBrowser>() {
        // Always named, or with no project it keeps the last one's space.
        let project = app.part::<Start>().and_then(|s| s.project.as_deref());
        filed.push((b.id().into(), project.and_then(of)));
    }
    if web(app).file_spaces(filed) {
        let spaces = json!({ "spaces": web(app).spaces });
        app.call("browser_session_spaces", spaces, quiet);
    }
}

/// Puts the New task page's browser back under the id of a send that failed,
/// unless the task's row was written first: a retry under that id would list
/// the task twice.
pub fn give_back(app: &mut App, id: &str) {
    let id = id.to_string();
    let args = json!({ "sessionId": id });
    app.call("session_index_item", args, move |app, reply, _| {
        if reply != Ok(Value::Null) {
            return;
        }
        let w = web(app);
        let empty = w.pages(&id).is_empty() && w.blanks(&id).active.is_none();
        let own = app.part_mut::<NewTaskBrowser>();
        own.give_back(id);
        // One lit under the id in between would cover the text put back.
        own.lit &= !empty;
    });
}

/// Lets go of the marks on tabs the agent is done with, and wakes for the next.
pub fn arm(app: &mut App) {
    let now = now(app);
    let w = web(app);
    let Some(next) = w.undrive(now) else { return };
    if w.alarm.is_some_and(|at| at <= next) {
        return;
    }
    w.alarm = Some(next);
    let wait = Duration::from_millis(next.saturating_sub(now) as u64);
    app.after(wait, move |app, _| {
        let w = web(app);
        // One set earlier since stands in for this one.
        if w.alarm == Some(next) {
            w.alarm = None;
            arm(app);
        }
    });
}

/// Draws a recording's clock again each second, for as long as one runs.
pub fn tick(app: &mut App) {
    if !std::mem::replace(&mut web(app).ticking, true) {
        beat(app);
    }
}

fn beat(app: &mut App) {
    app.after(Duration::from_secs(1), |app, _| {
        web(app).ticking = web(app).recording_any();
        if web(app).ticking {
            beat(app);
        }
    });
}

/// Opens a page again beside itself.
pub fn duplicate(app: &mut App, session: &str, id: i64, tx: &mut Tx) {
    let Some(url) = web(app).page(session, id).map(|t| t.url.clone()) else {
        return;
    };
    show(app, tx);
    web(app).leave_blanks(session);
    let pane = Pane {
        session: session.into(),
        tab: None,
    };
    open(app, &pane, &url, true, None, |_, _, _| {});
}

/// ⌘⇧← and ⌘⇧→: steps the pages, stopping at either end. A blank sits after the last.
pub fn step(app: &mut App, session: &str, forward: bool) {
    let w = web(app);
    let pages = w.pages(session);
    let from = match w.blanks(session).active {
        Some(_) => pages.len(),
        None => match pages.iter().position(|t| t.active) {
            Some(at) => at,
            None if forward => return activate_at(app, session, 0),
            None => return,
        },
    };
    let to = if forward {
        from.checked_add(1)
    } else {
        from.checked_sub(1)
    };
    if let Some(to) = to {
        activate_at(app, session, to);
    }
}

fn activate_at(app: &mut App, session: &str, at: usize) {
    if let Some(id) = web(app).pages(session).get(at).map(|t| t.id) {
        activate(app, session, id);
    }
}

/// Marks `text` as just copied, for the tick that stands in for its glyph.
pub fn copy(app: &mut App, text: &str, tx: &mut Tx) {
    tx.copy(text);
    web(app).copied = Some(text.into());
    let text = text.to_string();
    app.after(Duration::from_millis(1600), move |app, _| {
        let w = web(app);
        if w.copied.as_ref() == Some(&text) {
            w.copied = None;
        }
    });
}

/// Asks the task that ran a stopped server to start it again.
pub fn ask_restart(app: &mut App, browser: &str, tab: i64, task: &str, port: u16) {
    let at = (browser.to_string(), tab);
    let Some(item) = app.store.session(task) else { return };
    if item.archived {
        let why = "This task is settled. Unsettle it to send it work.";
        web(app).asked.insert(at, Ask::Failed(why.into()));
        return;
    }
    let args = json!({
        "sessionId": item.session_id,
        "prompt": format!("The dev server on localhost:{port} has stopped: nothing answers there. Start it again."),
        "attachmentPaths": [],
        "harness": item.harness,
        "model": item.model,
        "effort": item.effort,
        "permissionMode": item.permission_mode,
        "fast": item.fast,
        "cwd": item.cwd,
        "branch": null,
        "useWorktree": false,
        "worktreeName": null,
        "baseRef": null,
        "isNewSession": false,
    });
    web(app).asked.insert(at.clone(), Ask::Sending);
    app.call("send_msg", args, move |app, reply, _| {
        let now = match reply {
            Ok(_) => Ask::Sent,
            Err(e) => Ask::Failed(error_text(&e)),
        };
        // Gone with the page the reader asked from.
        if let Some(asked) = web(app).asked.get_mut(&at) {
            *asked = now;
        }
    });
}

/// Moves the session's tabs to another profile. A refusal, as mid-recording,
/// reports where a failed open does.
pub fn pick_profile(app: &mut App, session: &str, profile: &str) {
    web(app).errors.remove(session);
    let at = session.to_string();
    let args = json!({ "sessionId": session, "profile": profile });
    app.call("browser_profile_pick", args, move |app, reply, _| {
        if let Err(e) = reply {
            web(app).errors.insert(at, error_text(&e));
        }
    });
}

/// The sizes the reader saved.
pub fn devices(app: &App) -> Vec<Device> {
    let saved = app.prefs.get(DEVICES);
    saved.and_then(|v| Vec::deserialize(v).ok()).unwrap_or_default()
}

/// Saves a size and lays the page out at it. A blank name saves under its size.
pub fn save_device(app: &mut App, session: &str, name: &str, (width, height): (u32, u32)) {
    let label = match name.trim() {
        "" => format!("{width} × {height}"),
        name => name.into(),
    };
    let id = format!("custom-{}", ui_base::new_id());
    let mut all = devices(app);
    let preset = id.clone();
    all.push(Device {
        id,
        label,
        width,
        height,
    });
    app.prefs.set(DEVICES, json!(all));
    let viewport = Viewport { preset, width, height };
    web(app).set_viewport(session, Some(viewport));
}

pub fn remove_device(app: &mut App, id: &str) {
    let mut all = devices(app);
    all.retain(|d| d.id != id);
    app.prefs.set(DEVICES, json!(all));
    // Another session may be on it, which would leave a size the menu cannot name.
    web(app).viewports.retain(|_, v| v.preset != id);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reached(app: &mut App, session: Option<&str>, url: &str) -> Result<String, String> {
        let (send, got) = std::sync::mpsc::channel();
        let then = move |_: &mut App, reached, _: &mut Tx| send.send(reached).expect("someone waits");
        reach(app, session, url, then, &mut Tx::default());
        got.try_recv().expect("a fixture answers at once")
    }

    /// `remote` runs on another machine, whose ports land on 51234 here.
    fn two_machines() -> App {
        let mut app = App::bare();
        app.answers(&[("forward_port", json!(51234))]);
        let vps = Machine {
            id: "vps".into(),
            name: "vps".into(),
        };
        web(&mut app).machines.insert("remote".into(), vps);
        app
    }

    #[test]
    fn forwards_a_remote_sessions_loopback_port_keeping_the_path() {
        let mut app = two_machines();
        let at = |app: &mut App, url: &str| reached(app, Some("remote"), url).expect("forwarded");
        let want = "http://localhost:51234/a?b=1#c";
        assert_eq!(at(&mut app, "http://127.0.0.1:3000/a?b=1#c"), want);
        assert_eq!(at(&mut app, "http://localhost/"), "http://localhost:51234/");
        // The page is the far session's, on the port it opened there.
        let tab = Tab {
            url: "http://localhost:51234/".into(),
            error: Some("net::ERR_EMPTY_RESPONSE".into()),
            ..Default::default()
        };
        let gone = web(&mut app).stopped(&tab, "bot", 0).expect("stopped");
        assert_eq!((gone.port, gone.session.as_deref()), (80, Some("remote")));
    }

    #[test]
    fn leaves_local_sessions_public_hosts_and_non_urls_alone() {
        let mut app = two_machines();
        // Nothing answers a forward now, so asking for one would fail.
        app.answers(&[]);
        for (session, url) in [
            ("mine", "http://localhost:3000"),
            ("remote", "https://example.com"),
            ("remote", "not a url"),
        ] {
            assert_eq!(reached(&mut app, Some(session), url).as_deref(), Ok(url));
        }
        assert!(reached(&mut app, Some("remote"), "http://localhost:3000").is_err());
    }

    #[test]
    fn a_session_with_no_filed_project_has_no_space() {
        let mut app = App::bare();
        ui_base::fixture::world(&mut app);
        app.store.projects[0].space = Some("Work".into());
        file_spaces(&mut app);
        let spaces = &web(&mut app).spaces;
        assert_eq!(spaces.get("working").map(String::as_str), Some("Work"));
        assert_eq!(spaces.get("site"), None);
    }
}
