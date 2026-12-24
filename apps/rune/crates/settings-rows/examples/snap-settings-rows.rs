//! `./snap settings-rows`

use rune::{El, Tx, col, el, row, text};
use ui_base::dray_core::org_link::LinkedOrg;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Button, Size, Variant, kbd, switch};
use ui_base::{App, radius, snapshot, type_};
use ui_settings_rows::*;

const LONG: &str =
    "A name far too long for the row it is in, which goes on past where the controls at its end begin and then on";
const INSTALL: &str = "curl -fsSL https://www.drayhq.com/install.sh | sh";

fn main() {
    snapshot::run(&[
        ("settings", |app| page(app, settings)),
        ("cards", |app| page(app, cards)),
        ("links", |app| page(app, links)),
        ("confirms", |app| page(app, confirms)),
        ("toggles", |app| page(app, toggles)),
        ("chips", |app| page(app, chips)),
        ("reorder", |app| page(app, reorder)),
        ("heading", |app| page(app, heading)),
    ]);
}

/// The Settings page's own column, for the size its rows really get.
fn page(app: &mut App, view: fn(&App) -> El) {
    app.part_mut::<Scene>().0 = Some(view);
    app.stage((640.0, 720.0), |app| {
        let view = app.part::<Scene>().and_then(|s| s.0).unwrap_or(|_| el());
        col()
            .w_full()
            .h_full()
            .px(32.0)
            .pt(8.0)
            .gap(16.0)
            .fill(app.look().sheet())
            .child(view(app))
    });
}

#[derive(Default)]
struct Scene(Option<fn(&App) -> El>);

#[derive(Default)]
struct Order(Vec<String>);

fn body(children: impl IntoIterator<Item = El>) -> El {
    col().w_full().gap(16.0).children(children)
}

const fn no(_: &mut App, _: &mut Tx) {}

fn outline(app: &App, key: &str, label: &str) -> El {
    Button::new(key)
        .label(label)
        .variant(Variant::Outline)
        .size(Size::Sm)
        .build(app.look())
}

fn settings(app: &App) -> El {
    let look = app.look();
    let on = |key: &str, on| switch(look, key, "", on).labelled_by(key.replace("-control", ""));
    body([
        Section::new("App")
            .child(card(
                look,
                [
                    SettingRow::new("updates", "Updates")
                        .icon(&dray::REFRESH)
                        .description("v0.200.0")
                        .child(outline(app, "check", "Check for updates"))
                        .build(look),
                    SettingRow::new("beta", "Beta updates")
                        .icon(&dray::FLASK)
                        .child(on("beta-control", true))
                        .on_label(|_, _| {})
                        .build(look),
                    SettingRow::new("mode", "Mode")
                        .icon(&dray::MOON)
                        .trailing(kbd(look, "L"))
                        .child(text("This theme is dark only.").font(type_::UI).color(look.c.muted_foreground))
                        .build(look),
                    SettingRow::new("locked", "Share usage analytics")
                        .icon(&dray::CHART)
                        .dim(true)
                        .description("DRAY_NO_ANALYTICS is set on this machine, so nothing is sent whatever this switch says, and it stays off until that is taken away.")
                        .child(on("locked-control", false))
                        .build(look),
                ],
            ))
            .build(look),
        Section::new("No icons")
            .icon(&dray::PALETTE)
            .action(kbd(look, "T"))
            .child(card(
                look,
                [
                    SettingRow::new("plain", "One line").child(on("plain-control", false)).build(look),
                    SettingRow::new("long", LONG).child(on("long-control", true)).build(look),
                    SettingRow::new("bare", "Nothing at its end").description("A line under it").build(look),
                    SettingRow::new("stacked", "Stacked")
                        .icon(&dray::PANEL_SIDE)
                        .trailing(kbd(look, "S"))
                        .stacked()
                        .child(el().w_full().h(40.0).radius(radius::MD).fill(look.c.muted))
                        .build(look),
                ],
            ))
            .build(look),
        Section::new("Switched off").icon(&dray::BOLT).dim(true).build(look),
    ])
}

