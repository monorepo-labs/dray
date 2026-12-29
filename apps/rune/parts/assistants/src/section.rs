//! The assistants connected to the reader's Dray account, each with servers of
//! its own (`AssistantsSettings.tsx`). All its tab has, so signed out or
//! unread it says so.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::{El, Side, Tx, col, icon, row, text};
use ui_base::icons::{AgentIcon, dray, lucide};
use ui_base::kit::{At, Button, Dialog, Entry, Item, Menu, Size, Variant, menu_trigger, spinner};
use ui_base::{App, error_text, json, type_};
use ui_settings_rows::{CancelOrConfirm, CardRow, IconTile, card, header_action, prompts, signed_out, unread};

use crate::model::{Assistant, AssistantServer, Assistants, Reach, mark_of, reach_said, server_label, used_said};
use crate::roster::{Change, Roster, Ticket};
use crate::{account, later};

/// How often an empty list is read again: the first assistant connects somewhere
/// else, and this page is what the reader has open beside it.
const WATCH: Duration = Duration::from_secs(5);

/// How long a copy button says so.
const COPIED: Duration = Duration::from_millis(1600);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Copied {
    Url,
    Prompt,
}

#[derive(Default)]
pub struct State {
    shown: bool,
    roster: Roster,
    /// Which showing of the page `roster` is for: each starts with a new one.
    visit: u64,
    /// Pages left with writes still to send, which go out all the same.
    left: HashMap<u64, Roster>,
    /// The assistants whose rows ask "Sign out?".
    pub asking: HashSet<String>,
    /// The Connect dialog is up.
    pub connecting: bool,
    pub copied: Option<Copied>,
    copies: u64,
    /// A read of the empty list is due.
    watching: bool,
}

