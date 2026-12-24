//! `VaultMachinePicker.tsx`: the machine named beside Save to Vault, a menu
//! where there are two. The bot's own machine carries the bot's face in it.

use std::sync::Arc;

use rune::{El, Tx, icon, row, text};
use ui_base::App;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant};
use ui_vault::server_of_session;

use crate::ask::Ask;
use crate::bits;
use crate::choices::{VaultChoice, VaultPlace};
use crate::machines;
use crate::single::machine_name;
use crate::vault_menu::{machine_menu, machine_row, opens};

pub fn draw(
    app: &App,
    ask: &Arc<Ask>,
    key: &str,
    choices: &[VaultChoice],
    current: &VaultChoice,
    disabled: bool,
    pick: impl Fn(&mut App, VaultPlace) + Clone + 'static,
) -> El {
    let look = app.look();
    let mark = |c: &VaultChoice| match c.place {
        VaultPlace::Card => machines::mark(app, server_of_session(app, &ask.session)),
        VaultPlace::Task => machines::mark_named(app, &c.label),
    };
    if choices.len() < 2 {
        return machine_name(look, mark(current), &current.label);
    }
    let open = app.menu(key).is_some();
    if open {
        let bot = ask.task.as_ref().and_then(|t| bits::bot_of(app, &t.session_id));
        let rows = choices.iter().map(|c| {
            let face = bot
                .as_ref()
                .filter(|_| c.place == VaultPlace::Card)
                .map(|b| b.face(look, 16.0));
            let (pick, place) = (pick.clone(), c.place);
            let on = c.place == current.place;
            machine_row(
                app,
                &format!("{key}/{place:?}"),
                (mark(c), 14.0),
                &c.label,
                on,
                false,
                face,
            )
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.menu = None;
                pick(app, place);
            })
        });
        machine_menu(app, key, key.into(), 224.0, rows.collect());
    }
    let ink = look.c.foreground;
    let label = rune::TextStyle {
        line_height: 20.0,
        ..bits::LABEL
    };
    let b = Button::new(key)
        .name(format!("Save to Vault on {}", current.label))
        .size(Size::Sm)
        .variant(Variant::Outline)
        .trailing(
            row()
                .items_center()
                .gap(6.0)
                .shrink()
                .child(icon(mark(current), 14.0).color(ink))
                .child(text(current.label.clone()).font(label).color(ink).truncate().shrink())
                .child(icon(&lucide::CHEVRON_DOWN, 12.0).color(ink)),
        )
        .menu_open(open)
        .disabled(disabled)
        .build(look)
        .max_w(192.0)
        .shrink();
    opens(b, key.into(), key.into(), disabled)
}
