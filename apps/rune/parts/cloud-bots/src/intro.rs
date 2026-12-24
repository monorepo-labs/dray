//! The page before the reader subscribes (`CloudBotsIntro.tsx`): one 2 AM
//! message to a bot on this machine and on Cloud, what changes when the laptop
//! is shut, and the plan.

use rune::{Color, El, Icon, col, el, icon, row, text};
use ui_base::cloud::{CloudBots, LOCAL};
use ui_base::kit::{Look, Variant, spinner};
use ui_base::{App, faces, fade, icons, radius, type_};

use crate::rows::{button, hairline, sized};
use crate::state;
use crate::words::usd;
use icons::{dray, lucide};
use ui_settings_rows::{CardRow, IconTile, card};

pub fn draw(app: &App, account: &CloudBots, waiting: bool) -> Vec<El> {
    let look = app.look();
    let here = app.cloud.server_name(LOCAL);
    vec![story(look, &here), table(look, &here), offer(look, account, waiting)]
}

fn story(look: &Look, here: &str) -> El {
    let c = &look.c;
    let muted = c.muted_foreground;
    let machine = if cfg!(target_os = "macos") { "Mac" } else { "computer" };
    let waiting = row()
        .h(20.0)
        .gap(6.0)
        .items_center()
        .child(icon(&dray::MOON, 12.0).color(muted).opacity(0.7))
        .child(text(format!("Waiting for your {machine}")).font(type_::XS).color(muted));
    let asleep = [
        icon(&dray::MOON, 12.0).color(muted),
        text("Asleep").font(type_::medium(type_::XS)).color(muted),
    ];
    let awake = [
        el().size(6.0, 6.0).radius(3.0).fill(c.accent_add),
        text("Awake").font(type_::medium(type_::XS)).color(c.foreground),
    ];
    let face = faces::Avatar {
        shape: "nub".into(),
        hue: 250.0,
        colour: None,
    };
    let said = col()
        .min_w(0.0)
        .shrink()
        .gap(4.0)
        .child(text("Developer").font(type_::medium(type_::XS)).color(muted))
        .child(
            text("Yes. All 412 tests passed and it is live.")
                .font(type_::UI)
                .color(c.foreground)
                .wrap(),
        );
    let reply = row()
        .items_start()
        .gap(8.0)
        .child(faces::Face::new("Developer", Some(&face)).size(24.0).still().el(look))
        .child(said);

    let title = rune::TextStyle {
        tracking: -0.02 * 20.0,
        ..sized(20.0, 28.0, 500.0)
    };
    let why = format!(
        "On {here} a bot sleeps with your laptop. On Cloud it is always on, so you can reach it from your phone any time and its routines run on schedule."
    );
    let words = col()
        .px(8.0)
        .gap(8.0)
        .child(
            text("Reach your bots any time, even with your computer off")
                .role("heading")
                .font(title)
                .color(c.foreground)
                .wrap(),
        )
        .child(text(why).font(sized(14.0, 20.0, 400.0)).color(muted).wrap());
    card(look, [])
        .px(16.0)
        .pt(16.0)
        .pb(24.0)
        .gap(20.0)
        .child(
            row()
                .gap(12.0)
                .child(panel(look, (&dray::LAPTOP, muted), here, asleep, waiting))
                .child(panel(look, (&dray::CLOUD, c.foreground), "Cloud", awake, reply)),
        )
        .child(words)
}

