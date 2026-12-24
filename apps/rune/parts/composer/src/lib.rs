//! The composer: the box a prompt is typed in, and its toolbar.
//!
//! A stand-in that draws the empty box. PARTS.md, "composer", says what goes here.

use rune::{El, col, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, grow, shadows};
use ui_base::{App, Part, Place, radius, shell::COLUMN, type_};

pub struct Composer;

impl Part for Composer {
    fn id(&self) -> &'static str {
        "composer"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Composer(session) = place else { return None };
        let look = app.look();
        let prompt = if session.is_some() {
            "Send a message…"
        } else {
            "Describe a task…"
        };
        let send = Button::new("composer/send")
            .name("Send")
            .icon(&lucide::ARROW_UP)
            .size(Size::IconSm)
            .disabled(true)
            .build(look);
        let attach = Button::new("composer/attach")
            .name("Attach files")
            .icon(&lucide::PAPERCLIP)
            .size(Size::IconSm)
            .variant(Variant::Ghost)
            .muted()
            .build(look);
        let tools = row()
            .items_center()
            .gap(4.0)
            .child(attach)
            .children(app.draw_all(Place::ComposerTools(session)))
            .child(grow())
            .child(send);
        let card = shadows(col(), look.shadow("--shadow-surface"))
            .w_full()
            .padding(8.0)
            .gap(24.0)
            .radius(radius::XL)
            .border(1.0, look.c.border)
            .fill(look.c.composer)
            .child(
                row()
                    .px(6.0)
                    .pt(4.0)
                    .child(text(prompt).font(type_::PROMPT).color(look.c.muted_foreground)),
            )
            .child(tools);
        Some(
            row()
                .w_full()
                .justify_center()
                .px(16.0)
                .pb(16.0)
                .child(row().w_full().max_w(COLUMN).child(card)),
        )
    }
}
