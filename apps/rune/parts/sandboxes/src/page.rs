//! Settings › Sandboxes: each sandbox account the reader brings, with its
//! sign-ins and each project's base, on the server holding its key. Until one
//! is connected Boat draws its block and the rest a row each under it in the
//! same card; after, each account draws its own and Add sandbox connects
//! another.

use rune::{Cursor, El, Side, TextStyle, Tx, col, el, icon, row, text};
use ui_base::cloud::{SIGN_IN_AGENTS, SignInAgent, offers_home_agents, provider_of, signed_in_detail};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Entry, Item, Menu, Size, Variant, focus_ring, menu_trigger, spinner};
use ui_base::{App, Place, fade, radius, type_};
use ui_settings_rows::{CardRow, IconTile, Section, Status, card, own_title, prompts};

use crate::agents::{added, agent_label, more_agents_on, signed, wire_name};
use crate::stand_in::updates::{failure_line, update_line};
use crate::state::{Overview, State, close, copied, copy, disconnect, open, shape, sync, update_home};
use crate::{acp, connect, marks, signin};

const UPDATE_AGENTS: &str = "Update agents";

/// The whole tab.
pub fn page(app: &App) -> El {
    own_title(true);
    let accounts = app.cloud.sandboxes();
    let names = app.cloud.sandbox_names(&accounts);
    let more = accounts.is_empty() && app.cloud.sandboxes_read();
    let follow = el()
        .key(format!("sandboxes/{}", shape(app)))
        .absolute(0.0, 0.0)
        .on_mount(|app: &mut App, _: &mut Tx| sync(app));
    let mut page = col()
        .key("sandboxes")
        .w_full()
        .gap(16.0)
        .on_mount(|app: &mut App, _: &mut Tx| open(app))
        .on_unmount(|app: &mut App, _: &mut Tx| close(app))
        .child(follow)
        .child(header(app));
    for o in app.part::<State>().iter().flat_map(|s| &s.overviews) {
        let name = names.get(&o.id).cloned().unwrap_or_else(|| label(app, &o.id));
        page = page.children(overview(app, o, &name, more));
    }
    connect::draw(app);
    signin::draw(app);
    acp::draw(app);
    page.children(app.draw(Place::PluginMarket))
}

/// What account or provider `id`'s provider is called.
fn label(app: &App, id: &str) -> String {
    app.cloud.provider_label(provider_of(id))
}

const TITLE: TextStyle = TextStyle {
    size: 18.0,
    line_height: 28.0,
    tracking: -0.18,
    ..type_::medium(type_::UI)
};

const ADD: &str = "sandboxes/add";

