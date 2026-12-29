//! Restart to update, asking about the servers behind too
//! (`ServerUpdateDialog.tsx`).

use rune::Tx;
use ui_base::kit::{Button, Dialog, Size, Variant, spinner};
use ui_base::{App, type_};
use ui_updates::server_update::{self, behind};

/// Floats the question while it is open.
pub fn dialog(app: &App) {
    let Some(asked) = behind(app) else { return };
    let look = app.look();
    let button = |key: &str, label: &str| {
        Button::new(key)
            .label(label)
            .size(Size::Sm)
            .font(type_::medium(type_::UI))
    };
    let restart = |app: &mut App, tx: &mut Tx| server_update::restart(app, tx);
    let dialog = if asked.failed.is_empty() {
        let title = match asked.servers.len() {
            1 => "1 server has an update too".to_string(),
            n => format!("{n} servers have an update too"),
        };
        let app_only = button("servers-behind/app", "App only")
            .variant(Variant::Outline)
            .disabled(asked.updating)
            .build(look)
            .on_press(restart);
        let both = if asked.updating {
            button("servers-behind/both", "Updating servers…")
                .leading(spinner(14.0, look.c.button_primary_foreground))
                .disabled(true)
        } else {
            button("servers-behind/both", "Update app and servers")
        };
        Dialog::alert("servers-behind", title)
            .description("They update now and restart once their agents finish.")
            .footer([
                app_only,
                // The reader pressed Restart to update, so Enter goes on to the default.
                both.build(look)
                    .autofocus()
                    .on_press(|app: &mut App| server_update::update_all(app)),
            ])
    } else {
        Dialog::alert("servers-behind", "Some servers couldn't update")
            .description(asked.failed.join("\n"))
            .footer([button("servers-behind/anyway", "Restart anyway")
                .build(look)
                .on_press(restart)])
    };
    let dialog = if asked.updating { dialog.held() } else { dialog };
    app.float(|layer| {
        dialog.build(look, layer, |app: &mut App, _: &mut Tx| {
            server_update::close_behind(app)
        })
    });
}
