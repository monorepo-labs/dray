//! Signing an agent in on the machine.
//!
//! A stand-in for `crates/signin`, which owns `AgentSignIn.tsx`: it opens and
//! closes as that dialog does and signs nobody in. Its real one goes in here.

use rune::text;
use ui_base::kit::{Button, Dialog, Variant};
use ui_base::{App, type_};

use crate::machines::Machine;
use crate::state::{self, Signs};

/// The dialog, while a sign-in is open.
pub fn draw(app: &App, machine: Option<&Machine>, signs: Option<&Signs>) {
    let Some((agent, _)) = signs.and_then(|s| s.open).zip(machine) else {
        return;
    };
    let look = app.look();
    let note = text("Signing in is not ported yet")
        .font(type_::UI)
        .color(look.c.muted_foreground);
    let cancel = Button::new("cloud/sign-in-cancel")
        .label("Cancel")
        .variant(Variant::Outline)
        .build(look)
        .on_press(|app: &mut App| state::signed_in(app, false));
    app.float(|layer| {
        Dialog::new("cloud/sign-in-dialog", format!("Sign in to {}", agent.label))
            .child(note)
            .footer([cancel])
            .build(look, layer, |app: &mut App, _| state::signed_in(app, false));
    });
}
