use rune::{Color, Cursor, El, Icon, Tx, icon, row};
use ui_icons::lucide;
use ui_kit::{Button, Size, TRANSITION, Variant};
use ui_theme::{fade, shell::TITLEBAR};

use crate::App;

/// Minimize, maximize and close, at the right end of a titlebar row
/// (`WindowControls.tsx`). `None` on a Mac, whose traffic lights float there instead.
pub fn window_controls(app: &App) -> Option<El> {
    if cfg!(target_os = "macos") {
        return None;
    }
    let windows = cfg!(target_os = "windows");
    let look = app.look();
    let ink = look.c.foreground;
    let button = |key: &str, name: &str, glyph: &'static Icon, size: f32, (fill, lit): (Color, Color)| {
        if windows {
            // Flat against the frame, as Windows' own caption buttons are.
            return row()
                .key(key)
                .role("button")
                .label(name)
                .size(44.0, TITLEBAR)
                .center()
                .cursor(Cursor::Pointer)
                .hover_group()
                .hover_fill(fill)
                .hover_motion(TRANSITION, TRANSITION)
                .press_offset(0.0, 1.0)
                .child(icon(glyph, size).color(look.c.muted_foreground).group_color(lit));
        }
        Button::new(key)
            .name(name)
            .icon(glyph)
            .icon_size(size)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .muted()
            .build(look)
    };
    let soft = (fade(ink, 0.1), ink);
    let red = (Color::srgb(0xe81123), Color::WHITE);
    let maximize = if app.window.get().maximized {
        button("window/maximize", "Restore", &lucide::COPY, 14.0, soft).scale_xy(-1.0, 1.0)
    } else {
        button("window/maximize", "Maximize", &lucide::SQUARE, 14.0, soft)
    };
    Some(
        row()
            .h_full()
            .items_center()
            .gap(if windows { 0.0 } else { 2.0 })
            .child(
                button("window/minimize", "Minimize", &lucide::MINUS, 16.0, soft)
                    .on_press(|_: &mut App, tx: &mut Tx| tx.minimize()),
            )
            .child(maximize.on_press(|_: &mut App, tx: &mut Tx| tx.toggle_maximized()))
            // The request, not the close itself, so whatever guards a close is asked.
            .child(
                button("window/close", "Close", &lucide::X, 16.0, red)
                    .on_press(|_: &mut App, tx: &mut Tx| tx.request_user_close()),
            ),
    )
}
