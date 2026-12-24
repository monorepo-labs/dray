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
mod method;
mod picks;
mod rows;
pub mod state;
#[cfg(test)]
mod tests;

use rune::{El, Side, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Item, Menu, Size, Variant, spinner};
use ui_base::{App, Part, Place, Value, type_};

pub use machines::{Held, Machine};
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
            Place::SettingsLead(TAB) => lead(app),
            Place::SettingsActions(TAB) => actions(app),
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
        if name == "acp_agents_changed" {
            state::reread_availability(app, machines::LOCAL);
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
    match tab(app) {
        Some(tab) => page.children(list::view(app, tab)),
        None => page,
    }
}

/// The form's way back, ahead of the page's title where a reader looks to get
/// out of something. It is also how the install dialog tells the form is up.
fn lead(app: &App) -> Option<El> {
    tab(app)?.form.as_ref()?;
    let back = Button::new("accounts/back")
        .name("Back")
        .icon(&lucide::ARROW_LEFT)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .build(app.look());
    Some(back.on_press(state::leave_form))
}

/// What acts on the whole tab. Gone while the form is up, when there is nothing to read again.
fn actions(app: &App) -> Option<El> {
    let look = app.look();
    let tab = tab(app)?;
    if tab.form.is_some() {
        return None;
    }
    let state = app.part::<State>()?;
    let servers = (!state.machines.is_empty() && !tab.only()).then(|| server_picker(app, tab));
    let busy = tab.busy();
    let refresh = Button::new("accounts/refresh")
        .name("Refresh")
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .disabled(busy)
        .lead(if busy {
            spinner(14.0, look.c.foreground)
        } else {
            icon(&lucide::REFRESH_CW, 14.0).color(look.c.foreground)
        })
        .build(look)
        .on_press(state::refresh);
    // A disabled button hears no pointer in React, so it says nothing.
    let refresh = if busy { refresh } else { refresh.help("Refresh") };
    Some(
        row()
            .gap(4.0)
            .items_center()
            .children(servers)
            .children((!tab.only()).then(|| acp::add_menu(app, tab)))
            .child(refresh),
    )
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
        .pr(9.0)
        .on_layout(|app: &mut App, [_, _, width, _]| state::state(app).picker_width = width)
        .on_press(|app: &mut App| app.open_menu(SERVER_MENU, At::Key(SERVER_MENU.into(), Side::Bottom)));
    if open {
        let ids = app.part::<State>().into_iter().flat_map(|s| &s.machines);
        let ids = std::iter::once(machines::LOCAL.to_string()).chain(ids.map(|m| m.id.clone()));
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
        )
        .wrap();
        let menu = match app.part::<State>().map(|s| s.picker_width) {
            Some(width) if width > 0.0 => menu.width(width.max(128.0)),
            _ => menu,
        };
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    button
}

/// A line of the tab that is only a failure.
fn failure(app: &App, why: &str) -> El {
    text(why).font(type_::UI).color(app.look().c.destructive).wrap().px(4.0)
}
