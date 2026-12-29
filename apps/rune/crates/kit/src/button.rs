use std::f32::consts::{PI, TAU};

use rune::{Color, Cursor, El, Icon, TextStyle, el, icon, row, text};
use ui_theme::{Palette, fade, radius, type_};

use crate::{Look, TRANSITION, shadows, spinner};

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
    /// The Feed's own, two points taller than the rest.
    Post,
    IconPost,
}

/// Chroma under this is a grey with no hue, to Chromium, in a colour written as hex.
const GREY: f32 = 0.02;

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
            Size::Xs => metrics([24.0, 8.0, 6.0, 4.0, radius::MD, 12.0], (12.0, type_::XS.line_height)),
            Size::Icon => metrics([32.0, 0.0, 0.0, 0.0, radius::LG, 16.0], (14.0, 20.0)),
            Size::IconSm => metrics([28.0, 0.0, 0.0, 0.0, radius::MD, 16.0], (14.0, 20.0)),
            Size::IconXs => metrics([24.0, 0.0, 0.0, 0.0, radius::MD, 12.0], (14.0, 20.0)),
            Size::Post => metrics([34.0, 12.0, 9.0, 6.0, radius::LG, 16.0], (14.0, 20.0)),
            Size::IconPost => metrics([34.0, 0.0, 0.0, 0.0, radius::LG, 16.0], (14.0, 20.0)),
        }
    }

    const fn square(self) -> bool {
        matches!(self, Size::Icon | Size::IconSm | Size::IconXs | Size::IconPost)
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
                    // Default's own light sheet says 2%, where the variant says 5.
                    let soft = look.palette == Palette::Default && !look.dark;
                    mix_oklch(c.foreground, if soft { 0.02 } else { 0.05 }, c.secondary)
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
    leading: Option<El>,
    end: Option<(&'static Icon, f32)>,
    /// Which sides `data-icon` pulls in.
    inset: (bool, bool),
    trailing: Option<El>,
    variant: Variant,
    size: Size,
    icon_size: Option<f32>,
    font: Option<TextStyle>,
    label_max: Option<f32>,
    muted: bool,
    ink: Option<Color>,
    rest_ink: Option<Color>,
    accent: Option<Color>,
    icon_ink: Option<Color>,
    spinning: bool,
    busy: bool,
    disabled: bool,
    autofocus: bool,
    open: Option<bool>,
    shadow: Option<&'static [rune::Shadow]>,
    wraps: bool,
}

impl Button {
    /// A default button, keyed `key`, with nothing in it yet.
    pub fn new(key: impl Into<String>) -> Button {
        Button {
            key: key.into(),
            label: None,
            name: None,
            icon: None,
            leading: None,
            end: None,
            inset: (false, false),
            trailing: None,
            variant: Variant::Default,
            size: Size::Default,
            icon_size: None,
            font: None,
            label_max: None,
            muted: false,
            ink: None,
            rest_ink: None,
            accent: None,
            icon_ink: None,
            spinning: false,
            busy: false,
            autofocus: false,
            disabled: false,
            open: None,
            shadow: None,
            wraps: false,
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
        Button::new(key)
            .label(label)
            .size(Size::Sm)
            .font(type_::medium(type_::UI))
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

    /// Anything else ahead of the label, in inks of its own: an agent's mark.
    pub fn leading(mut self, e: El) -> Self {
        self.leading = Some(e);
        self
    }

    /// `<Spinner>` in the icon's place while what it started runs, at the icon's
    /// size and in the button's ink. React nearly always disables it too.
    pub fn spinning(mut self, spinning: bool) -> Self {
        self.spinning = spinning;
        self
    }

    /// Where a caller writes `size-*` on the glyph itself.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Where a caller writes `text-ui` or `font-normal` over the size's own type.
    pub fn font(mut self, font: TextStyle) -> Self {
        self.font = Some(font);
        self
    }

    /// The most the label is wide, where a longer one ends in "…".
    pub fn label_max(mut self, width: f32) -> Self {
        self.label_max = Some(width);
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

    /// `text-*`, in place of the variant's own ink, at rest and on hover.
    pub fn ink(mut self, ink: Color) -> Self {
        self.ink = Some(ink);
        self
    }

    /// `text-*` at rest alone, where hovering brings [`Button::ink`].
    pub fn rest_ink(mut self, ink: Color) -> Self {
        self.rest_ink = Some(ink);
        self
    }

    /// `bg-*/15 text-*`: a tint of `accent`, stronger under the pointer.
    pub fn accent(mut self, accent: Color) -> Self {
        self.accent = Some(accent);
        self
    }

    /// `[&_svg]:text-*`: the glyph's own colour, which hover leaves alone.
    pub fn icon_ink(mut self, ink: Color) -> Self {
        self.icon_ink = Some(ink);
        self
    }

    /// Whether its dialog opens on it. A [`Button::cancel`] says yes by itself.
    pub fn autofocus(mut self, on: bool) -> Self {
        self.autofocus = on;
        self
    }

    /// Off without fading (`disabled:opacity-100`), where a write is in flight
    /// and the label says so.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Half as strong, and deaf to the pointer and Tab. Leave the press handler off too.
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

    /// `h-auto min-h-* py-1 whitespace-normal`: taller where its label needs more
    /// than one line, and never wider than the room it is in.
    pub fn wraps(mut self) -> Self {
        self.wraps = true;
        self
    }

    /// Draws it. Chain `.on_press(…)` on what this answers.
    pub fn build(self, look: &Look) -> El {
        let m = self.size.metrics();
        let mut paint = self.variant.paint(look, self.open == Some(true));
        if let Some(accent) = self.accent {
            (paint.fill, paint.hover, paint.ink) = (fade(accent, 0.15), fade(accent, 0.25), accent);
        }
        let pad = |inset| BORDER + if inset { m.pad_icon } else { m.pad };

        let mut e = row()
            .key(self.key)
            .role("button")
            .center()
            .gap(m.gap)
            .radius(m.radius)
            .border(BORDER, paint.border)
            .focus_border(paint.focus_border)
            .hover_group_pointer();
        e = if self.wraps {
            e.min_h(m.height).py(BORDER + 4.0).max_w_full().shrink()
        } else {
            e.h(m.height)
        };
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
        e = match (self.shadow, paint.shadow) {
            (Some(own), _) => shadows(e, own.iter().copied()),
            (None, Some(name)) => shadows(e, look.shadow(name)),
            (None, None) => e,
        };
        e = match paint.ring {
            Some(ring) => e.focus_ring(3.0, 0.0, ring),
            None => e.no_focus_ring(),
        };

        // `aria-expanded:text-*` outranks whatever ink the caller gave it.
        let flat = matches!(self.variant, Variant::Outline | Variant::Secondary | Variant::Ghost);
        let (ink, rest) = if flat && self.open == Some(true) {
            (paint.ink, None)
        } else {
            let muted = self.muted.then_some(look.c.muted_foreground);
            (self.ink.unwrap_or(paint.ink), self.rest_ink.or(muted))
        };
        let tint = |e: El| match rest {
            Some(rest) => e.color(rest).group_color(ink).hover_motion(TRANSITION, TRANSITION),
            None => e.color(ink),
        };
        let stain = |e: El| match self.icon_ink {
            Some(own) => e.color(own),
            None => tint(e),
        };
        let glyph = self.icon_size.unwrap_or(m.icon);
        e = if self.spinning {
            e.child(spinner(glyph, self.icon_ink.or(rest).unwrap_or(ink)))
        } else {
            e.children(self.leading)
                .children(self.icon.map(|i| stain(icon(i, glyph))))
        };
        let name = self.name.or_else(|| self.label.clone());
        if let Some(label) = self.label {
            let style = self.font.unwrap_or(TextStyle {
                size: m.font,
                line_height: m.line,
                ..type_::medium(type_::UI)
            });
            let mut word = tint(text(label).font(style));
            if let Some(width) = self.label_max {
                word = word.max_w(width).truncate();
            }
            e = e.child(if self.wraps {
                // `leading-[1.5]`, which one line hides.
                let line_height = type_::line(style.size * 1.5);
                word.font(TextStyle { line_height, ..style }).wrap_anywhere().shrink()
            } else {
                word
            });
        }
        e = e.children(self.end.map(|(i, opacity)| stain(icon(i, glyph)).opacity(opacity)));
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
        if self.busy {
            return e.disabled(true).inert();
        }
        if self.disabled {
            return e.disabled(true).inert().layer_opacity(0.5);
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

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const VARIANTS: [(&str, Variant); 6] = [
        ("default", Variant::Default),
        ("outline", Variant::Outline),
        ("secondary", Variant::Secondary),
        ("ghost", Variant::Ghost),
        ("destructive", Variant::Destructive),
        ("danger", Variant::Danger),
    ];

    /// `c` as it lands on black and on white, which gives its alpha away too.
    fn landed(c: Color) -> Vec<f32> {
        let coded = |v: f32| match v <= 0.0031308 {
            true => 12.92 * v,
            false => 1.055 * v.powf(1.0 / 2.4) - 0.055,
        };
        let on = |bg: f32| [c.r, c.g, c.b].map(|v| 255.0 * (coded(v) * c.a + bg * (1.0 - c.a)));
        [on(0.0), on(1.0)].concat()
    }

    /// Every colour the React buttons compute to, read off them in a browser.
    #[test]
    fn paints_what_react_does_in_every_look() {
        let looks: Value = serde_json::from_str(include_str!("../fixtures/buttons.json")).unwrap();
        let mut wrong = Vec::new();
        for (name, seen) in looks.as_object().unwrap() {
            let (id, mode) = name.rsplit_once('-').unwrap();
            let palette = Palette::ALL.into_iter().find(|p| p.id() == id).unwrap();
            let look = Look::new(palette, mode == "dark", false);
            for (state, want) in seen.as_object().unwrap() {
                let (variant, state) = state.split_once('/').unwrap();
                let (_, v) = VARIANTS.into_iter().find(|(n, _)| *n == variant).unwrap();
                let paint = v.paint(&look, state.starts_with("open"));
                let mut check = |what: &str, ours: Color| {
                    let want: Vec<f32> = serde_json::from_value::<Vec<Vec<f32>>>(want[what].clone())
                        .map(|w| w.concat())
                        .unwrap();
                    let ours = landed(ours);
                    if ours.iter().zip(&want).any(|(a, b)| (a - b).abs() > 1.6) {
                        wrong.push(format!("{name} {variant}/{state} {what}: {ours:.0?}, React {want:?}"));
                    }
                };
                check(
                    "fill",
                    if state.ends_with("hover") {
                        paint.hover
                    } else {
                        paint.fill
                    },
                );
                let focus = state == "focus";
                check("border", if focus { paint.focus_border } else { paint.border });
                if focus {
                    check("ring", paint.ring.unwrap_or(Color::TRANSPARENT));
                }
                let ink: Vec<f32> = serde_json::from_value(want["ink"].clone()).unwrap();
                let ours = landed(paint.ink);
                if ours.iter().zip(&ink).any(|(a, b)| (a - b).abs() > 1.6) {
                    wrong.push(format!("{name} {variant}/{state} ink: {ours:.0?}, React {ink:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
