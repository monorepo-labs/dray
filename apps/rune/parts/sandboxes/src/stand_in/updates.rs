//! The line a server too old for a call draws (`ServerUpdateLine.tsx`).

use std::collections::HashMap;

use rune::{Color, El, Tx, col, icon, row, text};
use ui_base::cloud::{Error, LOCAL, ServerStatus};
use ui_base::icons::dray;
use ui_base::kit::{Button, Size, spinner};
use ui_base::{App, type_};

use crate::state::{fresh, release};

/// What each line on screen was asked, by its key. It goes with the line, so
/// one that comes back offers Update again.
#[derive(Default)]
struct Asked(HashMap<String, (u64, Ask)>);

#[derive(Clone)]
enum Ask {
    /// With the release it ran then: another one back is done.
    Updating(Option<String>),
    Said(String),
}

/// "<Server> needs an update", with Update on any but this machine, whose
/// server updates with the app. `spot` is where it is drawn.
pub fn update_line(app: &App, spot: &str, id: &str, ink: Color) -> El {
    let look = app.look();
    let c = &look.c;
    let key = format!("update/{spot}/{id}");
    let ask = app.part::<Asked>().and_then(|a| a.0.get(&key)).map(|(_, ask)| ask);
    let info = app.cloud.server(id);
    let updating = matches!(ask, Some(Ask::Updating(_)));
    let done = matches!(ask, Some(Ask::Updating(from))
        if info.as_ref().is_some_and(|s| s.status == ServerStatus::Connected && s.release != *from));
    let says = if done { "is up to date" } else { "needs an update" };
    let line = text(format!("{} {says}", app.cloud.server_name(id)))
        .font(type_::UI)
        .color(ink)
        .wrap()
        .shrink()
        .grow(1.0);
    let mut head = row().min_h(32.0).items_center().gap(8.0).child(line);
    if id != LOCAL {
        head = head.child(if done {
            icon(&dray::CHECK, 16.0).color(c.accent_add)
        } else {
            let (line, asked) = (key.clone(), id.to_string());
            let mut button = Button::new(format!("{key}/go"))
                .label(if updating { "Updating…" } else { "Update" })
                .size(Size::Sm)
                .disabled(updating || !app.cloud.server_connected(id));
            if updating {
                button = button.leading(spinner(14.0, c.button_primary_foreground));
            }
            button
                .build(look)
                .on_press(move |app: &mut App| update_server(app, line.clone(), asked.clone()))
        });
    }
    let said = match ask {
        Some(Ask::Said(said)) => Some(text(said.clone()).font(type_::XS).color(c.muted_foreground).wrap()),
        _ => None,
    };
    col()
        .key(key.clone())
        .w_full()
        .gap(4.0)
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            app.part_mut::<Asked>().0.remove(&key);
        })
        .child(head)
        .children(said)
}

fn update_server(app: &mut App, line: String, id: String) {
    let n = fresh(app);
    let from = release(app, &id);
    app.part_mut::<Asked>().0.insert(line.clone(), (n, Ask::Updating(from)));
    app.wait(app.cloud.update_server(&id), move |app, reply, _| {
        let said = match reply {
            Ok(answer) if answer == "current" => "No newer release yet".into(),
            Ok(_) => return,
            Err(e) => e.text,
        };
        if let Some((_, ask)) = app.part_mut::<Asked>().0.get_mut(&line).filter(|(m, _)| *m == n) {
            *ask = Ask::Said(said);
        }
    });
}

/// A failed call's line: a server too old for it asks for an update, anything
/// else reads as itself.
pub fn failure_line(app: &App, spot: &str, failure: &Error, ink: Color) -> El {
    match &failure.too_old {
        Some(id) => update_line(app, spot, id, ink),
        None => error_text(app, &failure.text).key(format!("{spot}/failed")),
    }
}

pub fn error_text(app: &App, said: &str) -> El {
    text(said).font(type_::UI).color(app.look().c.destructive).wrap()
}
