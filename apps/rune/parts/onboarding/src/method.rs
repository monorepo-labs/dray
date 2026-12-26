//! How to sign an agent in, asked before its card's sign-in: the Agents page's
//! choice between the agent's own login and an API key, labels only
//! (`AgentMethodDialog` in `agents.tsx`).

use std::rc::Rc;

use rune::{Tx, col, row, text};
use ui_base::kit::{Button, Dialog, Variant};
use ui_base::{App, type_};
use ui_signin::method::{Act, PickAt, choices, sign_in_choice};
use ui_vault::secret_form;

use crate::agents::{self, Agents, choosing, close_choice};

/// What its controls' keys start with.
pub const KEY: &str = "onboarding/method";

fn submit(app: &mut App) {
    let Some(harness) = choosing(app) else { return };
    let choices = choices(app, Some(harness));
    let mine = app.part_mut::<Agents>();
    if mine.pick.method.is_none() {
        close_choice(app);
        agents::sign_in(app, harness);
    } else if mine.pick.ready(&choices) && !mine.saving {
        agents::save_key(app);
    }
}

/// Puts the choice over the window while an agent's way in is being picked.
pub fn float(app: &App) {
    let (Some(harness), Some(mine)) = (choosing(app), app.part::<Agents>()) else {
        return;
    };
    let look = app.look();
    let choices = choices(app, Some(harness));
    let at: PickAt = Rc::new(|app| Some(&mut app.part_mut::<Agents>().pick));
    let send: Act = Rc::new(|app, _| submit(app));
    let methods = sign_in_choice(
        app,
        &format!("{KEY}/choice"),
        &choices,
        &mine.pick,
        at,
        Rc::new(|_, _| ()),
        send,
    );
    let refused = mine.refused.as_ref().map(|why| {
        text(why.clone())
            .font(type_::UI)
            .color(look.c.destructive)
            .selectable(true)
            .wrap()
    });
    let keyed = mine.pick.method.is_some();
    let cancel = Button::new(format!("{KEY}/cancel"))
        .label("Cancel")
        .variant(Variant::Outline)
        .build(look)
        .on_press(|app: &mut App, _: &mut Tx| close_choice(app));
    let save = Button::new(format!("{KEY}/submit"))
        .label(if keyed { "Save" } else { "Sign in" })
        .spinning(mine.saving)
        .icon_size(14.0)
        .disabled(keyed && (!mine.pick.ready(&choices) || mine.saving))
        .build(look)
        .on_press(|app: &mut App, _: &mut Tx| submit(app));
    let foot = row()
        .w_full()
        .items_center()
        .justify_end()
        .gap(8.0)
        .child(cancel)
        .child(save);
    let form = col().w_full().gap(12.0).children(methods).children(refused).child(foot);
    let form = secret_form(app, form, &[format!("{KEY}/choice/key/text")]);
    let card = Dialog::new(format!("{KEY}/dialog"), format!("Sign in to {}", harness.label())).child(form);
    app.float(|layer| card.build(look, layer, |app: &mut App, _| close_choice(app)));
}
