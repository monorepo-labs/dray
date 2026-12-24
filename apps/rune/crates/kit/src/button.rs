use std::f32::consts::{PI, TAU};

use rune::{Color, Cursor, El, Icon, el, icon, row, text};
use ui_theme::{fade, radius, type_};

use crate::{Look, TRANSITION, shadows};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    #[default]
    Default,
    Outline,
    Secondary,
    Ghost,
    Destructive,
    /// `AlertDialogAction destructive`: solid red, for the one thing a dialog asks about.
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

/// Chroma under this is a grey, to CSS.
const GREY: f32 = 4e-4;

/// Every button's 1px border takes room, drawn or not.
const BORDER: f32 = 1.0;

struct Metrics {
    height: f32,
    pad: f32,
    /// The padding beside a glyph marked `data-icon`.
    pad_icon: f32,
    gap: f32,
    radius: f32,
    icon: f32,
    font: f32,
    line: f32,
}

const fn metrics([height, pad, pad_icon, gap, radius, icon]: [f32; 6], (font, line): (f32, f32)) -> Metrics {
    Metrics {
        height,
        pad,
        pad_icon,
        gap,
        radius,
        icon,
        font,
        line,
    }
}

impl Size {
    const fn metrics(self) -> Metrics {
        match self {
            Size::Default => metrics([32.0, 10.0, 8.0, 6.0, radius::LG, 16.0], (14.0, 20.0)),
            Size::Sm => metrics([28.0, 10.0, 6.0, 4.0, radius::MD, 14.0], (12.8, 20.0)),
            Size::Xs => metrics([24.0, 8.0, 6.0, 4.0, radius::MD, 12.0], (12.0, 16.0)),
            Size::Icon => metrics([32.0, 0.0, 0.0, 0.0, radius::LG, 16.0], (14.0, 20.0)),
            Size::IconSm => metrics([28.0, 0.0, 0.0, 0.0, radius::MD, 16.0], (14.0, 20.0)),
            Size::IconXs => metrics([24.0, 0.0, 0.0, 0.0, radius::MD, 12.0], (14.0, 20.0)),
        }
    }

    const fn square(self) -> bool {
        matches!(self, Size::Icon | Size::IconSm | Size::IconXs)
    }
}

/// What a variant paints in one look, with nothing pressed or focused unless it says so.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Paint {
    fill: Color,
    hover: Color,
    border: Color,
    focus_border: Color,
    ring: Option<Color>,
    ink: Color,
    shadow: Option<&'static str>,
}

impl Variant {
    fn paint(self, look: &Look, open: bool) -> Paint {
        let c = &look.c;
        let clear = Color::TRANSPARENT;
        let base = Paint {
            fill: clear,
            hover: clear,
            border: clear,
            focus_border: c.ring,
            ring: Some(fade(c.ring, 0.5)),
            ink: c.foreground,
            shadow: None,
        };
        match self {
            Variant::Default => Paint {
                fill: c.button_primary,
                hover: fade(c.button_primary, 0.9),
                ink: c.button_primary_foreground,
                shadow: Some("--shadow-button"),
                ..base
            },
            // Open changes nothing in dark: its `dark:bg-input/30` outranks `aria-expanded`.
            Variant::Outline if look.dark => Paint {
                fill: fade(c.input, 0.3),
                hover: fade(c.input, 0.5),
                border: c.input,
                focus_border: c.input,
                ..base
            },
            Variant::Outline => Paint {
                fill: if open { look.fill_soft() } else { c.card },
                hover: look.fill_soft(),
                border: c.border,
                ..base
            },
            Variant::Secondary => Paint {
                fill: c.secondary,
                hover: if open {
                    c.secondary
                } else {
                    mix_oklch(c.foreground, 0.05, c.secondary)
                },
                ink: look.var("--secondary-foreground"),
                shadow: Some("--shadow-surface"),
                // A `none` inside a longer `box-shadow` voids all of it, the ring
                // with it: React's focused secondary has no ring in the dark.
                ring: base.ring.filter(|_| !look.shadow("--shadow-surface").is_empty()),
                ..base
            },
            Variant::Ghost => Paint {
                fill: if open { look.fill_soft() } else { clear },
                hover: match look.dark {
                    true => fade(c.muted, 0.5),
                    false if open || look.var("--fill-soft").a > 0.0 => look.fill_soft(),
                    false => fade(c.muted, 0.7),
                },
                ..base
            },
            Variant::Destructive => {
                let (rest, over, ring) = if look.dark { (0.2, 0.3, 0.4) } else { (0.1, 0.2, 0.2) };
                Paint {
                    fill: fade(c.destructive, rest),
                    hover: fade(c.destructive, over),
                    focus_border: fade(c.destructive, 0.4),
                    ring: Some(fade(c.destructive, ring)),
                    ink: c.destructive,
                    ..base
                }
            }
            Variant::Danger => Paint {
                fill: c.destructive,
                hover: fade(c.destructive, 0.9),
                ring: Some(fade(c.destructive, 0.4)),
                ink: Color::WHITE,
                shadow: Some("--shadow-button"),
                ..base
            },
        }
    }
}