fn header(app: &App) -> El {
    let look = app.look();
    let c = &look.c;
    let add = Button::new(ADD)
        .label("Add sandbox")
        .icon(&lucide::PLUS)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .menu_open(app.menu(ADD).is_some())
        .build(look);
    let add = menu_trigger(add, |app: &mut App, _| {
        app.open_menu(ADD, At::Key(ADD.into(), Side::Bottom))
    });
    if let Some(open) = app.menu(ADD) {
        let ink = look.var("--popover-foreground");
        let mut entries = vec![prompt_item(app), Entry::Separator];
        entries.extend(app.cloud.sandbox_providers().into_iter().map(|p| {
            Item::new(label(app, &p))
                .lead(marks::sandbox(app, &p, 14.0).color(ink).mr(2.0))
                .on_select(move |app: &mut App, _: &mut Tx| connect::add(app, &p))
                .into()
        }));
        let menu = Menu::new(ADD, open.at.clone(), entries)
            .auto_width()
            .min_width(176.0)
            .align_end()
            .ui_text();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let title = text("Sandboxes")
        .font(TITLE)
        .color(c.foreground)
        .role("heading")
        .grow(1.0);
    let says = "Run tasks in the cloud, so they keep going while your Mac is off.";
    col()
        .w_full()
        .gap(4.0)
        .child(row().w_full().items_center().gap(8.0).child(title).child(add))
        .child(text(says).font(type_::UI).color(c.muted_foreground).wrap())
}

/// The menu's first row. The row itself copies, and stays open to say so: a
/// button inside a menu is one the arrow keys never reach.
fn prompt_item(app: &App) -> Entry<App> {
    let look = app.look();
    let (quiet, lit) = (look.c.muted_foreground, look.var("--accent-foreground"));
    let (mark, says) = copy_says(copied(app, "prompt-item"));
    let end = row()
        .items_center()
        .gap(4.0)
        // React's 16px, and what its 8px row gap has over the kit's 6.
        .pl(18.0)
        .child(icon(mark, 14.0).color(quiet).group_color(lit))
        .child(text(says).font(type_::UI).color(quiet).group_color(lit));
    Item::new("Plug in any sandbox")
        .lead(
            icon(&lucide::PLUG, 14.0)
                .color(look.var("--popover-foreground"))
                .mr(2.0),
        )
        .trail(end)
        .keep_open()
        .on_select(|_: &mut App, tx: &mut Tx| copy(tx, "prompt-item", prompts::SANDBOX_PLUGIN.into()))
        .into()
}

fn copy_says(done: bool) -> (&'static rune::Icon, &'static str) {
    match done {
        true => (&lucide::CHECK, "Copied"),
        false => (&lucide::COPY, "Copy prompt"),
    }
}

/// The same prompt as the last row of the providers' list, under the ones a
/// reader might connect.
fn prompt_row(app: &App) -> El {
    let look = app.look();
    let (mark, says) = copy_says(copied(app, "prompt-row"));
    let copy = Button::new("sandboxes/copy-prompt")
        .label(says)
        .icon(mark)
        .size(Size::Sm)
        .build(look)
        .on_press(|_: &mut App, tx: &mut Tx| copy(tx, "prompt-row", prompts::SANDBOX_PLUGIN.into()));
    CardRow::new("Plug in any sandbox")
        .icon(IconTile::new(&lucide::PLUG).build(look))
        .child(copy)
        .build(look)
}

/// A provider or account not connected: its row and Connect.
fn connect_row(app: &App, id: &str) -> CardRow {
    let id = id.to_string();
    let button = Button::new(format!("sandboxes/connect/{id}"))
        .label("Connect")
        .size(Size::Sm)
        .build(app.look());
    let row = provider_row(app, &id, label(app, &id), None);
    row.child(button.on_press(move |app: &mut App| connect::replace(app, &id)))
}

fn provider_row(app: &App, id: &str, title: String, status: Option<Status>) -> CardRow {
    let tile = IconTile::new(marks::sandbox(app, id, 16.0)).status(status);
    CardRow::new(title).icon(tile.build(app.look()))
}

/// One account's block: its card, sign-ins and bases.
fn overview(app: &App, o: &Overview, name: &str, more: bool) -> Vec<El> {
    let look = app.look();
    let ready = o.ready(app);
    let part = |name: &str| format!("sandboxes/{}/{name}", o.id);
    let mut rows = vec![account_row(app, o, name).key(part("account"))];
    if ready {
        rows.extend(app.draw(Place::SandboxSize(&o.id)));
    }
    if more {
        let others = app.cloud.sandbox_providers().into_iter().filter(|p| p != "boat");
        rows.extend(others.map(|p| connect_row(app, &p).build(look).key(part(&p))));
        rows.push(prompt_row(app).key(part("prompt")));
    }
    let mut blocks = vec![card(look, rows).key(part("card"))];
    if ready {
        blocks.push(sign_ins(app, o).key(part("sign-ins")));
        blocks.extend(app.draw(Place::SandboxBases(&o.id)));
    }
    let error = o.error.as_ref().map(|e| failure_line(app, &o.id, e, look.c.foreground));
    blocks.extend(error.map(|line| col().w_full().px(4.0).child(line).key(part("error"))));
    blocks
}

fn account_row(app: &App, o: &Overview, name: &str) -> El {
    let look = app.look();
    let c = &look.c;
    if o.too_old(app) {
        let line = update_line(app, &o.id, &o.server, c.muted_foreground);
        return connect_row(app, &o.id).below(line).build(look);
    }
    let account = match &o.account {
        None => {
            let row = provider_row(app, &o.id, label(app, &o.id), None);
            return row.child(spinner(16.0, c.foreground)).build(look);
        }
        Some(a) if !a.connected => return connect_row(app, &o.id).build(look),
        Some(a) => a,
    };
    let failed = account.error.as_deref().filter(|e| !e.is_empty());
    let status = match failed {
        Some(_) => Status::Disconnected,
        None => Status::Connected,
    };
    let row = provider_row(app, &o.id, name.into(), Some(status));
    let row = match failed {
        Some(e) => row.detail(text(e).font(type_::XS).color(c.destructive).wrap()),
        None => row.detail(account_detail(app, o, name)),
    };
    row.child(account_menu(app, o, name)).build(look)
}

fn account_detail(app: &App, o: &Overview, name: &str) -> String {
    let label = label(app, &o.id);
    let login = o.account.as_ref().and_then(|a| a.login.as_deref());
    let key = format!("key on {}", app.cloud.server_name(&o.server));
    let parts = [
        Some(label.as_str()).filter(|l| *l != name),
        login.filter(|l| *l != name && !l.is_empty()),
        Some(&key),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn account_menu(app: &App, o: &Overview, name: &str) -> El {
    let look = app.look();
    let key = format!("sandboxes/more/{}", o.id);
    let anchor = key.clone();
    let button = Button::new(key.clone())
        .name(name)
        .icon(&lucide::ELLIPSIS)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .menu_open(app.menu(&key).is_some())
        .build(look);
    let button = menu_trigger(button, move |app: &mut App, _| {
        app.open_menu(anchor.clone(), At::Key(anchor.clone(), Side::Bottom))
    });
    if let Some(open) = app.menu(&key) {
        let (id, gone) = (o.id.clone(), o.id.clone());
        let replace = Item::new("Replace key").on_select(move |app: &mut App, _: &mut Tx| connect::replace(app, &id));
        let remove = Item::new("Remove").on_select(move |app: &mut App, _: &mut Tx| disconnect(app, &gone));
        let menu = Menu::new(key, open.at.clone(), vec![replace.into(), remove.into()])
            .width(128.0)
            .align_end()
            .ui_text();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    button
}

/// Every agent the sign-ins sandbox can hold a login for.
fn sign_ins(app: &App, o: &Overview) -> El {
    let look = app.look();
    let more = o.sign_ins.as_ref().map(added).unwrap_or_default();
    let mut rows = Vec::new();
    for &agent in SIGN_IN_AGENTS.iter().chain(&more) {
        let done = o.sign_ins.as_ref().and_then(|s| signed(s, agent));
        let id = o.id.clone();
        let button = sign_in_button(app, o, wire_name(agent), done.is_some())
            .on_press(move |app: &mut App| signin::open(app, &id, agent));
        let row = CardRow::new(agent_label(agent))
            .icon(IconTile::new(marks::agent(app, agent, 16.0)).build(look))
            .detail(signed_in_detail(done));
        rows.push(row.child(button).build(look).key(wire_name(agent)));
    }
    for agent in &o.acp_agents {
        let done = o.sign_ins.as_ref().and_then(|s| s.acp.get(&agent.id));
        let (id, own) = (o.id.clone(), agent.clone());
        let button = sign_in_button(app, o, &format!("acp:{}", agent.id), done.is_some())
            .on_press(move |app: &mut App| acp::open(app, &id, own.clone()));
        let row = CardRow::new(agent.label.clone())
            .icon(IconTile::new(marks::acp_agent(app, agent, 16.0)).build(look))
            .detail(signed_in_detail(done));
        rows.push(row.child(button).build(look).key(format!("acp:{}", agent.id)));
    }
    let action = row()
        .items_center()
        .gap(8.0)
        .children(upkeep(app, o))
        .children(add_agent(app, o, &more));
    Section::new("Sign-ins")
        .action(action)
        .child(card(look, rows))
        .build(look)
}

/// The sign-ins sandbox's own update: under way, or there to take.
fn upkeep(app: &App, o: &Overview) -> Option<El> {
    let look = app.look();
    if o.home.as_ref().is_some_and(|h| h.updating) {
        return Some(spinner(14.0, look.c.muted_foreground));
    }
    let latest = app.part::<State>().and_then(|s| s.latest.as_deref());
    let (label, name) = match o.home_behind(latest) {
        Some(newer) => (newer, format!("Update Dray to {newer}")),
        None if offers_home_agents(o.home.as_ref()) => (UPDATE_AGENTS, UPDATE_AGENTS.into()),
        None => return None,
    };
    let id = o.id.clone();
    let chip = update_chip(app, format!("sandboxes/update/{id}"), label, name);
    Some(chip.on_press(move |app: &mut App| update_home(app, &id)))
}

/// Something newer to take, as Settings › Servers' row offers a newer release.
fn update_chip(app: &App, key: String, label: &str, name: String) -> El {
    let look = app.look();
    let ink = look.c.accent_mention;
    let style = TextStyle {
        size: 12.8,
        line_height: 20.0,
        ..type_::medium(type_::UI)
    };
    let chip = row()
        .key(key)
        .role("button")
        .label(name)
        .h(28.0)
        .pl(8.0)
        .pr(10.0)
        .gap(4.0)
        .center()
        .radius(radius::MD)
        .fill(fade(ink, 0.15))
        .hover_fill(fade(ink, 0.25))
        .cursor(Cursor::Pointer)
        .press_offset(0.0, 1.0)
        .child(icon(&lucide::ARROW_UP_FROM_LINE, 14.0).color(ink))
        .child(text(label).font(style).color(ink));
    focus_ring(look, chip)
}

fn sign_in_button(app: &App, o: &Overview, agent: &str, done: bool) -> El {
    Button::new(format!("sandboxes/sign-in/{}/{agent}", o.id))
        .label(if done { "Change" } else { "Sign in" })
        .variant(Variant::Outline)
        .size(Size::Sm)
        .build(app.look())
}

/// Add agent: a menu of the ones without a row yet, picked to sign that one in.
fn add_agent(app: &App, o: &Overview, added: &[SignInAgent]) -> Option<El> {
    let agents: Vec<_> = more_agents_on(app, &o.server).filter(|a| !added.contains(a)).collect();
    if agents.is_empty() {
        return None;
    }
    let look = app.look();
    let key = format!("sandboxes/add-agent/{}", o.id);
    let anchor = key.clone();
    let button = Button::new(key.clone())
        .label("Add agent")
        .icon(&lucide::PLUS)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .menu_open(app.menu(&key).is_some())
        .build(look);
    let button = menu_trigger(button, move |app: &mut App, _| {
        app.open_menu(anchor.clone(), At::Key(anchor.clone(), Side::Bottom))
    });
    if let Some(open) = app.menu(&key) {
        let items = agents.into_iter().map(|agent| {
            let id = o.id.clone();
            Item::new(agent_label(agent))
                .lead(marks::agent(app, agent, 16.0).mr(2.0))
                .on_select(move |app: &mut App, _: &mut Tx| signin::open(app, &id, agent))
                .into()
        });
        let menu = Menu::new(key, open.at.clone(), items.collect())
            .width(200.0)
            .align_end()
            .ui_text();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    Some(button)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::connected_boat;
    use crate::state::overview;

    #[test]
    fn an_account_says_what_its_name_does_not() {
        let mut app = App::bare();
        connected_boat(&mut app);
        open(&mut app);
        let o = overview(&app, "boat").unwrap();
        let detail = |name| account_detail(&app, o, name);
        let key = format!("key on {}", app.cloud.server_name("local"));
        assert_eq!(detail("Acme"), format!("Boat · ada@acme.dev · {key}"));
        assert_eq!(detail("ada@acme.dev"), format!("Boat · {key}"));
        assert_eq!(detail("Boat"), format!("ada@acme.dev · {key}"));
    }
}
