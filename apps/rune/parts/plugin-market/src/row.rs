use dray_core::byo_boat::market::PluginListing;
use rune::image::SurfaceFit;
use rune::{El, Icon, Tx, el, icon, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Button, Look, Size, Variant, spinner};
use ui_base::{Action, App, type_};
use ui_plugins::count_label;

use crate::rows::{CardRow, icon_tile};
use crate::state;

/// A listing's own mark on its tile, or a plug.
pub fn listing_icon(app: &App, listing: &PluginListing) -> El {
    let look = app.look();
    let mark = match listing.icon.as_deref().filter(|url| !url.is_empty()) {
        Some(url) => {
            let mark = el().size(20.0, 20.0);
            match ui_plugins::market(app).and_then(|m| m.pictures.icon(url)) {
                Some(pixels) => mark.pixels_fit(pixels, SurfaceFit::Fit),
                None => mark,
            }
        }
        None => icon(&dray::PLUGIN, 16.0).color(look.c.foreground),
    };
    icon_tile(look, mark)
}

/// A ghost button that is a glyph alone, its name in a tooltip.
pub fn icon_button(look: &Look, key: String, tip: impl Into<String>, glyph: &'static Icon) -> El {
    let tip = tip.into();
    Button::new(key)
        .name(tip.clone())
        .icon(glyph)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look)
        .help(tip)
}

/// Who made it, as their GitHub face and login, and its installs.
fn meta(app: &App, listing: &PluginListing) -> El {
    let look = app.look();
    let face = el().size(14.0, 14.0).radius(7.0).fill(look.c.muted);
    let face = match ui_plugins::market(app).and_then(|m| m.pictures.face(&listing.author)) {
        Some(pixels) => face.pixels_fit(pixels, SurfaceFit::Fill),
        None => face,
    };
    let author = text(listing.author.clone())
        .font(type_::XS)
        .color(look.c.muted_foreground)
        .truncate()
        .shrink();
    row()
        .items_center()
        .gap(12.0)
        .child(row().shrink().items_center().gap(4.0).child(face).child(author))
        .children(count_label(look, listing.installs))
}

/// One listing: Install, or once installed a mark saying so, an update where
/// the listing has moved on, and remove.
pub fn draw(app: &App, listing: &PluginListing, server: &str) -> El {
    let look = app.look();
    let name = &listing.name;
    let state = state::row(app, name);
    let market = ui_plugins::market(app);
    let copy = market.and_then(|m| m.installed.on(server, name));
    let key = |what: &str| format!("plugin-market/row/{name}/{what}");

    let controls = if state.busy {
        vec![spinner(16.0, look.c.foreground)]
    } else if let Some(listed) = copy {
        if state.removing {
            vec![confirm(app, listing)]
        } else {
            let keyed = market.is_some_and(|m| m.installed.connected(server, name));
            // One from a folder or git says no commit, so it is offered no update.
            let behind = listed.is_some_and(|at| at != listing.commit);
            installed(app, listing, server, keyed, behind)
        }
    } else {
        let listing = listing.clone();
        let install = Button::new(key("install")).label("Install").size(Size::Sm).build(look);
        vec![install.on_press(move |app: &mut App, _: &mut Tx| state::ask(app, listing.clone()))]
    };
    let error = |e: String| text(e).font(type_::XS).color(look.c.destructive).wrap();
    CardRow {
        icon: Some(listing_icon(app, listing)),
        title: listing.title.clone(),
        detail: Some(meta(app, listing)),
        controls,
        below: state.error.filter(|e| !e.is_empty()).map(error),
    }
    .build(look, &format!("plugin-market/row/{name}"))
}

fn installed(app: &App, listing: &PluginListing, server: &str, keyed: bool, behind: bool) -> Vec<El> {
    let look = app.look();
    let name = listing.name.clone();
    let key = |what: &str| format!("plugin-market/row/{name}/{what}");
    let mut controls = Vec::new();
    if !keyed {
        let id = name.clone();
        controls.push(
            Button::new(key("connect"))
                .label("Connect")
                .variant(Variant::Ghost)
                .size(Size::Sm)
                .build(look)
                .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::ConnectSandbox(id.clone()), tx)),
        );
    }
    if behind {
        let listing = listing.clone();
        let sha: String = listing.commit.chars().take(7).collect();
        controls.push(
            icon_button(look, key("update"), format!("Update to {sha}"), &dray::REFRESH)
                .on_press(move |app: &mut App, _: &mut Tx| state::update(app, &listing)),
        );
    }
    let id = name.clone();
    controls.push(
        icon_button(look, key("remove"), "Remove", &lucide::TRASH2)
            .on_press(move |app: &mut App, _: &mut Tx| state::set_removing(app, &id, true)),
    );
    controls.push(
        row()
            .key(key("installed"))
            .role("img")
            .label("Installed")
            .size(28.0, 28.0)
            .center()
            .child(icon(&dray::CHECK, 16.0).color(look.c.accent_add))
            .help(format!("Installed on {}", state::server_name(app, server))),
    );
    controls
}

/// `InRowConfirm.tsx`'s Confirm, then an X to keep the row.
fn confirm(app: &App, listing: &PluginListing) -> El {
    let look = app.look();
    let (id, kept) = (listing.name.clone(), listing.name.clone());
    let title = &listing.title;
    let yes = Button::new(format!("plugin-market/row/{id}/confirm"))
        .label("Confirm")
        .name(format!("Remove {title}"))
        .variant(Variant::Destructive)
        .size(Size::Sm)
        .build(look);
    let no = Button::new(format!("plugin-market/row/{id}/keep"))
        .name(format!("Keep {title}"))
        .icon(&lucide::X)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look);
    row()
        .items_center()
        .gap(4.0)
        .child(yes.on_press(move |app: &mut App, _: &mut Tx| state::remove(app, &id)))
        .child(no.on_press(move |app: &mut App, _: &mut Tx| state::set_removing(app, &kept, false)))
}