/// `button.tsx`. An icon-only one needs [`Button::name`], which screen readers
/// say and the tooltip shows.
pub struct Button {
    key: String,
    label: Option<String>,
    name: Option<String>,
    icon: Option<&'static Icon>,
    end: Option<(&'static Icon, f32)>,
    /// Which sides `data-icon` pulls in.
    inset: (bool, bool),
    trailing: Option<El>,
    variant: Variant,
    size: Size,
    icon_size: Option<f32>,
    font_size: Option<f32>,
    muted: bool,
    disabled: bool,
    autofocus: bool,
    open: Option<bool>,
}

impl Button {
    /// A default button, keyed `key`, with nothing in it yet.
    pub fn new(key: impl Into<String>) -> Button {
        Button {
            key: key.into(),
            label: None,
            name: None,
            icon: None,
            end: None,
            inset: (false, false),
            trailing: None,
            variant: Variant::Default,
            size: Size::Default,
            icon_size: None,
            font_size: None,
            muted: false,
            autofocus: false,
            disabled: false,
            open: None,
        }
    }

    /// `AlertDialogCancel`: a small outline at 13px, which its dialog opens on.
    pub fn cancel(key: impl Into<String>, label: impl Into<String>) -> Button {
        Button {
            autofocus: true,
            ..Button::action(key, label).variant(Variant::Outline)
        }
    }

    /// `AlertDialogAction`: small, at 13px. [`Variant::Danger`] where it destroys something.
    pub fn action(key: impl Into<String>, label: impl Into<String>) -> Button {
        Button::new(key).label(label).size(Size::Sm).font_size(13.0)
    }

    /// The words on it.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What a screen reader says, where that is not the label.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// A glyph before the label, at the button's own padding.
    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// `data-icon="inline-start"`: a leading glyph that pulls its side in.
    pub fn icon_start(mut self, icon: &'static Icon) -> Self {
        self.inset.0 = true;
        self.icon(icon)
    }

    /// `data-icon="inline-end"`: a trailing glyph that pulls its side in.
    /// `opacity` is the caller's own on the glyph.
    pub fn icon_end(mut self, icon: &'static Icon, opacity: f32) -> Self {
        self.inset.1 = true;
        self.end = Some((icon, opacity));
        self
    }

    /// Where a caller writes `size-*` on the glyph itself.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Where a caller writes `text-ui` or `text-sm` on the button.
    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = Some(size);
        self
    }

