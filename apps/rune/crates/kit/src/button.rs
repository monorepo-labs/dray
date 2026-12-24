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
    /// Height, side padding, gap, radius, icon and font size.
    const fn metrics(self) -> (f32, f32, f32, f32, f32, f32) {
        match self {
            Size::Default => (32.0, 10.0, 6.0, radius::LG, 16.0, 14.0),
            Size::Sm => (28.0, 10.0, 4.0, radius::MD, 14.0, 12.8),
            Size::Xs => (24.0, 8.0, 4.0, radius::MD, 12.0, 12.0),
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
    glyph: Option<El>,
    trailing: Option<El>,
    variant: Variant,
    size: Size,
    icon_size: Option<f32>,
    muted: bool,
    regular: bool,
    label_max: Option<f32>,
    ink: Option<Color>,
    icon_ink: Option<Color>,
    disabled: bool,
    open: Option<bool>,
}

impl Button {
    pub fn new(key: impl Into<String>) -> Button {
        Button {
            key: key.into(),
            label: None,
            name: None,
            icon: None,
            glyph: None,
            trailing: None,
            variant: Variant::Default,
            size: Size::Default,
            icon_size: None,
            muted: false,
            regular: false,
            label_max: None,
            ink: None,
            icon_ink: None,
            disabled: false,
            open: None,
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

    /// Any drawing in the icon's place: a spinner, or a mark with colours of its own.
    pub fn glyph(mut self, glyph: El) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// `font-normal`, for a button that reads as a field.
    pub fn regular(mut self) -> Self {
        self.regular = true;
        self
    }

    /// The label's widest, past which it is cut with an ellipsis.
    pub fn label_max(mut self, width: f32) -> Self {
        self.label_max = Some(width);
        self
    }

    /// Where a caller writes `size-*` on the glyph itself.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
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

    /// A menu's trigger: lit while open, and does not dip when pressed.
    pub fn menu_open(mut self, open: bool) -> Self {
        self.open = Some(open);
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
            Variant::Ghost => (clear, soft, c.foreground),
            Variant::Destructive => {
                let (rest, over) = if look.dark { (0.2, 0.3) } else { (0.1, 0.2) };
                (fade(c.destructive, rest), fade(c.destructive, over), c.destructive)
            }
        };
        let ink = self.ink.unwrap_or(ink);
        let held = self.open == Some(true);
        let rest_ink = if self.muted && !held { c.muted_foreground } else { ink };
        // `aria-expanded:bg-*`, which the dark outline's own fill outranks.
        let open_fill = match self.variant {
            Variant::Outline if look.dark => fill,
            Variant::Outline | Variant::Ghost => soft,
            _ => fill,
        };

        let mut e = row()
            .key(self.key)
            .role("button")
            .h(height)
            .center()
            .gap(gap)
            .radius(corner)
            .fill(if held { open_fill } else { fill })
            .hover_fill(hover)
            .hover_group()
            .cursor(Cursor::Pointer);
        e = if self.size.square() { e.w(height) } else { e.px(pad) };
        e = match self.variant {
            Variant::Default => shadows(e, look.shadow("--shadow-button")),
            Variant::Secondary => shadows(e, look.shadow("--shadow-surface")),
            Variant::Outline => e.border(1.0, if look.dark { c.input } else { c.border }),
            _ => e,
        };
        let tint = |e: El| {
            if self.muted {
                e.color(rest_ink).group_color(ink)
            } else {
                e.color(ink)
            }
        };
        if let Some(i) = self.icon {
            let i = icon(i, self.icon_size.unwrap_or(glyph));
            e = e.child(match self.icon_ink {
                Some(own) => i.color(own),
                None => tint(i),
            });
        }
        e = e.children(self.glyph);
        let name = self.name.or_else(|| self.label.clone());
        if let Some(label) = self.label {
            let style = rune::TextStyle {
                size: font,
                line_height: 20.0,
                ..if self.regular {
                    type_::UI
                } else {
                    type_::medium(type_::UI)
                }
            };
            let mut label = text(label).font(style);
            if let Some(width) = self.label_max {
                label = label.max_w(width).truncate();
            }
            e = e.child(tint(label));
        }
        e = e.children(self.trailing);
        if let Some(name) = name {
            e = e.label(name);
        }
        e = match self.open {
            Some(open) => e.expanded(open),
            None => e.press_offset(0.0, 1.0),
        };
        if self.disabled {
            e = e.disabled(true).layer_opacity(0.5);
        }
        focus_ring(look, e)
    }
}
