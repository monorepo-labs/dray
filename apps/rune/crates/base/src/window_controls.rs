use rune::{Color, Cursor, El, Icon, Tx, row};
use ui_icons::lucide;
use ui_kit::{Button, Size, Variant};
use ui_theme::shell::TITLEBAR;

use crate::App;

/// Minimize, maximize and close, at the right end of a titlebar row
/// (`WindowControls.tsx`). `None` on a Mac, whose traffic lights float there instead.
pub fn window_controls(app: &App) -> Option<El> {
    if cfg!(target_os = "macos") {
        return None;
    }
    let windows = cfg!(target_os = "windows");
    let button = |key: &str, name: &str, icon: &'static Icon, size: f32, act: fn(&mut App, &mut Tx)| {
        let button = Button::new(key)
            .name(name)
            .icon(icon)
            .icon_size(size)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .muted()
            .build(app.look())
            .cursor(Cursor::Default)
            .on_press(act);
        // Flat against the frame, as Windows' own caption buttons are.
        if windows {
            button.size(44.0, TITLEBAR).radius(0.0)
        } else {
            button
        }
    };
    let (name, glyph) = if app.window.get().maximized {
        ("Restore", &lucide::COPY)
    } else {
        ("Maximize", &lucide::SQUARE)
    };
    let close = button("window/close", "Close", &lucide::X, 16.0, |_, tx| tx.close_window());
    Some(
        row()
            .h_full()
            .items_center()
            .gap(if windows { 0.0 } else { 2.0 })
            .child(button("window/minimize", "Minimize", &lucide::MINUS, 16.0, |_, tx| {
                tx.minimize()
            }))
            .child(button("window/maximize", name, glyph, 14.0, |_, tx| {
                tx.toggle_maximized()
            }))
            .child(if windows {
                close.hover_fill(Color::srgb(0xe81123))
            } else {
                close
            }),
    )
}