fn cards(app: &App) -> El {
    let look = app.look();
    let tile = |status| IconTile::new(&dray::SERVERS).status(status).build(look);
    let red = |s: &str| text(s).font(type_::XS).color(look.c.destructive).wrap();
    body([
        card(
            look,
            [
                CardRow::new("This Mac")
                    .icon(tile(Some(Status::Connected)))
                    .detail("v0.200.0")
                    .child(outline(app, "a", "Update"))
                    .child(outline(app, "b", "Restart"))
                    .build(look),
                CardRow::new("build-box")
                    .icon(tile(Some(Status::Connecting)))
                    .detail("SSH · root@203.••••")
                    .detail("Two lines of it")
                    .build(look),
                CardRow::new("old-laptop")
                    .icon(tile(Some(Status::Disconnected)))
                    .detail("Not reachable")
                    .below(red("It refused the last connection, and the reason it gave is long enough to need a second line under the row."))
                    .below("Run it again there")
                    .child(outline(app, "c", "Retry"))
                    .build(look),
                CardRow::new("No spaces yet")
                    .icon(IconTile::new(&dray::SPACES).dim(true).build(look))
                    .dim(true)
                    .build(look),
                CardRow::new(LONG).icon(tile(None)).child(outline(app, "d", "Remove")).build(look),
                CardRow::new(LONG).icon(tile(None)).wrap_title().build(look),
                CardRow::new("No tile").detail("Its words stand in a little").below("And so does this").build(look),
            ],
        ),
        card(look, [CardRow::new("One row alone").icon(tile(None)).build(look)]),
        notes([
            note(look, &lucide::LAYERS2, "A space shows only its projects. The rest keep running, out of sight"),
            note(look, &lucide::GRIP_VERTICAL, "Drag to reorder. The switcher, composer and sidebar follow this order, and a note this long takes a second line under itself"),
        ]),
    ])
}

fn links(app: &App) -> El {
    let look = app.look();
    let link = |key: &str, icon, title: &str| LinkRow::new(key, IconTile::new(icon).build(look), title);
    body([
        card(
            look,
            [
                link("docs", &dray::DOCUMENT, "Documentation").build(look).on_press(no),
                link("chat", &dray::CHAT, "Community")
                    .detail("Ask, and see what others do")
                    .build(look)
                    .on_press(no),
                link("star", &dray::STAR, LONG).detail(LONG).build(look).on_press(no),
            ],
        ),
        card(
            look,
            [link("only", &dray::GIT_HUB, "On its own").build(look).on_press(no)],
        ),
    ])
}

fn confirms(app: &App) -> El {
    let look = app.look();
    let no = |_: &mut App, _: &mut Tx| {};
    let line = |title: &str, e: El| {
        CardRow::new(title.to_string())
            .icon(IconTile::new(&dray::PLUGIN).build(look))
            .child(e)
            .build(look)
    };
    body([card(
        look,
        [
            line("Remove", CancelOrConfirm::new("remove", "Remove").build(look, no, no)),
            line(
                "Harmless",
                CancelOrConfirm::new("beta", "Turn on").harmless().build(look, no, no),
            ),
            line(
                "Busy",
                CancelOrConfirm::new("busy", "Remove").busy(true).build(look, no, no),
            ),
            line(
                "Named",
                CancelOrConfirm::new("named", "Sign out")
                    .child(text("Sign out?").font(type_::XS).color(look.c.muted_foreground))
                    .build(look, no, no),
            ),
            line(
                "In a list",
                ConfirmOrKeep::new("xs", "Remove Work", "Keep Work").build(look, no, no),
            ),
            line(
                "A size up",
                ConfirmOrKeep::new("sm", "Remove Work", "Keep Work")
                    .small()
                    .build(look, no, no),
            ),
        ],
    )])
}

fn toggles(app: &App) -> El {
    let look = app.look();
    let line = |es: Vec<El>| row().gap(12.0).items_center().children(es);
    body([
        line(vec![
            ToggleChip::new("chip-on", &lucide::SHARE2, "Remote access", true)
                .tip("Stop sharing")
                .build(look)
                .on_press(no),
            ToggleChip::new("chip-off", &lucide::SHARE2, "Remote access", false)
                .build(look)
                .on_press(no),
        ]),
        line(vec![
            IconToggle::new("on", &lucide::EYE, "Hide it", true)
                .build(look)
                .on_press(no),
            IconToggle::new("off", &lucide::EYE, "Show it", false)
                .build(look)
                .on_press(no),
            IconToggle::new("on-sm", &lucide::EYE, "Hide it", true)
                .small()
                .build(look)
                .on_press(no),
            IconToggle::new("off-sm", &lucide::EYE, "Show it", false)
                .small()
                .build(look)
                .on_press(no),
            IconToggle::new("on-gone", &lucide::EYE, "Hide it", true)
                .disabled(true)
                .build(look)
                .on_press(no),
            IconToggle::new("off-gone", &lucide::EYE, "Show it", false)
                .disabled(true)
                .build(look)
                .on_press(no),
        ]),
    ])
}

