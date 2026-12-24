use rune::{El, Side, Tx, el, icon, row};
use ui_base::App;
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Entry, Item, Menu, Size, Variant};
use ui_plugins::load;

use crate::rows::{CardRow, card, section};
use crate::state::{self, PICK, State};
use crate::{install, row};

/// `lib/copyPrompts.ts`, which `settings-rows` owns: one line and the docs page
/// to follow, never the steps.
const LIST_PROMPT: &str = "Make a Dray plugin for <my sandbox provider> and list it in the Dray marketplace. Follow the guide at https://www.drayhq.com/docs/plugins/list-your-plugin.";

/// Always one element, since being on screen is what reads the marketplace. It
/// takes no room until there is something to show.
pub fn draw(app: &App) -> El {
    let root = |e: El| {
        e.key("plugin-market")
            .on_mount(|app: &mut App, _: &mut Tx| state::appear(app))
            .on_unmount(|app: &mut App, _: &mut Tx| state::leave(app))
    };
    let Some((listed, failed)) = rows(app) else {
        return root(el().absolute(0.0, 0.0).size(0.0, 0.0));
    };
    let look = app.look();
    let actions = row()
        .items_center()
        .gap(4.0)
        .children(server_pick(app))
        .child(list_yours(app));
    install::float(app);
    let rows = listed.into_iter().chain(failed).collect();
    root(section(look, "Marketplace", actions, card(look, rows)))
}

/// Its listings, and the row saying why there are none. `None` draws nothing.
fn rows(app: &App) -> Option<(Vec<El>, Option<El>)> {
    let market = ui_plugins::market(app)?;
    let on = state::server(app);
    let Some(listings) = &market.listings else {
        let failed = market.error.as_ref().filter(|e| !e.is_empty())?;
        return Some((Vec::new(), Some(couldnt_load(app, failed, &on))));
    };
    let sandboxes = listings.iter().filter(|l| l.kind == "sandbox");
    let rows: Vec<_> = sandboxes.map(|l| row::draw(app, l, &on)).collect();
    (!rows.is_empty()).then_some((rows, None))
}

fn couldnt_load(app: &App, why: &str, on: &str) -> El {
    let look = app.look();
    let on = on.to_string();
    let retry = Button::new("plugin-market/retry")
        .label("Retry")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .build(look)
        .on_press(move |app: &mut App, _: &mut Tx| load(app, &on, true));
    let detail = rune::text(why)
        .font(ui_base::type_::XS)
        .color(look.c.muted_foreground)
        .wrap();
    CardRow {
        title: "Couldn't load the marketplace".into(),
        detail: Some(detail),
        controls: vec![retry],
        ..CardRow::default()
    }
    .build(look, "plugin-market/failed")
}

/// Copies a prompt for the reader's own AI to make a plugin and list it.
fn list_yours(app: &App) -> El {
    let look = app.look();
    let copied = app.part::<State>().is_some_and(|s| s.copied);
    let (glyph, tip) = match copied {
        true => (&lucide::CHECK, "Copied"),
        false => (&lucide::COPY, "Copies a prompt for your AI to make and list a plugin"),
    };
    let glyph = icon(glyph, 14.0)
        .color(look.c.muted_foreground)
        .group_color(look.c.foreground);
    Button::new("plugin-market/list-yours")
        .label("List yours")
        .trailing(glyph)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .muted()
        .build(look)
        .help(tip)
        .on_press(|_: &mut App, tx: &mut Tx| state::copy(tx, LIST_PROMPT))
}

/// Which server the section is about, drawn once there are two to pick from.
fn server_pick(app: &App) -> Option<El> {
    let options = state::options(app);
    if options.len() < 2 {
        return None;
    }
    let look = app.look();
    let on = state::server(app);
    let name = state::server_name(app, &on);
    let open = app.menu(PICK).is_some();
    if open {
        let entry = |id: &String| -> Entry<App> {
            let to = id.clone();
            let item = Item::new(state::server_name(app, id))
                .on_select(move |app: &mut App, _: &mut Tx| state::pick(app, &to));
            match *id == on {
                true => item.trailing(icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground"))),
                false => item,
            }
            .into()
        };
        let entries = options.iter().map(entry).collect();
        let menu = Menu::new("plugin-market/servers", At::Key(PICK.into(), Side::Bottom), entries)
            .align_end()
            .trigger_width(app.part::<State>().map_or(0.0, |s| s.trigger));
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let button = Button::new(PICK)
        .label(name.clone())
        .name(format!("Plugins on {name}"))
        .trailing(icon(&lucide::CHEVRON_DOWN, 14.0).color(look.c.muted_foreground))
        .variant(Variant::Outline)
        .size(Size::Sm)
        .muted()
        .menu_open(open)
        .build(look)
        .pr(8.0);
    Some(button.on_press(|app: &mut App, tx: &mut Tx| {
        if app.menu(PICK).is_some() {
            app.menu = None;
            return;
        }
        tx.read_presented(PICK, |app: &mut App, at, _| {
            app.part_mut::<State>().trigger = at.map_or(0.0, |([_, _, width, _], _)| width);
            app.open_menu(PICK, At::Key(PICK.into(), Side::Bottom));
        });
    }))
}
