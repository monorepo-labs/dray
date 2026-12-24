//! Every palette as a named square, picked by looking at it (`ThemeSwatches.tsx`).

use std::f32::consts::PI;
use std::sync::OnceLock;

use rune::{Color, Cursor, El, col, el, row, text};
use ui_base::theme::{Palette, Theme};
use ui_base::{App, radius, type_};

use crate::appearance::mode;

/// The colours a swatch takes from the palette it stands for, not the one on screen.
#[derive(Clone, Copy)]
struct Swatch {
    page: Color,
    card: Color,
    border: Color,
    hover: Color,
    ring: Color,
}

/// Read once: a palette's colours never change while the app runs.
fn swatch(palette: Palette, dark: bool) -> Swatch {
    static ALL: OnceLock<Vec<[Swatch; 2]>> = OnceLock::new();
    let read = |palette, dark| {
        let look = Theme::new(palette, dark, false);
        Swatch {
            page: look.c.background,
            card: look.var("--surface-card"),
            border: look.c.border,
            hover: ui_base::fade(look.c.muted_foreground, 0.6),
            ring: look.c.ring,
        }
    };
    let all = ALL.get_or_init(|| Palette::ALL.map(|p| [read(p, false), read(p, true)]).into());
    all[palette as usize][dark as usize]
}

/// What the reader calls it.
const fn label(palette: Palette) -> &'static str {
    match palette {
        Palette::Default => "Dray",
        Palette::Catppuccin => "Catppuccin",
        Palette::Cobalt2 => "Cobalt2",
        Palette::OneDarkPro => "One Dark Pro",
        Palette::Gruvbox => "Gruvbox",
    }
}

pub fn swatches(app: &App) -> El {
    let look = app.look();
    let one = |palette: Palette| {
        let on = look.palette == palette;
        // The reader's mode as that palette draws it, not as the one on screen
        // does: a dark-only palette leaves a light reader's others light.
        let dark = match mode(app) {
            "light" => false,
            "system" => app.window.get().system_dark,
            _ => true,
        };
        let c = swatch(palette, dark || !palette.has_light());
        let square = el().size(48.0, 48.0).radius(radius::MD).fill(c.page).linear_gradient(
            PI * 0.75,
            [
                (0.0, c.card.alpha(0.0)),
                (0.52, c.card.alpha(0.0)),
                (0.52, c.card),
                (1.0, c.card),
            ],
        );
        let square = if on {
            square.outline(2.0, 2.0, c.ring)
        } else {
            square
                .border(1.0, c.border)
                .group_border(c.hover)
                .focus_ring(1.0, -1.0, c.ring)
        };
        let ink = if on { look.c.foreground } else { look.c.muted_foreground };
        col()
            .key(format!("settings/theme/{}", palette.id()))
            .role("radio")
            .label(label(palette))
            .checked(on)
            .items_center()
            .gap(6.0)
            .cursor(Cursor::Pointer)
            .hover_group_pointer()
            .no_focus_ring()
            .child(square)
            .child(text(label(palette)).font(type_::UI).color(ink))
            .on_press(move |app: &mut App| {
                app.prefs.set("ade.theme", palette.id());
                app.set_palette(palette);
            })
    };
    row()
        .key("settings/theme")
        .role("radiogroup")
        .label("Theme")
        .focus_group()
        .w_full()
        .items_start()
        .justify_around()
        .gap(12.0)
        .children(Palette::ALL.map(one))
}
