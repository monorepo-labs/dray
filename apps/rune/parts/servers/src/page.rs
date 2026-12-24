//! `ServersSettings.tsx`: a card per org, a row per server, and the notes under them.

use rune::{El, Icon, Key, KeyEvent, Side, Tx, col, icon, row};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Entry, Item, Look, Menu, Size, Variant, input, menu_trigger, spinner, switch};
use ui_base::servers::kept::unfinished_warning;
use ui_base::servers::orgs::{OrgFilter, connects_via, group_by_org};
use ui_base::{Action, App, Place, ServerAsk, Tailscale, fade, type_};
use ui_settings_rows::{CardRow, IconTile, Section, card, command_chip, header_action, note, notes, org_badge};

use crate::model::{BoatPhase, Fix, Kind, LOCAL, LinkState, LinkedOrg, Listed, MACHINE, ServerInfo, Status, dot};
use crate::remote;
use crate::rows::{self, glyph_button, line, word_button, wrong};
use crate::said::state_of;
use crate::state::{self, Confirm, PageState, Update, page, page_mut, servers};

/// `on_press` with the server's id.
fn on(id: &str, f: impl Fn(&mut App, &str, &mut Tx) + 'static) -> impl Fn(&mut App, &mut Tx) + 'static {
    let id = id.to_string();
    move |app, tx| f(app, &id, tx)
}

/// The page's body.
pub fn body(app: &App) -> El {
    let look = app.look();
    header_action(header(app));
    let blank = PageState::default();
    let page = page(app).unwrap_or(&blank);
    let orgs = state::orgs(app);
    let groups = group_by_org(state::ids(app), |id| state::org_of(app, id), &orgs);
    let cards = groups.into_iter().filter(|g| page.filter.shows(g)).map(|group| {
        let title = group.org.as_ref().map_or("No organization", |o| o.name.as_str());
        let rows = group.items.iter().filter_map(|id| match id.as_str() {
            LOCAL => Some(this_machine(app, page, &orgs)),
            _ => servers(app)
                .iter()
                .find(|s| s.id == *id)
                .map(|s| remote_row(app, page, s, &orgs)),
        });
        let key = group.org.as_ref().map_or("none", |o| o.id.as_str());
        Section::new(title)
            .icon(org_badge(look, group.org.as_ref()))
            .child(card(look, rows))
            .build(look)
            .key(format!("servers/org/{key}"))
    });
    col()
        .key("servers/page")
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        // React swaps a row's controls and lines with nothing between.
        .instant_changes()
        .children(cards)
        .child(foot(app))
        // After the notes: "End-to-end encrypted" is true of servers, not of these.
        .children(app.draw(Place::Assistants))
        .on_mount(|app: &mut App, _: &mut Tx| state::mount(app))
        .on_unmount(state::unmount)
}

/// The three things worth knowing about the whole page, and the way to the
/// Tailscale guide, whatever Remote is doing.
fn foot(app: &App) -> El {
    let look = app.look();
    let plain = [
        note(
            look,
            &dray::SHARE,
            "Shared servers go down when the server sharing them is off",
        ),
        note(look, &lucide::LOCK, "End-to-end encrypted"),
        note(look, &lucide::SPARKLE, "You can also ask your bot to add servers"),
    ];
    let guide = app.draw(Place::Tailscale(Tailscale::Note));
    notes(plain.into_iter().chain(guide.map(|e| note(look, &dray::TAILNET, e))))
}

// ── the heading's controls ───────────────────────────────────────────────────

const FILTER: &str = "servers/filter";

/// What hangs beside the page's title: the org filter and Add server.
fn header(app: &App) -> El {
    let look = app.look();
    let orgs = state::orgs(app);
    let filter = page(app).map(|p| p.filter.clone()).unwrap_or_default();
    let label = match &filter {
        OrgFilter::All => "All organizations",
        OrgFilter::Unlinked => "No organization",
        OrgFilter::Org(id) => orgs.iter().find(|o| o.id == *id).map_or("", |o| o.name.as_str()),
    };
    let open = app.menu(FILTER);
    let trigger = Button::new(FILTER)
        .label(label)
        .trailing(icon(&lucide::CHEVRON_DOWN, 14.0).color(look.c.muted_foreground))
        .variant(Variant::Outline)
        .size(Size::Sm)
        .menu_open(open.is_some())
        .build(look)
        .pr(9.0);
    let trigger = menu_trigger(trigger, |app: &mut App, _| {
        app.open_menu(FILTER, At::Key(FILTER.into(), Side::Bottom))
    });
    if let Some(open) = open {
        filter_menu(app, &open.at, &orgs, &filter);
    }
    let add = Button::new("servers/add")
        .label("Add server")
        .icon(&lucide::PLUS)
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.act(Action::Server(ServerAsk::Add(orgs.clone())), tx);
        });
    row().items_center().gap(8.0).child(trigger).child(add)
}

