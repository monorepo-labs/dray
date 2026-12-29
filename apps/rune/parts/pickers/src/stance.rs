//! `PermissionSelector.tsx`: what the task may do without asking.

use rune::{Color, El, Side, Tx};
use ui_base::dray_core::events::ApprovalPolicy::{self, BypassPermissions, Manual};
use ui_base::kit::{At, Button, Item, Menu, Tip, menu_trigger};
use ui_base::store::{Control, STANCES};
use ui_base::{Action, App, fade};

use crate::model::{toolbar_button, toolbar_label};

const ID: &str = "composer/stance";

/// The tint a risky stance carries under the pointer: red for no checks at all,
/// the app's yellow for one that stops and waits on the reader.
fn tint(app: &App, mode: ApprovalPolicy) -> Option<Color> {
    let (look, c) = (app.look(), &app.look().c);
    match mode {
        BypassPermissions => Some(fade(c.destructive, if look.dark { 0.2 } else { 0.1 })),
        Manual => Some(fade(c.accent_command, if look.dark { 0.2 } else { 0.15 })),
        _ => None,
    }
}

/// `None` where the agent has one stance or none: a menu of one is a control
/// that does nothing.
pub fn picker(app: &App) -> Option<El> {
    let (server, controls) = (app.store.active_server(), &app.store.controls);
    let offered = app.store.stances(controls.harness, &server);
    if offered.len() < 2 {
        return None;
    }
    // The one that will be applied, not the one held: a milder name over a wider
    // behaviour is the worse way to be wrong.
    let mode = controls.permission_mode;
    let now = app.store.stance_for(controls.harness, mode, true, &server);
    let locked = app.store.locked(Control::Stance);
    menu(app, offered, now);
    let label = STANCES.iter().find(|(mode, _)| *mode == now).map(|(_, label)| *label);
    let label = toolbar_label(app, ID, label.unwrap_or("Permissions").into());
    let button = Button::new(ID).name("Switch permission").trailing(label);
    let e = toolbar_button(app, ID, button, locked, tint(app, now));
    let e = menu_trigger(e, move |app: &mut App, _: &mut Tx| match app.menu(ID) {
        Some(_) => app.menu = None,
        None if app.store.locked(Control::Stance) => {}
        None => app.open_menu(ID, At::Key(ID.into(), Side::Bottom)),
    });
    let tip = match locked {
        true => "Permission can't be changed mid-turn",
        false => "Switch permission",
    };
    Some(app.tip(ID, e, Tip::new(tip)))
}

fn menu(app: &App, offered: Vec<(ApprovalPolicy, &'static str)>, now: ApprovalPolicy) {
    let Some(open) = app.menu(ID) else { return };
    let rows = offered.into_iter().map(|(mode, label)| {
        let mut item = Item::new(label).checked(mode == now);
        if mode == BypassPermissions {
            item = item.danger();
        }
        if let Some(tint) = tint(app, mode) {
            item = item.tint(tint);
        }
        let picks = move |app: &mut App, tx: &mut Tx| {
            app.chats(|store| store.set_permission_mode(mode));
            app.act(Action::Picked, tx);
        };
        item.on_select(picks).into()
    });
    app.float(|layer| {
        Menu::new("composer/stance/menu", open.at.clone(), rows.collect())
            .ui_text()
            .min_width(176.0)
            .build(app.look(), layer, |app: &mut App, _: &mut Tx| app.menu = None);
    });
}

/// Shuts it for good once a turn locks it, or it would come back as that ends.
pub fn close_locked(app: &mut App) -> bool {
    let shut = app.menu(ID).is_some() && app.store.locked(Control::Stance);
    if shut {
        app.menu = None;
    }
    shut
}
