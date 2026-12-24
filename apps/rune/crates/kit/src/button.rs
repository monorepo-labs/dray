use rune::{Color, Cursor, El, Icon, icon, row, text};
use ui_theme::{fade, mix, radius, type_};

use crate::{Look, focus_ring, shadows};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    #[default]
    Default,
    Outline,
    Secondary,
    Ghost,
    Destructive,
    /// `AlertDialogAction destructive`: solid red, for the button that does it.
    Danger,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    #[default]
    Default,
    Sm,
    Xs,
    Icon,
    IconSm,
    IconXs,
}

impl Size {
    /// Height, side padding with React's clear 1px border in it, gap, radius, icon and font size.
    const fn metrics(self) -> (f32, f32, f32, f32, f32, f32) {
        match self {
            Size::Default => (32.0, 11.0, 6.0, radius::LG, 16.0, 14.0),
            Size::Sm => (28.0, 11.0, 4.0, radius::MD, 14.0, 12.8),
            Size::Xs => (24.0, 9.0, 4.0, radius::MD, 12.0, 12.0),
            Size::Icon => (32.0, 0.0, 0.0, radius::LG, 16.0, 14.0),
            Size::IconSm => (28.0, 0.0, 0.0, radius::MD, 16.0, 14.0),
            Size::IconXs => (24.0, 0.0, 0.0, radius::MD, 12.0, 12.0),
        }
    }

    const fn square(self) -> bool {
        matches!(self, Size::Icon | Size::IconSm | Size::IconXs)
    }
}

/// `button.tsx`. An icon-only one needs [`Button::name`], which screen readers
/// say and the tooltip shows.
pub struct Button {
    key: String,
    label: Option<String>,
    name: Option<String>,
    icon: Option<&'static Icon>,
    spinning: bool,
    trailing: Option<El>,
    variant: Variant,
    size: Size,
    icon_size: Option<f32>,
    font: Option<rune::TextStyle>,
    muted: bool,
    rest: Option<Color>,
    accent: Option<Color>,
    ink: Option<Color>,
    icon_ink: Option<Color>,
    disabled: bool,
    open: Option<bool>,
    shadow: Option<&'static [rune::Shadow]>,
    leading: Option<El>,
    busy: bool,
    wraps: bool,
}