impl State {
    fn roster_of(&mut self, visit: u64) -> Option<&mut Roster> {
        match visit == self.visit {
            true => Some(&mut self.roster),
            false => self.left.get_mut(&visit),
        }
    }
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// Drops the question and the menu of a row that is gone, and the dialog of an
/// empty list, so none is up when it comes back.
fn tidy(app: &mut App) {
    let state = app.part_mut::<State>();
    let found = state.roster.found.as_ref();
    let here: HashSet<String> = found.iter().flat_map(|f| &f.assistants).map(|a| a.id.clone()).collect();
    state.asking.retain(|id| here.contains(id));
    if here.is_empty() {
        state.connecting = false;
    }
    let of_row = |id: &str| {
        id.strip_prefix("assistant/")?
            .strip_suffix("/servers")
            .map(String::from)
    };
    let menu = app.menu.as_ref().and_then(|m| of_row(&m.id));
    if menu.is_some_and(|id| !here.contains(&id)) {
        app.menu = None;
    }
}

/// Starts the roster again where the account is not the one it is for.
pub fn follow_account(app: &mut App) {
    if !state(app).shown {
        return;
    }
    let account = account::user(app).map(|u| u.id.clone());
    if state(app).roster.account() != account.as_deref() {
        start(app, account);
    }
}

fn start(app: &mut App, account: Option<String>) {
    let ticket = app.part_mut::<State>().roster.sign_in(account);
    tidy(app);
    if let Some(ticket) = ticket {
        fetch(app, ticket);
    }
}

/// Reads the list again, unless a change is out. Run when the window comes
/// back, since connecting one happens in the assistant and the browser.
pub fn load(app: &mut App) {
    if !state(app).shown {
        return;
    }
    if let Some(ticket) = state(app).roster.load() {
        fetch(app, ticket);
    }
}

fn fetch(app: &mut App, ticket: Ticket) {
    let visit = state(app).visit;
    app.call("mcp_assistants", json!({}), move |app, reply, _| {
        let reply = reply
            .map_err(|e| error_text(&e))
            .and_then(|r| serde_json::from_value(r).map_err(|e| e.to_string()));
        if let Err(e) = &reply {
            log::debug!("mcp_assistants: {e}");
        }
        let state = app.part_mut::<State>();
        if state.visit == visit {
            state.roster.land(&ticket, reply);
            tidy(app);
            watch(app);
        }
    });
}

/// Has an empty list read again in a while. One read is due at a time.
fn watch(app: &mut App) {
    let state = app.part_mut::<State>();
    let empty = state.roster.found.as_ref().is_some_and(|f| f.assistants.is_empty());
    if empty && !std::mem::replace(&mut state.watching, true) {
        later(app, WATCH, look_again);
    }
}

fn look_again(app: &mut App) {
    app.part_mut::<State>().watching = false;
    load(app);
}

/// Paints a change now and sends it once the ones before it are answered.
pub fn change(app: &mut App, change: Change) {
    let visit = state(app).visit;
    let next = app.part_mut::<State>().roster.change(change);
    tidy(app);
    if let Some(next) = next {
        send(app, visit, next);
    }
}

/// `visit` may be a page left since: its writes still go, in order.
fn send(app: &mut App, visit: u64, change: Change) {
    let (cmd, args) = change.call();
    app.call(cmd, args, move |app, reply, _| {
        settled(app, visit, reply.map(drop).map_err(|e| error_text(&e)));
    });
}

fn settled(app: &mut App, visit: u64, reply: Result<(), String>) {
    let state = app.part_mut::<State>();
    let next = state.roster_of(visit).and_then(|r| r.settled(reply));
    if let Some(next) = next {
        return send(app, visit, next);
    }
    if state.visit == visit {
        let ticket = state.roster.load();
        tidy(app);
        if let Some(ticket) = ticket {
            fetch(app, ticket);
        }
    } else {
        state.left.remove(&visit);
    }
}

fn show(app: &mut App) {
    account::show(app);
    app.part_mut::<State>().shown = true;
    let account = account::user(app).map(|u| u.id.clone());
    start(app, account);
}

/// A page left and come back to starts over: no question, menu or dialog waits on it.
fn hide(app: &mut App) {
    account::hide(app);
    let state = app.part_mut::<State>();
    state.shown = false;
    let roster = std::mem::take(&mut state.roster);
    if roster.writing() {
        state.left.insert(state.visit, roster);
    }
    state.visit += 1;
    state.asking.clear();
    state.connecting = false;
    state.copied = None;
    if app.menu.as_ref().is_some_and(|m| m.id.starts_with("assistant/")) {
        app.menu = None;
    }
}

/// Reads it at the reader's word, the last failure gone from the page while it does.
fn retry(app: &mut App) {
    // Who is signed in may be what failed, or what the site has changed its mind on.
    account::read(app, true);
    if let Some(ticket) = state(app).roster.load() {
        app.part_mut::<State>().roster.unread = None;
        fetch(app, ticket);
    }
}

/// The tab's body.
pub fn section(app: &App) -> El {
    let look = app.look();
    let Roster { found, unread: why, .. } = &state(app).roster;
    let why = why.as_deref().or(account::unread(app));
    let body = match (found, why) {
        _ if account::signed_out(app) => signed_out(look, "assistants/sign-in", &dray::PLUGIN),
        (Some(found), _) if found.assistants.is_empty() => card(look, ways_in(app, &found.url)),
        (Some(found), _) => list(app, found),
        (None, Some(why)) => {
            let said = match why {
                "not_found" => "MCP isn't available",
                // The gate won't come up until the account's own read hears of it.
                "signed_out" => "Signed out",
                _ => why,
            };
            unread(look, "assistants/retry", said, retry)
        }
        (None, None) => row().w_full().child(spinner(16.0, look.c.muted_foreground)),
    };
    col()
        .w_full()
        .key("assistants")
        .child(body)
        .on_mount(|app: &mut App, _| show(app))
        .on_unmount(|app: &mut App, _| hide(app))
}

fn list(app: &App, found: &Assistants) -> El {
    let look = app.look();
    if state(app).connecting {
        connect_dialog(app, &found.url);
    }
    let connect = Button::new("assistants/connect")
        .label("Connect")
        .icon(&lucide::PLUS)
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .build(look)
        .on_press(|app: &mut App| app.part_mut::<State>().connecting = true);
    header_action(connect);
    let rows = found.assistants.iter();
    card(look, rows.map(|a| assistant_row(app, a, &found.servers)))
}

/// The two ways to connect one: an empty list's place, and the Connect dialog.
fn ways_in(app: &App, url: &str) -> [El; 2] {
    let look = app.look();
    let copied = state(app).copied;
    let button = |key: &str, mark: Copied, label: &str, words: String| {
        Button::new(key)
            .label(if copied == Some(mark) { "Copied" } else { label })
            .variant(Variant::Secondary)
            .size(Size::Sm)
            .build(look)
            .on_press(move |_: &mut App, tx: &mut Tx| copy(tx, &words, mark))
    };
    let tile = |glyph| IconTile::new(icon(glyph, 16.0).color(look.c.foreground)).build(look);
    let address = text(url).font(type_::XS).color(look.c.muted_foreground).wrap_anywhere();
    let prompt = prompts::CONNECT_ASSISTANT.to_string();
    let rows = [
        CardRow::new("Custom connector")
            .icon(tile(&dray::PLUGIN))
            .detail(address)
            .child(button("assistants/copy-url", Copied::Url, "Copy", url.to_string())),
        CardRow::new("Set up in your agent")
            .icon(tile(&dray::AGENTS))
            .child(button("assistants/copy-prompt", Copied::Prompt, "Copy prompt", prompt)),
    ];
    rows.map(|r| r.build(look))
}

fn assistant_row(app: &App, assistant: &Assistant, servers: &[AssistantServer]) -> El {
    let look = app.look();
    let glyph = match mark_of(&assistant.name) {
        Some(mark) => AgentIcon::new(mark).brand().el(16.0, look.c.foreground),
        None => icon(&lucide::BOT, 16.0).color(look.c.foreground),
    };
    let error = state(app).roster.error.as_ref().filter(|(id, _)| *id == assistant.id);
    let detail = match error {
        Some((_, said)) => text(said.clone()).color(look.c.destructive),
        None => text(used_said(&assistant.access, &assistant.used_at, app.now)).color(look.c.muted_foreground),
    };
    let controls = if state(app).asking.contains(&assistant.id) {
        vec![question(app, &assistant.id)]
    } else {
        vec![
            reach_button(app, assistant, servers),
            sign_out_button(app, &assistant.id),
        ]
    };
    CardRow::new(assistant.name.clone())
        .icon(IconTile::new(glyph).build(look))
        .detail(detail.font(type_::XS).wrap())
        .children(controls)
        .build(look)
        .key(format!("assistant/{}", assistant.id))
}

fn sign_out_button(app: &App, id: &str) -> El {
    let (ask, focus) = (id.to_string(), format!("assistant/{id}/ask"));
    Button::new(format!("assistant/{id}/sign-out"))
        .label("Sign out")
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(app.look())
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.part_mut::<State>().asking.insert(ask.clone());
            CancelOrConfirm::focus(tx, &focus);
        })
}