fn check(look: &Look) -> El {
    icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground"))
}

fn filter_menu(app: &App, at: &At, orgs: &[LinkedOrg], filter: &OrgFilter) {
    let look = app.look();
    let item = |to: OrgFilter, mark: Option<El>, words: &str| {
        let mut item = Item::new(words);
        if let Some(mark) = mark {
            item = item.lead(mark);
        }
        if *filter == to {
            item = item.trail(check(look));
        }
        Entry::from(item.on_select(move |app: &mut App, _: &mut Tx| page_mut(app).filter = to.clone()))
    };
    let mut entries = vec![item(OrgFilter::All, None, "All organizations")];
    entries.extend(
        orgs.iter()
            .map(|o| item(OrgFilter::Org(o.id.clone()), Some(org_badge(look, Some(o))), &o.name)),
    );
    entries.push(item(
        OrgFilter::Unlinked,
        Some(org_badge(look, None)),
        "No organization",
    ));
    entries.push(Entry::Separator);
    let plus = icon(&lucide::PLUS, 14.0).color(look.var("--popover-foreground"));
    entries.push(
        Item::new("New organization")
            .lead(plus)
            .on_select(|app: &mut App, tx: &mut Tx| state::new_org(app, tx))
            .into(),
    );
    let menu = Menu::new(format!("{FILTER}/menu"), at.clone(), entries)
        .align_end()
        .auto_width()
        .min_width(192.0);
    app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
}

// ── a row ────────────────────────────────────────────────────────────────────

/// The ⋯ of a row, and its menu while that is open. An item may put focus
/// somewhere new, so the menu never hands it back to ⋯.
fn row_menu(app: &App, id: &str, name: &str, entries: impl FnOnce() -> Vec<Entry<App>>) -> El {
    let look = app.look();
    let key = format!("servers/{id}/menu");
    if let Some(open) = app.menu(&key) {
        let menu = Menu::new(format!("{key}/list"), open.at.clone(), entries())
            .align_end()
            .auto_width()
            .min_width(176.0)
            .no_focus_return()
            .submenus(open.sub.clone(), |app: &mut App, sub| {
                if let Some(menu) = &mut app.menu {
                    menu.sub = sub;
                }
            });
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let more = Button::new(key.clone())
        .name(format!("{name} options"))
        .icon(&lucide::MORE_HORIZONTAL)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .menu_open(app.menu(&key).is_some())
        .build(look);
    menu_trigger(more, move |app: &mut App, _| {
        app.open_menu(key.clone(), At::Key(key.clone(), Side::Bottom));
    })
}

fn item(id: &str, words: impl Into<String>, f: impl Fn(&mut App, &str, &mut Tx) + 'static) -> Item<App> {
    Item::new(words).on_select(on(id, f))
}

/// Move to and Unlink. Moving goes through the site's approve page, opened
/// with the org picked.
fn org_items(app: &App, id: &str, orgs: &[LinkedOrg]) -> Vec<Entry<App>> {
    let look = app.look();
    let current = state::org_of(app, id);
    let mut moves: Vec<Entry<App>> = orgs
        .iter()
        .map(|org| {
            let here = current.as_ref().is_some_and(|c| c.id == org.id);
            let to = org.id.clone();
            let mut item = item(id, &org.name, move |app, id, _| {
                state::link_to(app, id, Some(to.clone()));
            });
            item = item.lead(org_badge(look, Some(org))).disabled(here);
            if here { item.trail(check(look)) } else { item }.into()
        })
        .collect();
    if moves.is_empty() {
        moves.push(item(id, "Pick on drayhq.com…", |app, id, _| state::link_to(app, id, None)).into());
    }
    let mut out = vec![Item::new("Move to").submenu(moves).submenu_min_width(176.0).into()];
    if let Some(org) = current {
        out.push(item(id, format!("Unlink from {}", org.name), state::ask_unlink).into());
    }
    out
}

/// The question a ⋯ item asked, in place of the row's controls.
fn asking(look: &Look, id: &str, verb: &str, busy: bool) -> El {
    rows::Confirm {
        server: id,
        key: state::ask_key(id),
        verb,
        lead: None,
        busy,
        quiet: false,
        wrap: false,
        keep: |app, _, _| page_mut(app).confirming = None,
        go: |app, _, _| state::confirm(app),
    }
    .build(look)
}

/// A link waiting on approval in the browser outranks everything else the row
/// would say, since the reader is the one it waits on.
fn pending_line(look: &Look, link: Option<&LinkState>) -> Option<El> {
    let pending = link?.pending.as_ref()?;
    Some(line(
        look,
        format!("Waiting for approval in the browser · {}", pending.code),
    ))
}

fn cancel_link(look: &Look, id: &str, link: Option<&LinkState>) -> Option<El> {
    link?.pending.as_ref()?;
    let button = Button::new(format!("servers/{id}/link-cancel"))
        .label("Cancel")
        .variant(Variant::Ghost);
    Some(word_button(look, button).on_press(on(id, |app, id, _| state::cancel_link(app, id))))
}

fn link_error<'a>(page: &'a PageState, id: &str) -> Option<&'a str> {
    let kept = || page.links.get(id)?.error.as_ref();
    page.link_errors.get(id).or_else(kept).map(String::as_str)
}