impl Button {
    pub fn new(key: impl Into<String>) -> Button {
        Button {
            key: key.into(),
            label: None,
            name: None,
            icon: None,
            spinning: false,
            trailing: None,
            variant: Variant::Default,
            size: Size::Default,
            icon_size: None,
            font: None,
            muted: false,
            rest: None,
            accent: None,
            ink: None,
            icon_ink: None,
            disabled: false,
            open: None,
            shadow: None,
            leading: None,
            busy: false,
            wraps: false,
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Where a caller writes `size-*` on the glyph itself.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Where a caller writes `text-ui` or `font-normal` over the size's own type.
    pub fn font(mut self, font: rune::TextStyle) -> Self {
        self.font = Some(font);
        self
    }

    /// A 14px spinner before the label, in place of any icon, while what it started runs.
    pub fn spinning(mut self, spinning: bool) -> Self {
        self.spinning = spinning;
        self
    }

    /// Drawn ahead of the label: a spinner, or a mark that isn't one of the app's icons.
    pub fn leading(mut self, e: El) -> Self {
        self.leading = Some(e);
        self
    }

    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(e);
        self
    }

    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// `text-muted-foreground`, taking the full ink on hover.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Its icon and label in `ink`, taking the full ink on hover.
    pub fn rest(mut self, ink: Color) -> Self {
        self.rest = Some(ink);
        self
    }

    /// A soft chip in one of the accents: its ink, on 15% of itself and 25% on hover.
    pub fn accent(mut self, accent: Color) -> Self {
        self.accent = Some(accent);
        self
    }

    /// `text-*`, in place of the variant's own ink, at rest and on hover.
    pub fn ink(mut self, ink: Color) -> Self {
        self.ink = Some(ink);
        self
    }

    /// `[&_svg]:text-*`: the glyph's own colour, which hover leaves alone.
    pub fn icon_ink(mut self, ink: Color) -> Self {
        self.icon_ink = Some(ink);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A menu's trigger: filled and in full ink while open, and does not dip when pressed.
    pub fn menu_open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Where a caller writes `shadow-*` over the variant's own.
    pub fn shadow(mut self, shadow: &'static [rune::Shadow]) -> Self {
        self.shadow = Some(shadow);
        self
    }

    /// Off without fading (`disabled:opacity-100`), where a write is in flight
    /// and the label says so.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// `h-auto min-h-* py-1 whitespace-normal`: taller where its label needs more
    /// than one line, and never wider than the room it is in.
    pub fn wraps(mut self) -> Self {
        self.wraps = true;
        self
    }

    pub fn build(self, look: &Look) -> El {
        let c = &look.c;
        let (height, pad, gap, corner, glyph, font) = self.size.metrics();
        let soft = look.fill_soft();
        let clear = Color::TRANSPARENT;
        let (fill, hover, ink) = match self.variant {
            Variant::Default => (
                c.button_primary,
                fade(c.button_primary, 0.9),
                c.button_primary_foreground,
            ),
            Variant::Outline if look.dark => (fade(c.input, 0.3), fade(c.input, 0.5), c.foreground),
            Variant::Outline => (c.card, soft, c.foreground),
            Variant::Secondary => (
                c.secondary,
                mix(c.foreground, 0.05, c.secondary),
                look.var("--secondary-foreground"),
            ),
            Variant::Ghost if look.dark => (clear, fade(c.muted, 0.5), c.foreground),
            Variant::Ghost => (clear, look.fill_ghost(), c.foreground),
            Variant::Destructive => {
                let (rest, over) = if look.dark { (0.2, 0.3) } else { (0.1, 0.2) };
                (fade(c.destructive, rest), fade(c.destructive, over), c.destructive)
            }
            Variant::Danger => (c.destructive, fade(c.destructive, 0.9), rune::Color::WHITE),
        };
        let (fill, hover, ink) = match self.accent {
            Some(a) => (fade(a, 0.15), fade(a, 0.25), a),
            None => (fill, hover, ink),
        };
        let ink = self.ink.unwrap_or(ink);
        // `aria-expanded:`, which is stronger than the hover on chrome.
        let held = (self.open == Some(true)).then_some(match self.variant {
            // `dark:bg-input/30` outranks it.
            Variant::Outline if look.dark => fill,
            Variant::Ghost | Variant::Outline => soft,
            Variant::Secondary => c.secondary,
            _ => hover,
        });
        let quiet = self.rest.or(self.muted.then_some(c.muted_foreground));
        let rest_ink = quiet.filter(|_| held.is_none()).unwrap_or(ink);

        let mut e = row()
            .key(self.key)
            .role("button")
            .center()
            .gap(gap)
            .radius(corner)
            .fill(held.unwrap_or(fill))
            .hover_fill(
                held.filter(|_| !(look.dark && matches!(self.variant, Variant::Outline)))
                    .unwrap_or(hover),
            )
            .hover_group_pointer()
            .cursor(Cursor::Pointer);
        e = if self.wraps {
            // CSS counts the border every button has as 1px of its padding.
            e.min_h(height).py(5.0).max_w_full().shrink()
        } else {
            e.h(height)
        };
        e = if self.size.square() { e.w(height) } else { e.px(pad) };
        e = match self.variant {
            _ if self.shadow.is_some() => shadows(e, self.shadow.into_iter().flatten().copied()),
            Variant::Default | Variant::Danger => shadows(e, look.shadow("--shadow-button")),
            Variant::Secondary => shadows(e, look.shadow("--shadow-surface")),
            Variant::Outline => e.border(1.0, if look.dark { c.input } else { c.border }),
            _ => e,
        };
        if self.variant != Variant::Outline {
            // Every button has a border, so focus has one to colour.
            e = e.border(1.0, clear);
        }
        let tint = |e: El| {
            if quiet.is_some() {
                e.color(rest_ink).group_color(ink)
            } else {
                e.color(ink)
            }
        };
        if self.spinning {
            e = e.child(crate::spinner(14.0, rest_ink));
        } else if let Some(i) = self.icon {
            let i = icon(i, self.icon_size.unwrap_or(glyph));
            e = e.child(match self.icon_ink {
                Some(own) => i.color(own),
                None => tint(i),
            });
        }
        e = e.children(self.leading);
        let name = self.name.or_else(|| self.label.clone());
        if let Some(label) = self.label {
            let style = self.font.unwrap_or(rune::TextStyle {
                size: font,
                line_height: 20.0,
                ..type_::medium(type_::UI)
            });
            let word = tint(text(label).font(style));
            e = e.child(if self.wraps {
                // `leading-[1.5]`, which one line hides.
                let line_height = style.size * 1.5;
                word.font(rune::TextStyle { line_height, ..style })
                    .wrap_anywhere()
                    .shrink()
            } else {
                word
            });
        }
        e = e.children(self.trailing);
        if let Some(name) = name {
            e = e.label(name);
        }
        e = match self.open {
            Some(open) => e.expanded(open),
            None => e.press_offset(0.0, 1.0),
        };
        if self.busy {
            e = e.disabled(true);
        } else if self.disabled {
            e = e.disabled(true).opacity(0.5);
        }
        match self.variant {
            Variant::Danger => e.focus_ring(3.0, 0.0, fade(c.destructive, 0.4)).focus_border(c.ring),
            Variant::Destructive => e
                .focus_ring(3.0, 0.0, fade(c.destructive, if look.dark { 0.4 } else { 0.2 }))
                .focus_border(fade(c.destructive, 0.4)),
            _ => focus_ring(look, e).focus_border(c.ring),
        }
    }
}
