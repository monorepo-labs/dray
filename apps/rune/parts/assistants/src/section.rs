//! The assistants connected to the reader's Dray account, each with servers of
//! its own (`AssistantsSettings.tsx`). Draws nothing where the site runs no MCP
//! service. Signed out, it offers the way in, being all its tab has.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::{El, Side, Tx, col, el, icon, row, text};
use ui_base::icons::{AgentIcon, dray, lucide};
use ui_base::kit::{At, Button, Dialog, Entry, Item, Menu, Size, Variant, menu_trigger};
use ui_base::{App, error_text, json, radius, type_};
use ui_settings_rows::{CancelOrConfirm, CardRow, IconTile, Section, card, prompts, signed_out};

use crate::model::{Assistant, AssistantServer, Assistants, Reach, mark_of, reach_said, server_label, used_said};
use crate::roster::{Change, Roster, Ticket};
use crate::{account, later};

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

/// Drops the question and the menu of a row that is gone, so neither is up
/// when it comes back.
fn tidy(app: &mut App) {
    let state = app.part_mut::<State>();
    let found = state.roster.found.as_ref();
    let here: HashSet<String> = found.iter().flat_map(|f| &f.assistants).map(|a| a.id.clone()).collect();
    state.asking.retain(|id| here.contains(id));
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
        }
    });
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
        let ticket = state.roster.load_after_change();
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

/// The section, or an empty element out of its column's flow where there is none to draw.
pub fn section(app: &App) -> El {
    let found = state(app).roster.found.as_ref();
    let body = account::user(app).zip(found).map(|(user, found)| {
        let who = user.email.as_deref().unwrap_or(&user.name);
        list(app, who, found)
    });
    let body =
        body.or_else(|| account::signed_out(app).then(|| signed_out(app.look(), "assistants/sign-in", &dray::PLUGIN)));
    let place = if body.is_some() {
        col().w_full()
    } else {
        el().absolute(0.0, 0.0)
    };
    place
        .key("assistants")
        .children(body)
        .on_mount(|app: &mut App, _| show(app))
        .on_unmount(|app: &mut App, _| hide(app))
}

fn list(app: &App, who: &str, found: &Assistants) -> El {
    let look = app.look();
    if state(app).connecting {
        connect_dialog(app, &found.url);
    }
    let connect = Button::new("assistants/connect")
        .label("Connect")
        .icon(&lucide::PLUS)
        .variant(Variant::Ghost)
        .muted()
        .size(Size::Sm)
        .build(look)
        .pl(9.0)
        .on_press(|app: &mut App| app.part_mut::<State>().connecting = true);
    let mut lines: Vec<El> = found
        .assistants
        .iter()
        .map(|a| assistant_row(app, a, &found.servers))
        .collect();
    if lines.is_empty() {
        let none = text("No assistants connected")
            .font(type_::UI)
            .color(look.c.muted_foreground);
        lines.push(CardRow::new(none).build(look));
    }
    Section::new(format!("Assistants on {who}"))
        .icon(&dray::AGENTS)
        .action(connect)
        .child(card(look, lines))
        .build(look)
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
    let copied = state(app).copied;
    let quiet = |said: &str| text(said).font(type_::UI).color(look.c.muted_foreground);
    let glyph = if copied == Some(Copied::Url) {
        &lucide::CHECK
    } else {
        &lucide::COPY
    };
    let address = url.to_string();
    let copy_address = Button::new("assistants/copy-url")
        .name("Copy address")
        .icon(glyph)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .build(look)
        .on_press(move |_: &mut App, tx: &mut Tx| copy(tx, &address, Copied::Url));
    let field = row()
        .w_full()
        .h(32.0)
        .min_w(0.0)
        .items_center()
        .gap(8.0)
        .pl(13.0)
        .pr(5.0)
        .radius(radius::MD)
        .border(1.0, if look.dark { look.c.input } else { look.c.border })
        .child(
            text(url)
                .font(type_::UI)
                .color(look.var("--popover-foreground"))
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(copy_address);
    let copy_prompt = Button::new("assistants/copy-prompt")
        .label(if copied == Some(Copied::Prompt) {
            "Copied"
        } else {
            "Copy prompt"
        })
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .build(look)
        .on_press(|_: &mut App, tx: &mut Tx| copy(tx, prompts::CONNECT_ASSISTANT, Copied::Prompt));
    let address = col().w_full().gap(8.0).child(quiet("Custom connector")).child(field);
    app.float(|layer| {
        Dialog::new("assistants/dialog", "Connect an assistant")
            .width(440.0)
            .child(address)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(quiet("Coding agent"))
                    .child(copy_prompt),
            )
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
}
