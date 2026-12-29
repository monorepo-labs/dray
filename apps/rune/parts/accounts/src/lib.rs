//! Settings' Agents tab: who each agent is signed in as and how to change it,
//! the agents added over ACP, and GitHub.
//!
//! Rows read and one form writes, so agents that can do different things draw
//! as one list. A pasted key goes to the agent's own store; every other way in
//! is a command run in a terminal, which sends nothing back, so the tab reads
//! again when the window or the list comes back.

mod acp;
mod data;
mod form;
mod launch;
mod list;
mod machines;
mod marks;
pub mod state;
#[cfg(test)]
mod tests;

use rune::{El, Side, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Item, Menu, Size, Variant, menu_trigger, spinner};
use ui_base::{App, Part, Place, Value, type_};
use ui_settings_rows::{header_action, header_lead};

use state::{State, Tab};

/// The tab's id.
const TAB: &str = "accounts";
const SERVER_MENU: &str = "accounts/server";

pub struct Accounts;

impl Part for Accounts {
    fn id(&self) -> &'static str {
        TAB
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::SettingsTab(TAB) => Some(body(app, None)),
            Place::ServerAgents(server) => Some(body(app, Some(server))),
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        // Perhaps onto other CLIs. Nobody has asked yet on the first one.
        if state::state(app).availability.contains_key(machines::LOCAL) {
            state::reread_availability(app, machines::LOCAL);
        }
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        let server = app.machines.from().to_string();
        let known = |app: &mut App| state::state(app).availability.contains_key(&server);
        match name {
            "acp_agents_changed" => state::reread_availability(app, &server),
            // This machine's own is `connected`.
            "live_state" if server != machines::LOCAL && known(app) => state::reread_availability(app, &server),
            _ => {}
        }
    }

    fn focus(&self, focused: bool, app: &mut App, _: &mut Tx) {
        if focused {
            state::focused(app);
        }
    }
}

fn tab(app: &App) -> Option<&Tab> {
    app.part::<State>()?.tab.as_ref()
}

/// The tab, or in the install dialog about `only` that server's agents alone.
fn body(app: &App, only: Option<&str>) -> El {
    let page = col()
        .key(only.map_or(TAB.into(), |server| format!("{TAB}/{server}")))
        .w_full()
        .gap(16.0);
    let (about, gone) = (only.map(String::from), only.map(String::from));
    let page = page
        .on_mount(move |app: &mut App, _: &mut Tx| state::open(app, about.as_deref()))
        .on_unmount(move |app: &mut App, _: &mut Tx| state::close(app, gone.as_deref()));
    let Some(tab) = tab(app) else { return page };
    if tab.form.is_some() {
        header_lead(back(app));
    } else {
        header_action(actions(app, tab));
    }
    page.children(list::view(app, tab))
}

/// The form's way back, ahead of the page's title where a reader looks to get
/// out of something. It is also how the install dialog tells the form is up.
fn back(app: &App) -> El {
    Button::new("accounts/back")
        .name("Back")
        .icon(&lucide::ARROW_LEFT)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .build(app.look())
        .on_press(state::leave_form)
}

/// What acts on the whole tab. Gone while the form is up, when there is nothing to read again.
fn actions(app: &App, tab: &Tab) -> El {
    let look = app.look();
    let remote = !app.machines.servers.list.is_empty();
    let servers = (remote && !tab.only()).then(|| server_picker(app, tab));
    let busy = tab.busy(app);
    let refresh = Button::new("accounts/refresh")
        .name("Refresh")
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .disabled(busy)
        .leading(if busy {
            spinner(14.0, look.c.foreground)
        } else {
            icon(&lucide::REFRESH_CW, 14.0).color(look.c.foreground)
        })
        .build(look)
        .on_press(state::refresh);
    // A disabled button hears no pointer in React, so it says nothing.
    let refresh = if busy { refresh } else { refresh.help("Refresh") };
    row()
        .gap(4.0)
        .items_center()
        .children(servers)
        .children((!tab.only()).then(|| acp::add_menu(app, tab)))
        .child(refresh)
}

/// Which machine the tab is about, drawn only once there is another.
fn server_picker(app: &App, tab: &Tab) -> El {
    let look = app.look();
    let name = machines::name(app, &tab.server);
    let open = app.menu(SERVER_MENU).is_some();
    let button = Button::new(SERVER_MENU)
        .label(&name)
        .name(format!("Accounts on {name}"))
        .trailing(icon(&lucide::CHEVRON_DOWN, 14.0).color(look.c.muted_foreground))
        .variant(Variant::Outline)
        .size(Size::Sm)
        .menu_open(open)
        .build(look)
        // `pr-2`, and the border Rune draws over the padding.
        .pr(9.0);
    if open {
        let others = app.machines.servers.list.iter().map(|s| s.id.clone());
        let ids = std::iter::once(machines::LOCAL.to_string()).chain(others);
        let entries = ids.map(|id| {
            let mut item = Item::new(machines::name(app, &id));
            if id == tab.server {
                item = item.trail(icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground")));
            }
            item.on_select(move |app: &mut App, _: &mut Tx| state::set_server(app, &id))
                .into()
        });
        let menu = Menu::new(
            "accounts/server-menu",
            At::Key(SERVER_MENU.into(), Side::Bottom),
            entries.collect(),
        );
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    opens(button, SERVER_MENU, |_| {})
}

/// Wires `button` to the menu under it, `key` naming both. `also` runs as it opens.
fn opens(button: El, key: &str, also: impl Fn(&mut App) + 'static) -> El {
    let key = key.to_string();
    menu_trigger(button, move |app: &mut App, _: &mut Tx| {
        app.open_menu(key.clone(), At::Key(key.clone(), Side::Bottom));
        also(app);
    })
}

/// A line of the tab that is only a failure, `of` naming what failed.
fn failure(app: &App, of: &str, why: &str) -> El {
    text(why)
        .key(format!("accounts/{of}-failed"))
        .font(type_::UI)
        .color(app.look().c.destructive)
        .wrap()
        .px(4.0)
}
