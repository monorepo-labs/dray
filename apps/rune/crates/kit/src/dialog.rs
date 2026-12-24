use std::ops::Range;

use rune::{Color, Cursor, Curve, Easing, El, Span, Transition, Tx, col, el, icon, rich, row, text};
use ui_icons::lucide;
use ui_theme::{radius, type_};

use crate::{ANIMATE, Layer, Look, SHADOW_LG, TRANSITION, focus_ring, headless, popover_surface, shadows};

/// The scrim lifts slower than anything else fades.
const LIFT: Curve = Curve::tween(0.25, Easing::cubic(0.4, 0.0, 0.2, 1.0));

/// `dialog.tsx` and `alert-dialog.tsx`.
///
/// One the reader opened opens on its first field, else on its first button. One
/// whose body holds buttons and no field says which with `El::autofocus`. An
/// alert opens on its [`crate::Button::cancel`], wherever that sits.
pub struct Dialog {
    key: String,
    title: String,
    title_end: Option<El>,
    description: Option<String>,
    described: Option<El>,
    strong: Option<Range<usize>>,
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
            title_end: None,
            description: None,
            described: None,
            strong: None,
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

    /// The description where part of it is coloured or in code: `shown` is drawn
    /// and `text` is what a screen reader says.
    pub fn described(mut self, text: impl Into<String>, shown: El) -> Self {
        self.described = Some(shown);
        self.description(text)
    }

    /// Bytes of the description in the page's own ink and medium, as a name in it is written.
    pub fn strong(mut self, range: Range<usize>) -> Self {
        self.strong = Some(range);
        self
    }

    /// A header whose right end holds a control of its own, so there is no
    /// close cross. The title's row is 28px high with or without one.
    pub fn title_end(mut self, control: Option<El>) -> Self {
        self.cross = false;
        self.title_end = Some(control.unwrap_or_else(el));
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

    /// `showClose={false}`: no cross, where something else closes it or nothing does.
    pub fn no_cross(mut self) -> Self {
        self.cross = false;
        self
    }

    /// Neither Escape nor a press outside closes it, while something it started
    /// still runs. A cross still shows, and still closes.
    pub fn held(mut self) -> Self {
        self.dismissible = false;
        self
    }

    /// Floats it. `close` runs when the reader dismisses it.
    pub fn build<S: 'static>(self, look: &Look, layer: &mut Layer, close: impl Fn(&mut S, &mut Tx) + Clone + 'static) {
        let c = &look.c;
        let title = text(self.title.clone())
            .font(type_::medium(type_::UI))
            .color(look.var("--popover-foreground"))
            .wrap();
        let title = match self.title_end {
            Some(end) => row()
                .min_h(28.0)
                .gap(8.0)
                .items_center()
                .justify_between()
                .child(title)
                .child(end),
            None => title,
        };
        let strong = self.strong.iter();
        let strong = strong.map(|r| Span::new(r.start, r.end).weight(500.0).color(c.foreground));
        let about = self.described.or_else(|| {
            let words = rich(self.description.clone()?, strong.collect());
            Some(words.font(type_::UI).color(c.muted_foreground).wrap())
        });
        let bare = self.body.is_empty();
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
            let mut footer = self.footer;
            if bare && !self.alert {
                footer = footer
                    .into_iter()
                    .enumerate()
                    .map(|(i, e)| if i == 0 { e.autofocus() } else { e })
                    .collect();
            }
            card = card.child(row().justify_end().gap(8.0).children(footer));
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
        let mut scrim = el()
            .key(format!("{}/scrim", self.key))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .a11y_hidden()
            .fill(Color::BLACK.alpha(0.5))
            .transition(Transition::opacity().springs(ANIMATE));
        if closes {
            // Lifts under the pointer because a press there closes it. Light lifts
            // less, its scrim already reading thinner over a bright page.
            let lifted = if look.dark { 0.4 } else { 0.48 };
            let close = close.clone();
            scrim = scrim
                .hover_fill(Color::BLACK.alpha(lifted))
                .hover_motion(LIFT, LIFT)
                .press_on_down()
                .on_press(move |s: &mut S, tx: &mut Tx| close(s, tx));
        }
        let card = popover_surface(look, card)
            // Its own blank room, or a press there falls through to the scrim.
            .on_press(|_: &mut S, _: &mut Tx| {})
            .transition(Transition::scale(0.95).springs(ANIMATE));
        // The scrim is inside the modal: Rune gives nothing outside one its hover.
        let window = col()
            .w_full()
            .h_full()
            .center()
            .no_focus_ring()
            .child(scrim)
            .child(card);
        headless::Dialog::new(self.key)
            .open(true)
            .role(if self.alert { "alertdialog" } else { "dialog" })
            .label(self.title)
            .description(self.description.unwrap_or_default())
            .click_outside(false)
            .close_disabled(!self.dismissible)
            .content(window)
            .on_close_tx(close)
            .build(layer);
    }
}
