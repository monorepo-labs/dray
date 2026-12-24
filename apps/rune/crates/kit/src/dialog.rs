use rune::{Color, Cursor, Curve, Easing, El, SpringPair, Transition, Tx, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{radius, type_};

use crate::{FADE, Layer, Look, SHADOW_LG, TRANSITION, focus_ring, headless, popover_surface, shadows};

/// The scrim lifts slower than anything else fades.
const LIFT: Curve = Curve::tween(0.25, Easing::cubic(0.4, 0.0, 0.2, 1.0));

/// `dialog.tsx` and `alert-dialog.tsx`.
///
/// One the reader opened opens on its first field, or its first control where
/// it has none. An alert opens on its [`crate::Button::cancel`], wherever that sits.
pub struct Dialog {
    key: String,
    title: String,
    description: Option<String>,
    body: Vec<El>,
    footer: Vec<El>,
    width: f32,
    alert: bool,
    dismissible: bool,
    cross: bool,
}

impl Dialog {
    /// One the reader opened, and may close with its cross, Escape or a press outside.
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Dialog {
        Dialog {
            key: key.into(),
            title: title.into(),
            description: None,
            body: Vec::new(),
            footer: Vec::new(),
            width: 400.0,
            alert: false,
            dismissible: true,
            cross: true,
        }
    }

    /// One that needs an answer: no cross, and a press outside does nothing.
    pub fn alert(key: impl Into<String>, title: impl Into<String>) -> Dialog {
        Dialog {
            alert: true,
            cross: false,
            ..Dialog::new(key, title)
        }
    }

    /// The quiet sentence under the title.
    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// Something under the header, 16px below what came before it.
    pub fn child(mut self, e: El) -> Self {
        self.body.push(e);
        self
    }

    /// Right-aligned, in order: the destructive or confirming button goes last.
    pub fn footer(mut self, buttons: impl IntoIterator<Item = El>) -> Self {
        self.footer.extend(buttons);
        self
    }

    /// How wide it is, 400 unless told.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// No cross, where the header's right end holds a control of its own.
    pub fn no_cross(mut self) -> Self {
        self.cross = false;
        self
    }

    /// Neither Escape nor a press outside closes it, while something it started
    /// still runs. A cross still shows, and still closes: drop it with
    /// [`Dialog::no_cross`].
    pub fn held(mut self) -> Self {
        self.dismissible = false;
        self
    }

    /// Floats it. `close` runs when the reader dismisses it.
    pub fn build<S: 'static>(self, look: &Look, layer: &mut Layer, close: impl Fn(&mut S, &mut Tx) + Clone + 'static) {
        let c = &look.c;
        let lines = |words: String, style, ink| text(words).font(style).color(ink).wrap();
        let title = lines(
            self.title.clone(),
            type_::medium(type_::UI),
            look.var("--popover-foreground"),
        );
        let about = self
            .description
            .clone()
            .map(|d| lines(d, type_::UI, c.muted_foreground));
        let mut card = shadows(col(), SHADOW_LG)
            .w_full()
            .max_w(self.width)
            .padding(20.0)
            .gap(16.0)
            .radius(radius::XL)
            .border(1.0, c.border)
            .border_layout()
            .child(col().gap(6.0).child(title).children(about))
            .children(self.body);
        if !self.footer.is_empty() {
            card = card.child(row().justify_end().gap(8.0).children(self.footer));
        }
        if self.cross {
            let close = close.clone();
            let glyph = icon(&lucide::X, 16.0)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .hover_motion(TRANSITION, TRANSITION);
            let button = el()
                .key(format!("{}/close", self.key))
                .role("button")
                .label("Close")
                .radius(radius::SM)
                .cursor(Cursor::Pointer)
                .hover_group_pointer()
                .child(glyph)
                .on_press(move |s: &mut S, tx: &mut Tx| close(s, tx));
            card = card.child(focus_ring(look, button).pin(None, Some(20.0), Some(20.0), None));
        }

        let closes = self.dismissible && !self.alert;
        let fade = SpringPair::new(FADE, FADE);
        let mut scrim = el()
            .fill(Color::BLACK.alpha(0.5))
            .transition(Transition::opacity().springs(fade));
        if closes {
            // Lifts under the pointer because a press there closes it. Light lifts
            // less, its scrim already reading thinner over a bright page.
            let lifted = if look.dark { 0.4 } else { 0.48 };
            scrim = scrim.hover_fill(Color::BLACK.alpha(lifted)).hover_motion(LIFT, LIFT);
        }
        headless::Dialog::new(self.key)
            .open(true)
            .role(if self.alert { "alertdialog" } else { "dialog" })
            .label(self.title)
            .description(self.description.unwrap_or_default())
            .click_outside(closes)
            .close_disabled(!self.dismissible)
            .scrim(scrim)
            .layer_box(col().center())
            .content(popover_surface(look, card).transition(Transition::scale(0.95).springs(fade)))
            .on_close_tx(close)
            .build(layer);
    }
}