    /// Anything else after the label: a count, a spinner.
    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(e);
        self
    }

    /// Which of `buttonVariants` it is.
    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }

    /// Its height and everything that follows from it.
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// `text-muted-foreground`, taking the full ink on hover.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Half as strong, and deaf to the pointer and Tab. Leave the press handler off too.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A menu's trigger: holds its fill while open, and does not dip when pressed.
    pub fn menu_open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Draws it. Chain `.on_press(…)` on what this answers.
    pub fn build(self, look: &Look) -> El {
        let m = self.size.metrics();
        let paint = self.variant.paint(look, self.open == Some(true));
        let pad = |inset| BORDER + if inset { m.pad_icon } else { m.pad };

        let mut e = row()
            .key(self.key)
            .role("button")
            .h(m.height)
            .center()
            .gap(m.gap)
            .radius(m.radius)
            .border(BORDER, paint.border)
            .focus_border(paint.focus_border)
            .hover_group_pointer();
        e = if self.size.square() {
            e.w(m.height)
        } else {
            e.pl(pad(self.inset.0)).pr(pad(self.inset.1))
        };
        e = if self.variant == Variant::Outline {
            // `bg-clip-padding`: a border this thin over the fill would read darker.
            let fill = el()
                .pin(Some(BORDER), Some(BORDER), Some(BORDER), Some(BORDER))
                .radius(m.radius - BORDER)
                .fill(paint.fill)
                .group_fill(paint.hover)
                .hover_motion(TRANSITION, TRANSITION);
            e.child(fill)
        } else {
            e.fill(paint.fill).hover_fill(paint.hover)
        };
        if let Some(shadow) = paint.shadow {
            e = shadows(e, look.shadow(shadow));
        }
        e = match paint.ring {
            Some(ring) => e.focus_ring(3.0, 0.0, ring),
            None => e.no_focus_ring(),
        };

        let tint = |e: El| {
            if self.muted {
                e.color(look.c.muted_foreground)
                    .group_color(look.c.foreground)
                    .hover_motion(TRANSITION, TRANSITION)
            } else {
                e.color(paint.ink)
            }
        };
        let glyph = self.icon_size.unwrap_or(m.icon);
        e = e.children(self.icon.map(|i| tint(icon(i, glyph))));
        let name = self.name.or_else(|| self.label.clone());
        if let Some(label) = self.label {
            let style = rune::TextStyle {
                size: self.font_size.unwrap_or(m.font),
                line_height: m.line,
                ..type_::medium(type_::UI)
            };
            e = e.child(tint(text(label).font(style)));
        }
        e = e.children(self.end.map(|(i, opacity)| tint(icon(i, glyph)).opacity(opacity)));
        e = e.children(self.trailing);
        if let Some(name) = name {
            e = e.label(name);
        }
        e = match self.open {
            Some(open) => e.expanded(open),
            None => e.press_offset(0.0, 1.0).press_motion(TRANSITION, TRANSITION),
        };
        if self.autofocus {
            e = e.autofocus();
        }
        if self.disabled {
            return e.disabled(true).inert().dim(0.5);
        }
        e.cursor(Cursor::Pointer).hover_motion(TRANSITION, TRANSITION)
    }
}

/// `color-mix(in oklch, a p, b)`. Off grey it turns the hue where oklab cuts across it.
fn mix_oklch(a: Color, p: f32, b: Color) -> Color {
    let polar = |c: Color| {
        let [l, x, y, alpha] = c.to_oklab();
        (l, x.hypot(y), y.atan2(x), alpha)
    };
    let ((al, ac, ah, aa), (bl, bc, bh, ba)) = (polar(a), polar(b));
    // A grey has no hue of its own, so it takes the other's.
    let hue = match (ac < GREY, bc < GREY) {
        (true, _) => bh,
        (_, true) => ah,
        _ => bh + ((ah - bh + PI).rem_euclid(TAU) - PI) * p,
    };
    let at = |a: f32, b: f32| b + (a - b) * p;
    let chroma = at(ac, bc);
    Color::from_oklab([at(al, bl), chroma * hue.cos(), chroma * hue.sin(), at(aa, ba)])
}