fn question(app: &App, id: &str) -> El {
    let (keep, go) = (id.to_string(), id.to_string());
    CancelOrConfirm::new(format!("assistant/{id}/ask"), "Sign out").build(
        app.look(),
        move |app, _| {
            app.part_mut::<State>().asking.remove(&go);
            change(app, Change::SignOut(go.clone()));
        },
        move |app, _| {
            app.part_mut::<State>().asking.remove(&keep);
        },
    )
}

/// Which servers it reaches, as a button and the menu under it.
fn reach_button(app: &App, assistant: &Assistant, servers: &[AssistantServer]) -> El {
    let look = app.look();
    let key = format!("assistant/{}/servers", assistant.id);
    let open = app.menu(&key).is_some();
    if open {
        reach_menu(app, &key, assistant, servers);
    }
    let trigger = Button::new(key.clone())
        .label(reach_said(&assistant.servers, servers))
        .name(format!("Servers for {}", assistant.name))
        .trailing(icon(&lucide::CHEVRON_DOWN, 14.0).color(look.var("--secondary-foreground")))
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .menu_open(open)
        .build(look)
        .pr(9.0);
    menu_trigger(trigger, move |app: &mut App, _: &mut Tx| {
        if app.menu(&key).is_some() {
            app.menu = None;
        } else {
            app.open_menu(key.clone(), At::Key(key.clone(), Side::Bottom));
        }
    })
}

