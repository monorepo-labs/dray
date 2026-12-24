//! Notices: what the app says without being asked, bottom right.
//!
//! One plain line for now. Merge cards, worktree removal, updates, the stack
//! and its shortcuts are still to do (PARTS.md, "notices").

use std::time::Duration;

use rune::{El, Tx, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, SHADOW_MD, Size, Variant, shadows};
use ui_base::{Action, App, Part, Place, radius, type_};

pub struct Notices;

#[derive(Default)]
struct State {
    notes: Vec<(u64, String)>,
    made: u64,
}

/// How long one stays without being read.
const STAYS: Duration = Duration::from_secs(8);

impl Part for Notices {
    fn id(&self) -> &'static str {
        "notices"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let Action::Notice(note) = action else { return false };
        let state = app.part_mut::<State>();
        state.made += 1;
        let id = state.made;
        state.notes.push((id, note.clone()));
        if let Some(handle) = app.handle() {
            std::thread::spawn(move || {
                std::thread::sleep(STAYS);
                handle.update(move |app, _| drop_note(app, id));
            });
        }
        true
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let (id, note) = app
            .part::<State>()?
            .notes
            .last()
            .filter(|_| matches!(place, Place::Overlay))?;
        let (id, look) = (*id, app.look());
        let cross = Button::new("notice/close")
            .name("Dismiss")
            .icon(&lucide::X)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .muted()
            .build(look)
            .on_press(move |app: &mut App| drop_note(app, id));
        let card = shadows(row(), SHADOW_MD)
            .key(format!("notice/{id}"))
            .role("status")
            .max_w(360.0)
            .padding(12.0)
            .gap(12.0)
            .radius(radius::XL)
            .border(1.0, look.c.border)
            .fill(look.c.popover)
            .child(
                text(note.clone())
                    .font(type_::UI)
                    .color(look.c.foreground)
                    .wrap()
                    .shrink(),
            )
            .child(cross);
        Some(card.pin(None, None, Some(16.0), Some(16.0)))
    }
}

fn drop_note(app: &mut App, id: u64) {
    app.part_mut::<State>().notes.retain(|(held, _)| *held != id);
}