/// The lock on a row while its server's vault is locked, which opens the
/// unlock fields under it.
fn vault_lock(app: &App, page: &PageState, id: &str, connected: bool) -> Option<El> {
    if !connected || !ui_vault::locked(app, id) {
        return None;
    }
    let button = Button::new(format!("servers/{id}/vault"))
        .label("Vault locked")
        .icon(&lucide::LOCK)
        .variant(Variant::Secondary);
    let button = glyph_button(app.look(), button).expanded(unlocking(page, id));
    Some(button.on_press(on(id, |app, id, _| {
        let row = page_mut(app).row(id);
        row.unlocking = !row.unlocking;
    })))
}

fn unlocking(page: &PageState, id: &str) -> bool {
    page.rows.get(id).is_some_and(|r| r.unlocking)
}

fn vault_fields(app: &App, page: &PageState, id: &str) -> Option<El> {
    (unlocking(page, id) && ui_vault::locked(app, id))
        .then(|| ui_vault::unlock_form(app, &format!("servers/{id}/unlock"), id, true).max_w(384.0))
}

/// What Tailscale still wants there, while Remote waits on it.
fn need(app: &App, page: &PageState, id: &str) -> Option<El> {
    let remote = page.remotes.get(id).filter(|r| r.on && r.tailscale == Some(true))?;
    app.draw(Place::Tailscale(Tailscale::Need(id, remote.need.as_ref()?)))
}

/// This machine's own server. No switch, no Rename, no Remove: it is the app itself.
fn this_machine(app: &App, page: &PageState, orgs: &[LinkedOrg]) -> El {
    let look = app.look();
    let (status, down) = state::local_status(app);
    let connected = status == Status::Connected;
    let link = page.links.get(LOCAL);
    let detail = match pending_line(look, link) {
        Some(pending) => vec![pending],
        None => {
            let doing = || remote::status_line(look, page.remotes.get(LOCAL).filter(|_| connected)?);
            let first = down.map(|why| wrong(look, why)).or_else(doing);
            let error = link_error(page, LOCAL).map(|e| line(look, e));
            let said: Vec<El> = first.into_iter().chain(error).collect();
            // React's line under the name is there even with nothing to say, and
            // its gap lifts the name a pixel.
            if said.is_empty() { vec![rune::el()] } else { said }
        }
    };
    let name = format!("This {MACHINE}");
    let controls = if page.confirming == Some(Confirm::Unlink(LOCAL.into())) {
        vec![asking(look, LOCAL, "Unlink", false)]
    } else {
        let mut out: Vec<El> = cancel_link(look, LOCAL, link).into_iter().collect();
        out.extend(vault_lock(app, page, LOCAL, connected));
        if connected {
            out.extend(remote::controls(app, LOCAL, &format!("this {MACHINE}"), None));
            out.push(row_menu(app, LOCAL, &name, || org_items(app, LOCAL, orgs)));
        }
        out
    };
    let need = need(app, page, LOCAL).filter(|_| connected);
    let tile = IconTile::new(&dray::LAPTOP).status(dot(status));
    let mut row = CardRow::new(name)
        .icon(tile.build(look))
        .asking(turning_off(page, LOCAL))
        .children(controls);
    row = detail.into_iter().fold(row, CardRow::detail);
    let below = need.into_iter().chain(vault_fields(app, page, LOCAL));
    below.fold(row, CardRow::below).build(look).key("servers/local")
}