fn chips(app: &App) -> El {
    let look = app.look();
    let org = |id: &str, name: &str| LinkedOrg {
        id: id.into(),
        name: name.into(),
        slug: id.into(),
    };
    // One id for each of the six colours.
    let orgs = [
        ("f", "acme"),
        ("a", "Bee"),
        ("b", " crow"),
        ("c", "Dray"),
        ("d", "Élan"),
        ("e", "4 you"),
    ];
    body([
        command_chip(app, "install", INSTALL),
        command_chip(app, "long", &format!("{INSTALL} && {INSTALL}")),
        row()
            .w_full()
            .gap(8.0)
            .child(command_chip(app, "beside", INSTALL).w(0.0).grow(1.0))
            .child(outline(app, "next", "Next")),
        row()
            .gap(8.0)
            .children(orgs.map(|(id, name)| org_badge(look, Some(&org(id, name)))))
            .child(org_badge(look, Some(&org("a", " "))))
            .child(org_badge(look, None)),
    ])
}

/// Drag "Work" with `--script crates/settings-rows/fixtures/drag.json`.
fn reorder(app: &App) -> El {
    let look = app.look();
    let names = match app.part::<Order>() {
        Some(o) => o.0.clone(),
        None => ["Work", "Home", "Open source", "Renaming", "Archive"]
            .map(String::from)
            .to_vec(),
    };
    let held = names.clone();
    let list = RowReorder::new(app, "spaces", names.clone(), move |app, moved: Moved, _| {
        let mut order = held.clone();
        order.retain(|k| *k != moved.key);
        order.insert(moved.to, moved.key);
        app.part_mut::<Order>().0 = order;
    });
    let tile = || IconTile::new(&dray::SPACES).build(look);
    let rows = list.shown().iter().enumerate().map(|(i, &at)| {
        let name = &names[at];
        if name == "Renaming" {
            let field = row()
                .padding(8.0)
                .gap(8.0)
                .items_center()
                .child(el().w(16.0))
                .child(tile())
                .child(el().h(28.0).grow(1.0).radius(radius::MD).fill(look.c.muted));
            return list.slot(i, field);
        }
        let name = text(name.clone())
            .font(type_::medium(type_::UI))
            .color(look.c.foreground)
            .truncate()
            .grow(1.0)
            .min_w(0.0)
            .pl(4.0);
        let remove = ConfirmOrKeep::new("ask", "Remove", "Keep").build(look, |_, _| {}, |_, _| {});
        list.row(
            look,
            i,
            [
                list.grip(look, i, format!("Reorder {}", names[at])),
                tile(),
                name,
                remove,
            ],
        )
    });
    let rows: Vec<El> = rows.collect();
    body([Section::new("Spaces")
        .child(card(look, [list.list(look, rows)]))
        .build(look)])
}

fn heading(app: &App) -> El {
    let look = app.look();
    let (tab, heading) = with_heading(|| {
        header_lead(
            Button::new("back")
                .icon(&lucide::ARROW_LEFT)
                .icon_size(14.0)
                .name("Back")
                .variant(Variant::Ghost)
                .size(Size::IconSm)
                .build(look),
        );
        header_action(outline(app, "refresh", "Refresh"));
        card(look, [CardRow::new("The tab's own body").build(look)])
    });
    let (own, hidden) = with_heading(|| {
        own_title(true);
        card(look, [CardRow::new("A tab with a title of its own").build(look)])
    });
    let title = |h: Heading| {
        let style = rune::TextStyle {
            size: 18.0,
            line_height: 28.0,
            tracking: -0.18,
            ..type_::medium(type_::UI)
        };
        (!h.own_title).then(|| {
            row()
                .w_full()
                .h(32.0)
                .gap(8.0)
                .items_center()
                .children(h.leads)
                .child(text("Agents").font(style).color(look.c.foreground).grow(1.0))
                .children(h.actions)
        })
    };
    body(
        title(heading)
            .into_iter()
            .chain([tab])
            .chain(title(hidden))
            .chain([own]),
    )
}