/// Several are picked in one visit, so a pick leaves the menu open.
fn reach_menu(app: &App, key: &str, assistant: &Assistant, servers: &[AssistantServer]) {
    let look = app.look();
    let reach = &assistant.servers;
    let pick = |label: String, next: Option<Reach>| {
        let id = assistant.id.clone();
        Item::new(label)
            .keep_open()
            .on_select(move |app: &mut App, _: &mut Tx| {
                if let Some(next) = &next {
                    change(app, Change::Reach(id.clone(), next.clone()));
                }
            })
    };
    let every = || Reach::Only(servers.iter().map(|s| s.id.clone()).collect());
    let mut entries: Vec<Entry<App>> = vec![
        pick("Any of my servers".into(), Some(Reach::Any))
            .checked(*reach == Reach::Any)
            .into(),
        pick("Only selected servers".into(), (*reach == Reach::Any).then(every))
            .checked(*reach != Reach::Any)
            .into(),
    ];
    if let Reach::Only(ids) = reach {
        entries.push(Entry::Separator);
        for server in servers {
            let on = ids.contains(&server.id);
            let mut next: Vec<_> = ids.iter().filter(|id| **id != server.id).cloned().collect();
            if !on {
                next.push(server.id.clone());
            }
            let item = pick(server_label(server, servers), Some(Reach::Only(next)));
            entries.push(item.checkbox(on).into());
        }
        if !servers.is_empty() {
            entries.push(Entry::Separator);
        }
        let glyph = icon(&lucide::EXTERNAL_LINK, 14.0)
            .color(look.c.muted_foreground)
            .group_color(look.var("--accent-foreground"));
        let missing = Item::new("Don't see a server?")
            .muted()
            .trail(glyph)
            .on_select(|_: &mut App, tx: &mut Tx| {
                if let Err(e) = tx.open_url(prompts::SERVERS_FOR_ASSISTANTS_URL) {
                    log::error!("could not open the docs: {e:?}");
                }
            });
        entries.push(missing.into());
    }
    let menu = Menu::new(format!("{key}/menu"), At::Key(key.into(), Side::Bottom), entries)
        .auto_width()
        .min_width(240.0)
        .align_end()
        .modal(false);
    let own = key.to_string();
    // A press on another row's button may have opened that one's menu by now.
    let close = move |app: &mut App, _: &mut Tx| {
        if app.menu(&own).is_some() {
            app.menu = None;
        }
    };
    app.float(|layer| menu.build(look, layer, close));
}

fn connect_dialog(app: &App, url: &str) {
    let look = app.look();
    // A dialog is the card's own colour, so its rows need none, and their
    // padding goes out past its text.
    let ways = col().mx(-8.0).children(ways_in(app, url));
    app.float(|layer| {
        Dialog::new("assistants/dialog", "Connect an assistant")
            .width(440.0)
            .child(ways)
            .build(look, layer, |app: &mut App, _| {
                let state = app.part_mut::<State>();
                state.connecting = false;
                state.copied = None;
            });
    });
}

/// A failed write changes nothing: no check mark is the honest answer.
fn copy(tx: &mut Tx, words: &str, mark: Copied) {
    tx.copy_then(words, move |app: &mut App, done, _| {
        if let Err(e) = done {
            return log::error!("failed to copy: {e:?}");
        }
        let state = app.part_mut::<State>();
        state.copied = Some(mark);
        state.copies += 1;
        let this = state.copies;
        later(app, COPIED, move |app| {
            let state = app.part_mut::<State>();
            if state.copies == this {
                state.copied = None;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_left_mid_write_comes_back_reading_and_never_hears_of_it() {
        let mut app = App::with_parts(&[&crate::Assistants]);
        app.store.connected();
        app.answers(&[
            ("account_state", json!({ "user": { "id": "u1", "name": "Ada" } })),
            ("org_link_state", json!({ "linked": null })),
            ("mcp_assistants", json!({ "url": "", "assistants": [], "servers": [] })),
            ("mcp_sign_out", json!(null)),
        ]);
        show(&mut app);
        // Two writes, the first still out.
        let roster = &mut app.part_mut::<State>().roster;
        assert!(roster.change(Change::SignOut("a1".into())).is_some());
        assert!(roster.change(Change::SignOut("a2".into())).is_none());
        let visit = state(&app).visit;
        hide(&mut app);
        show(&mut app);
        assert!(state(&app).roster.found.is_some());
        settled(&mut app, visit, Err("offline".into()));
        assert_eq!(state(&app).roster.error, None);
        assert!(state(&app).left.is_empty());
    }

    #[test]
    fn an_empty_list_is_read_again_until_the_first_one_connects() {
        let mut app = App::with_parts(&[&crate::Assistants]);
        app.store.connected();
        let answer = |app: &mut App, assistants: ui_base::Value| {
            app.answers(&[
                ("account_state", json!({ "user": { "id": "u1", "name": "Ada" } })),
                ("org_link_state", json!({ "linked": null })),
                (
                    "mcp_assistants",
                    json!({ "url": "", "assistants": assistants, "servers": [] }),
                ),
            ]);
        };
        answer(&mut app, json!([]));
        show(&mut app);
        assert!(state(&app).watching);
        look_again(&mut app);
        assert!(state(&app).watching, "still empty, so once more");
        let one = json!([{ "id": "a1", "name": "Claude", "access": "full", "servers": "any", "usedAt": "" }]);
        answer(&mut app, one);
        look_again(&mut app);
        let found = state(&app).roster.found.as_ref().expect("a list");
        assert_eq!(found.assistants.len(), 1);
        assert!(!state(&app).watching);
    }
}