fn turning_off(page: &PageState, id: &str) -> bool {
    page.rows.get(id).is_some_and(|r| r.turning_off)
}

const fn kind_icon(kind: Kind) -> &'static Icon {
    match kind {
        Kind::Mac => &dray::MAC,
        Kind::Linux => &dray::LINUX,
        Kind::Windows => &dray::WINDOWS,
        Kind::Boat => &dray::BOAT,
        Kind::Cloud => &dray::CLOUD,
        Kind::Server => &dray::SERVERS,
    }
}

fn remote_row(app: &App, page: &PageState, server: &ServerInfo, orgs: &[LinkedOrg]) -> El {
    let look = app.look();
    let id = server.id.as_str();
    let connected = server.connected();
    let blank = Update::default();
    let update = page.updates.get(id).unwrap_or(&blank);
    let link = page.links.get(id);
    let verb = match &page.confirming {
        Some(Confirm::Remove(of)) if of == id => Some("Remove"),
        Some(Confirm::Unlink(of)) if of == id => Some("Unlink"),
        _ => None,
    };
    let unfinished = page.unfinished.get(id);

    let mut detail = match pending_line(look, link) {
        Some(pending) => vec![pending],
        None => {
            let error = link_error(page, id).map(|e| line(look, e));
            std::iter::once(route_line(look, server, app.now))
                .chain(error)
                .collect()
        }
    };
    detail.extend(fix(app, page, server));

    let mut below = Vec::new();
    if verb == Some("Remove") {
        let warning = unfinished.and_then(|titles| unfinished_warning(titles));
        below.extend(warning.map(|w| line(look, w)));
    }
    if connected {
        below.extend(page.remotes.get(id).and_then(|r| remote::status_line(look, r)));
        below.extend(need(app, page, id));
    }
    below.extend(vault_fields(app, page, id));
    below.extend(update_line(look, server, update));

    let controls = match verb {
        Some(verb) => vec![asking(look, id, verb, verb == "Remove" && unfinished.is_none())],
        None => controls(app, page, server, update, orgs),
    };
    let status = server.on.then(|| dot(server.status));
    let tile = IconTile::new(kind_icon(server.kind)).status(status).dim(!server.on);
    let mut row = CardRow::new(&*server.name)
        .icon(tile.build(look))
        .dim(!server.on)
        .asking(turning_off(page, id))
        .children(controls);
    row = detail.into_iter().fold(row, CardRow::detail);
    let built = below.into_iter().fold(row, CardRow::below).build(look);
    let key = format!("servers/{id}");
    match &page.renaming {
        // Kept laid out under the field, hidden, so renaming moves nothing.
        Some((of, name)) if of == id => rune::el()
            .key(key)
            .w_full()
            .child(built.opacity(0.0).inert())
            .child(rename_field(look, server, name)),
        _ => rune::el().key(key).w_full().child(built),
    }
}

/// How a server connects, then what its switch and dot leave unsaid.
fn route_line(look: &Look, server: &ServerInfo, now: i64) -> El {
    let route = connects_via(server);
    let Some((said, failed)) = state_of(server, now) else {
        return line(look, route);
    };
    let start = route.len() + " · ".len();
    let words = format!("{route} · {said}");
    let end = words.len();
    let e = line(look, words);
    if failed {
        e.spans(vec![rune::Span::new(start, end).color(look.c.destructive)])
    } else {
        e
    }
}

/// What the reader can do about a failed connect, under why it failed.
fn fix(app: &App, page: &PageState, server: &ServerInfo) -> Option<El> {
    let look = app.look();
    let id = server.id.as_str();
    match server.fix.as_ref()? {
        Fix::Copy { command } => Some(command_chip(app, &format!("servers/{id}/fix"), command)),
        Fix::TrustHost { .. } => {
            let button = Button::new(format!("servers/{id}/host-key"))
                .label("Check the host key")
                .variant(Variant::Secondary);
            Some(word_button(look, button).on_press(on(id, state::check_host_key)))
        }
        Fix::NewAddress => Some(address_field(look, page, id)),
        Fix::Install => None,
    }
}