/// One machine's side of the message: its name and state, the message, and
/// what came back.
fn panel(look: &Look, mark: (&'static Icon, Color), name: &str, state: [El; 2], answer: El) -> El {
    let c = &look.c;
    let state = row()
        .h(24.0)
        // A CSS border takes room of its own, and Rune's does not: 8 and 1.
        .px(9.0)
        .gap(6.0)
        .items_center()
        .radius(radius::XL)
        .border(1.0, hairline(look))
        .children(state);
    let head = row()
        .h(24.0)
        .gap(8.0)
        .items_center()
        .child(icon(mark.0, 14.0).color(mark.1))
        .child(
            text(name)
                .font(type_::medium(type_::UI))
                .color(c.foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(state);
    let asked = text("Did the nightly deploy pass?")
        .font(type_::UI)
        .color(c.foreground)
        .wrap();
    let bubble = col()
        .max_w(184.0)
        .shrink()
        .min_w(0.0)
        .px(12.0)
        .py(8.0)
        .radius(14.0)
        .fill(c.muted)
        .child(asked);
    let talk = col()
        .gap(12.0)
        .child(
            row()
                .justify_center()
                .child(text("2:14 AM").font(type_::XS).color(c.muted_foreground)),
        )
        .child(row().justify_end().child(bubble))
        .child(answer);
    col()
        .flex_basis(0.0)
        .grow(1.0)
        .min_w(0.0)
        .padding(17.0)
        .gap(16.0)
        .radius(radius::LG)
        .border(1.0, hairline(look))
        .fill(c.popover)
        .child(head)
        .child(talk)
}

const COLUMN: f32 = 160.0;

fn table(look: &Look, here: &str) -> El {
    let c = &look.c;
    let column = |glyph: &'static Icon, name: &str, ink| {
        row()
            .w(COLUMN)
            .shrink_by(0.0)
            .gap(6.0)
            .items_center()
            .child(icon(glyph, 14.0).color(ink))
            .child(text(name).font(type_::medium(type_::XS)).color(ink))
    };
    let head = row()
        .h(36.0)
        .px(16.0)
        .items_center()
        .child(ui_base::kit::grow())
        .child(column(&dray::LAPTOP, here, c.muted_foreground))
        .child(column(&dray::CLOUD, "Cloud", c.foreground));
    card(look, [])
        .child(head)
        .child(compare(look, "Laptop closed", "Bots stop", "Still available"))
        .child(compare(look, "Routines overnight", "Skipped", "On time"))
        .child(compare(look, "Start tasks on Sandbox", "Waits", "Answered"))
}

fn compare(look: &Look, label: &str, here: &str, cloud: &str) -> El {
    let c = &look.c;
    let cell = |mark: El, words: El| {
        row()
            .w(COLUMN)
            .shrink_by(0.0)
            .gap(6.0)
            .items_center()
            .child(mark)
            .child(words)
    };
    let ring = el().size(14.0, 14.0).radius(7.0).border(2.0, fade(c.foreground, 0.15));
    let check = row()
        .size(14.0, 14.0)
        .center()
        .radius(7.0)
        .fill(c.accent_add)
        .child(icon(&dray::CHECK, 10.0).color(Color::WHITE));
    let line = row()
        .grow(1.0)
        .px(16.0)
        .items_center()
        .child(
            text(label)
                .font(type_::UI)
                .color(c.foreground)
                .wrap()
                .flex_basis(0.0)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(cell(ring, text(here).font(type_::UI).color(c.muted_foreground)))
        .child(cell(
            check,
            text(cloud).font(type_::medium(type_::UI)).color(c.foreground),
        ));
    col().h(44.0).child(el().h(1.0).w_full().fill(c.background)).child(line)
}

fn offer(look: &Look, account: &CloudBots, waiting: bool) -> El {
    let c = &look.c;
    let price = format!("{} a month + tax", usd(account.price_cents));
    let title = row()
        .gap(6.0)
        .items_baseline()
        .child(text("Bots").font(type_::medium(type_::UI)).color(c.foreground))
        .child(text(price).font(type_::UI).color(c.muted_foreground));
    let spec = |glyph: &'static Icon, words: &str| {
        row()
            .gap(4.0)
            .items_center()
            .child(icon(glyph, 12.0).color(c.muted_foreground))
            .child(text(words).font(type_::XS).color(c.muted_foreground))
    };
    let specs = row()
        .gap(12.0)
        .items_center()
        .child(spec(&lucide::CPU, "2 vCPU"))
        .child(spec(&lucide::MEMORY_STICK, "4 GB"))
        .child(spec(&lucide::HARD_DRIVE, "20 GB"));
    let mut subscribe = button("cloud/subscribe", "Subscribe", Variant::Default)
        .disabled(waiting || !account.payments || account.org.is_none());
    if waiting {
        subscribe = subscribe.leading(spinner(14.0, c.button_primary_foreground));
    }
    let row = CardRow::new(title)
        .icon(IconTile::new(&dray::CLOUD).build(look))
        .detail(specs)
        .child(subscribe.build(look).on_press(state::subscribe));
    card(look, [row.build(look)])
}