/// The tunnel's new address: the token is kept, so it is all the row needs.
fn address_field(look: &Look, page: &PageState, id: &str) -> El {
    let blank = state::Row::default();
    let row_ = page.rows.get(id).unwrap_or(&blank);
    let held = row_.address_busy || row_.address.text.trim().is_empty();
    let (bound, sent) = (id.to_string(), id.to_string());
    let field = input(
        look,
        &format!("servers/{id}/address"),
        &row_.address,
        "wss://…relay.drayhq.com",
        |e| {
            // It takes the quiet ink of the row's lines, as an `<input>` does.
            e.label("New address")
                .color(look.c.muted_foreground)
                .on_edit(move |app: &mut App| &mut page_mut(app).row(&bound).address)
                .on_submit(move |app: &mut App, _: &mut Tx| state::save_address(app, &sent))
        },
    );
    let button = Button::new(format!("servers/{id}/address-save"))
        .label(if row_.address_busy { "Connecting…" } else { "Connect" })
        .variant(Variant::Secondary)
        .disabled(held);
    let mut button = word_button(look, button);
    if !held {
        button = button.on_press(on(id, |app, id, _| state::save_address(app, id)));
    }
    let error = row_.address_error.as_ref().map(|e| wrong(look, e).font(type_::UI));
    col()
        .max_w_full()
        .gap(6.0)
        .child(row().gap(6.0).child(field.w(ADDRESS_WIDTH).shrink()).child(button))
        .children(error)
}

/// An `<input>`'s own width at 14px, which nothing in React sets.
const ADDRESS_WIDTH: f32 = 213.0;

/// Over the row while its server is renamed.
fn rename_field(look: &Look, server: &ServerInfo, name: &rune::TextEdit) -> El {
    let placeholder = server.ssh.as_ref().unwrap_or(&server.url);
    let text = state::rename_field(&server.id);
    let key = text.strip_suffix("/text").unwrap_or(&text);
    let field = input(look, key, name, placeholder, |e| {
        rows::auto_focus(e, text.clone())
            .label(format!("Rename {}", server.name))
            .on_edit_opt(rune::edit_access_opt(|app: &mut App| {
                page_mut(app).renaming.as_mut().map(|(_, name)| name)
            }))
            .on_submit(|app: &mut App, _: &mut Tx| state::commit_rename(app))
            .on_input_key(|app: &mut App, key: &KeyEvent, _: &mut Tx| {
                let out = key.key == Key::Escape;
                if out {
                    page_mut(app).renaming = None;
                }
                out
            })
    });
    let ui = |b: Button| b.font(type_::medium(type_::UI)).build(look);
    let cancel = Button::new(format!("{key}/cancel"))
        .label("Cancel")
        .variant(Variant::Ghost);
    let save = Button::new(format!("{key}/save")).label("Save");
    col()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .justify_center()
        .px(8.0)
        .child(
            row()
                .items_center()
                .gap(8.0)
                .child(field.grow(1.0).shrink())
                .child(ui(cancel).on_press(|app: &mut App, _: &mut Tx| page_mut(app).renaming = None))
                .child(ui(save).on_press(|app: &mut App, _: &mut Tx| state::commit_rename(app))),
        )
}

fn controls(app: &App, page: &PageState, server: &ServerInfo, update: &Update, orgs: &[LinkedOrg]) -> Vec<El> {
    let look = app.look();
    let id = server.id.as_str();
    let connected = server.connected();
    let key = |what: &str| format!("servers/{id}/{what}");
    let mut out: Vec<El> = cancel_link(look, id, page.links.get(id)).into_iter().collect();

    // A newer release on its channel: one press updates it. Another machine's
    // Dray app follows that app's updater, so its line says so instead.
    let offer = server.latest.as_ref();
    if let Some(latest) = offer.filter(|_| connected && !server.app && !server.restarting) {
        let mention = look.c.accent_mention;
        let mut chip = Button::new(key("update"))
            .label(latest)
            .name(format!("Update to {latest}"))
            .variant(Variant::Ghost)
            .ink(mention)
            .disabled(update.busy);
        chip = if update.busy {
            chip.leading(spinner(14.0, mention))
        } else {
            chip.icon(&lucide::ARROW_UP_FROM_LINE)
        };
        let chip = glyph_button(look, chip)
            .fill(fade(mention, 0.15))
            .hover_fill(fade(mention, 0.25));
        out.push(if update.busy {
            chip
        } else {
            chip.on_press(on(id, |app, id, _| state::update_server(app, id)))
        });
    }
    if server.boat.as_ref().is_some_and(|b| b.phase == BoatPhase::Stopped) {
        let resume = Button::new(key("resume")).label("Resume").variant(Variant::Secondary);
        out.push(word_button(look, resume).on_press(on(id, |app, id, _| state::resume(app, id))));
    }
    if server.on && server.status == Status::Disconnected && !server.asleep() {
        let retry = Button::new(key("retry"))
            .label("Retry")
            .icon(&lucide::ROTATE_CW)
            .variant(Variant::Secondary);
        out.push(glyph_button(look, retry).on_press(on(id, state::retry)));
    }
    out.extend(vault_lock(app, page, id, connected));
    if connected {
        let reached_at = server.ssh.is_none().then_some(server.url.as_str());
        out.extend(remote::controls(app, id, "this server", reached_at));
    }
    out.push(row_menu(app, id, &server.name, || {
        menu_items(app, server, update, orgs)
    }));
    let on_ = server.on;
    out.push(
        switch(look, &key("on"), &format!("Connect to {}", server.name), on_)
            .on_press(on(id, move |app, id, _| state::set_on(app, id, !on_))),
    );
    out
}

fn menu_items(app: &App, server: &ServerInfo, update: &Update, orgs: &[LinkedOrg]) -> Vec<Entry<App>> {
    let id = server.id.as_str();
    let mut out: Vec<Entry<App>> = vec![item(id, "Rename", state::rename).into()];
    if server.connected() {
        out.extend(org_items(app, id, orgs));
        out.push(item(id, "Check for updates", |app, id, _| state::check_update(app, id)).into());
    }
    if state::updates_agents(server, update) {
        out.push(item(id, "Update agents", |app, id, _| state::update_agents(app, id)).into());
    }
    let beta = if server.beta { "Leave beta" } else { "Join beta" };
    out.push(item(id, beta, |app, id, _| state::flip_beta(app, id)).into());
    out.push(Entry::Separator);
    out.push(item(id, "Remove", state::ask_remove).danger().into());
    out
}

/// A server's update on a line of its own: a check and its answer, another
/// machine's Dray app being behind, then Restart now once the new release has
/// landed and the server waits on its agents.
fn update_line(look: &Look, server: &ServerInfo, update: &Update) -> Option<El> {
    let id = server.id.as_str();
    let connected = server.connected();
    let behind = server.latest.as_ref().filter(|_| connected && server.app);
    let restarting = connected && server.restarting;
    if !update.checking && update.said.is_none() && !restarting && behind.is_none() {
        return None;
    }
    // A sentence of the reader's own action outranks the standing label.
    let label = |standing: &str| {
        line(look, update.said.as_deref().unwrap_or(standing))
            .grow(1.0)
            .shrink()
    };
    let quiet = |what: &str, words: &str| {
        Button::new(format!("servers/{id}/{what}"))
            .label(words)
            .variant(Variant::Ghost)
            .muted()
    };
    let e = row().min_h(28.0).items_center().gap(6.0);
    Some(if update.checking {
        e.child(spinner(14.0, look.c.muted_foreground).shrink_by(0.0))
            .child(label("Checking for updates…"))
    } else if restarting {
        let e = e.child(label("Updated. Restarts once its agents finish."));
        if update.asking {
            let ask = rows::Confirm {
                server: id,
                key: state::restart_key(id),
                verb: "Restart",
                lead: Some("Stops running agents."),
                busy: false,
                quiet: true,
                wrap: false,
                keep: |app, id, _| page_mut(app).update(id).asking = false,
                go: |app, id, _| state::restart(app, id),
            };
            e.child(ask.build(look))
        } else {
            let now = quiet("restart", "Restart now").icon(&lucide::ROTATE_CW);
            e.child(word_button(look, now).on_press(on(id, state::ask_restart)))
        }
    } else if let Some(latest) = behind {
        let standing = format!("v{latest} is out · update Dray on that {MACHINE}");
        e.child(label(&standing)).child(
            word_button(look, quiet("ignore", "Ignore")).on_press(on(id, |app, id, _| state::ignore_update(app, id))),
        )
    } else {
        e.child(label(""))
    })
}
